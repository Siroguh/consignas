import { createCliRenderer, type KeyEvent } from '@opentui/core';
import { Api, Rejection, type Command, type Receipt } from './api';
import { home } from './dashboard';
import { shortcuts } from './help';
import { Form, prepare, recovery } from './operations';
import { draftTarget } from './plans';
import { Terminal, expand, type Frame, type Item, type Pointer } from './terminal';
import { interval, load, roots, section, tabs, type Page, type Sheet, type Stat, type Target, type Row } from './views';

type Cursor = { id?: string | null; offset: number };
type Location = {
    page: Page;
    sheet?: Sheet;
    main: Cursor;
    activity: Cursor;
    side: boolean;
    query: string;
    dirty?: boolean;
    failure?: string;
};
type Action = { key: string; label: string; run: () => void | Promise<void> };
type Dialog =
    | { kind: 'search'; code: boolean; index: number }
    | { kind: 'commands'; index: number }
    | { kind: 'form'; form: Form }
    | { kind: 'pending'; command: Command }
    | { kind: 'review'; command: Command; form?: Form };
const location = (page: Page): Location => ({
    page,
    main: { offset: 0 },
    activity: { offset: 0 },
    side: false,
    query: '',
});
const button = (key: string, label: string) => ({ key, label });
const message = (error: unknown) => (error instanceof Error ? error.message : 'Error inesperado');
const normalize = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
const visible = (selected: number, offset: number, height: number) =>
    selected < 0 ? offset : Math.max(0, Math.min(selected, Math.max(offset, selected - height + 1)));
const arrows: Record<string, number> = { up: -1, down: 1, k: -1, j: 1 };
const contains = (row: Row, id: string) => row.id === id || row.tiles?.some((t) => t.id === id && t.target);
function filtered(rows: Row[], query: string) {
    const q = normalize(query.trim());
    if (!q) return rows;
    return rows.filter(
        (r) =>
            !r.section &&
            normalize(
                [
                    r.label,
                    r.text,
                    r.indicator?.value,
                    ...(r.tiles ?? []).map((t) => t.text),
                    ...(r.detail ?? []).flatMap((d) => [d.label, d.text, d.indicator?.value]),
                ].join(' '),
            ).includes(q),
    );
}

export class App {
    private stacks = roots.map((page) => [location(page)]);
    private tab = 0;
    private generation = 0;
    private loading = false;
    private busy = false;
    private dialog?: Dialog;
    private helpContext: Pick<Frame, 'title' | 'controls'> = { title: '', controls: [] };
    private notice = '';
    private error = '';
    private detail = false;
    private detailOffset = 0;
    private scroll = 0;
    private startingCode?: string;
    private dashboard?: AbortController;
    private favorites = new Set<number>();

    constructor(
        private api: Api,
        private ui: Terminal,
    ) {
        const timer = setInterval(() => {
            const start = this.stacks[0]![0]!;
            if (this.dashboard) return;
            if (this.here !== start || this.busy || this.loading || this.dialog) start.dirty = true;
            else void this.refresh(false, true);
        }, interval);
        ui.renderer.on('destroy', () => {
            clearInterval(timer);
            this.dashboard?.abort();
            api.close();
        });
        ui.renderer.on('resize', () => this.draw());
        ui.pointer = (event) => {
            if (event.kind === 'key' && this.helpKey(event.key)) return;
            if (ui.helping) {
                if (event.kind === 'wheel') ui.scrollHelp('', event.delta * 3);
                return;
            }
            this.dispatch(() => this.mouse(event));
        };
        ui.renderer.keyInput.on('keypress', (event) => this.handle(event));
        ui.input.on('input', () => {
            if (this.dialog?.kind === 'commands') this.dialog.index = 0;
            if (this.dialog?.kind === 'search') this.dialog.index = -1;
            if (this.dialog?.kind === 'form' && !this.dialog.form.current.options && !this.dialog.form.reviewing) {
                this.dialog.form.current.value = ui.input.value;
                this.error = '';
            }
            this.draw();
        });
    }
    get stack() {
        return this.stacks[this.tab]!;
    }
    get here() {
        return this.stack.at(-1)!;
    }
    get layout() {
        return this.ui.layout(this.here.sheet, this.here.page.kind === 'windows');
    }
    private list(side = this.here.side && this.layout.side) {
        const { sheet, query } = this.here;
        const layout = this.layout;
        const cursor = side ? this.here.activity : this.here.main;
        const height = side ? layout.sideHeight : layout.height;
        let rows: Row[] = side ? (sheet?.side ?? []) : (sheet?.rows ?? []);
        if (sheet?.side && !layout.side) rows = [...rows, ...sheet.side];
        rows = filtered(rows, query);
        const width = side ? this.ui.width - layout.listWidth : layout.listWidth;
        const items = expand(rows, width);
        const selected = items.findIndex(
            (r, index) =>
                r.target &&
                (cursor.id === undefined
                    ? index < height + cursor.offset && index >= cursor.offset
                    : cursor.id !== null && contains(r, cursor.id)),
        );
        const row = items[selected];
        const tile = row?.tiles?.find((t) => t.id === cursor.id && t.target);
        if (row && tile) items[selected] = { ...row, id: tile.id, target: tile.target };
        const offset = Math.min(visible(selected, cursor.offset, height), Math.max(0, items.length - height));
        return { items, selected, offset, cursor, height };
    }
    get selected() {
        const list = this.list();
        return list.items[list.selected];
    }
    private details(row?: Row) {
        const { hasDetail, detailWidth } = this.layout;
        return hasDetail ? expand(row?.detail ?? this.here.sheet?.detail ?? [], detailWidth) : [];
    }
    private move(delta: number, key: string, wheel = false) {
        if (this.detail) {
            const max = Math.max(0, this.details(this.selected).length - this.layout.sideHeight);
            this.detailOffset =
                key === 'home' ? 0 : key === 'end' ? max : Math.max(0, Math.min(max, this.detailOffset + delta));
            return;
        }
        const { items, selected, offset, cursor, height } = this.list();
        const max = Math.max(0, items.length - height);
        const start = key === 'home' ? 0 : key === 'end' ? max : Math.max(0, Math.min(max, offset + delta));
        const direction = key === 'home' ? 1 : key === 'end' ? -1 : Math.sign(delta);
        this.detailOffset = 0;
        if (!wheel && Math.abs(delta) === 1 && selected >= 0) {
            for (let i = selected + direction; i >= 0 && i < items.length; i += direction) {
                if (!items[i]!.target) continue;
                const current = items[selected]!;
                const column = current.tiles?.findIndex((t) => t.id === current.id) ?? -1;
                const next = items[i]!;
                const tile = next.tiles?.[Math.min(column, next.tiles.length - 1)];
                cursor.id = tile?.target ? tile.id : next.id;
                cursor.offset = visible(i, offset, height);
                return;
            }
        }
        cursor.offset = start;
        if (wheel && selected >= start && selected < start + height) return;
        const page = items.slice(start, start + height);
        if (direction < 0) page.reverse();
        cursor.id = page.find((r) => r.target)?.id ?? null;
        if (!wheel && Math.abs(delta) === 1 && selected >= start && selected < start + height)
            cursor.id = items[selected]?.id;
    }
    get writable() {
        return this.api.can('production');
    }
    private allowed(target: Target) {
        if (target.kind === 'mapping') return this.api.can('catalogue');
        if (target.kind === 'registrationBatch') return this.writable;
        if (target.kind === 'edit') return this.api.can(target.scope);
        if (target.kind === 'draft' || (target.kind === 'plans' && target.copyTo)) return this.api.can('plans');
        return !['move', 'receive', 'action', 'note'].includes(target.kind) || this.writable;
    }
    get pending() {
        return this.api.pending();
    }

    async start(code?: string) {
        this.startingCode = code;
        await this.refresh(true);
    }

    private async refresh(connect = false, automatic = false) {
        const seq = ++this.generation;
        const here = this.here;
        const controller = here.page.kind === 'home' ? new AbortController() : undefined;
        const background = !!controller && !!here.sheet;
        if (controller) {
            this.dashboard?.abort();
            this.dashboard = controller;
            here.dirty = true;
        }
        this.loading = !background;
        this.error = '';
        this.draw();
        try {
            if (connect || !this.api.operator) {
                await this.api.connect();
                if (seq !== this.generation || this.ui.renderer.isDestroyed) return;
                this.favorites = this.api.favorites();
            }
            if (seq !== this.generation) return;
            if (this.startingCode) {
                const code = this.startingCode;
                this.startingCode = undefined;
                const lot = await this.api.lookup(code);
                if (seq !== this.generation) return;
                this.tab = 2;
                return await this.push({ kind: 'lot', id: lot.id });
            }
            const sheet = here.page.kind === 'home' ? await home(this.api) : await load(this.api, here.page);
            if (seq !== this.generation || this.ui.renderer.isDestroyed) return;
            if (background && controller) {
                await sheet.enrich?.(() => {}, controller.signal);
                if (controller.signal.aborted || seq !== this.generation) return;
            }
            const id = this.selected?.id;
            here.sheet = sheet;
            here.dirty = false;
            here.failure = undefined;
            const list = this.list();
            if (controller && this.layout.side) {
                const other = this.list(!here.side);
                if (other.cursor.id && other.selected < 0) other.cursor.id = undefined;
            }
            if (id && !list.items.some((r) => r.target && contains(r, id))) {
                list.cursor.id = undefined;
                list.cursor.offset = 0;
                this.detail = false;
                if (!automatic) this.notice ||= 'Selección no disponible';
            } else if (id) list.cursor.id = id;
            if (controller && !background) {
                this.loading = false;
                this.draw();
                await sheet.enrich?.(() => {
                    if (this.here === here && here.sheet === sheet && !this.dialog) this.draw();
                }, controller.signal);
            }
        } catch (e) {
            if (seq === this.generation) here.failure = message(e);
        } finally {
            if (controller && this.dashboard === controller) {
                this.dashboard = undefined;
                if (this.here === here && seq !== this.generation) this.draw();
            }
            if (seq === this.generation) {
                this.loading = false;
                this.draw();
            }
        }
    }
    private reset() {
        this.generation++;
        this.loading = false;
        this.detail = false;
        this.detailOffset = 0;
        this.notice = '';
        this.error = '';
    }
    private async push(page: Page) {
        this.reset();
        if (page.kind === 'windows' && this.here.page.kind === 'windows') this.stack.pop();
        // Keep local edits on this visit only, never on a reusable shortcut in the previous sheet.
        this.stack.push(location({ ...page }));
        await this.refresh();
    }
    private async switchTab(index: number) {
        this.reset();
        if (index === this.tab) this.stack.splice(1);
        this.tab = index;
        if (this.here.page.kind === 'home' && this.here.sheet && !this.here.dirty && !this.here.failure) return;
        await this.refresh();
    }
    private async back() {
        if (this.detail) {
            this.detail = false;
            return;
        }
        if (this.here.query) {
            this.filter('');
            return;
        }
        if (this.stack.length <= 1) return;
        this.reset();
        this.stack.pop();
        if (this.here.dirty || !this.here.sheet) await this.refresh();
    }
    private close() {
        this.dialog = undefined;
        this.scroll = 0;
        this.ui.stopInput();
    }
    private filter(query: string) {
        const id = this.selected?.id;
        this.here.query = query;
        this.detail = false;
        this.detailOffset = 0;
        const list = this.list();
        list.cursor.id = id && list.items.some((row) => row.target && contains(row, id)) ? id : undefined;
        list.cursor.offset = 0;
    }
    private search(code = false) {
        this.dialog = { kind: 'search', code, index: -1 };
        this.ui.startInput(code ? '' : this.here.query);
    }
    private suggestions(code: boolean) {
        const sheet = this.here.sheet;
        const rows = [...(sheet?.rows ?? []), ...(sheet?.side ?? [])];
        const query = this.ui.input.value;
        if (code) {
            const codes = new Set(rows.flatMap((r) => r.codes ?? []));
            return [...codes]
                .filter((c) => normalize(c).includes(normalize(query)))
                .map((text) => ({ text, code: text }));
        }
        return filtered(rows, query).flatMap((r): { text: string; id: string }[] => {
            if (r.tiles) return r.tiles.filter((t) => t.target).map((t) => ({ text: t.text, id: t.id }));
            if (!r.target) return [];
            return [{ text: [r.label, r.text, r.indicator?.value].filter(Boolean).join('  '), id: r.id }];
        });
    }
    private jump(id: string) {
        const here = this.here;
        this.detail = false;
        this.detailOffset = 0;
        here.side = this.layout.side && !!here.sheet?.side?.some((r) => contains(r, id));
        if (!this.list().items.some((r) => r.target && contains(r, id))) here.query = '';
        const list = this.list();
        const index = list.items.findIndex((r) => r.target && contains(r, id));
        if (index < 0) return;
        list.cursor.id = id;
        list.cursor.offset = Math.max(0, index - Math.floor(list.height / 2));
    }
    private async follow(stat: Stat) {
        if (stat.tab !== undefined) {
            this.stacks[stat.tab]!.splice(1);
            return this.switchTab(stat.tab);
        }
        if (stat.target) return this.open(stat.target);
        if (stat.jump) this.jump(stat.jump);
    }
    private async find(value: string, code: boolean) {
        if (!code) {
            this.close();
            this.filter(value);
            return;
        }
        if (!value) {
            this.close();
            return;
        }
        const lot = await this.api.lookup(value);
        this.close();
        if (this.here.page.kind === 'incidents')
            await this.push({ kind: 'incidents', filter: 'Todas', scope: { lot: lot.id, label: lot.code } });
        else await this.push({ kind: 'lot', id: lot.id });
    }
    private async open(target: Target) {
        if (!this.allowed(target)) throw Error('Sin permiso para esta operación.');
        switch (target.kind) {
            case 'query':
            case 'edit':
            case 'move':
            case 'receive':
            case 'action':
            case 'note': {
                if (target.kind !== 'query' && this.pending) return this.recover();
                if (target.kind !== 'query' && this.here.failure)
                    throw Error('Actualiza los datos antes de registrar una operación.');
                this.busy = true;
                try {
                    if (
                        target.kind === 'move' ||
                        target.kind === 'receive' ||
                        (target.kind === 'edit' && target.scope !== 'plans')
                    ) {
                        await this.api.connect();
                        if (!this.allowed(target)) throw Error('Sin permiso para esta operación.');
                    }
                    const spec = await prepare(this.api, target);
                    if (this.ui.renderer.isDestroyed) return;
                    const form = new Form(spec);
                    this.dialog = { kind: 'form', form };
                    this.focus(form);
                } finally {
                    this.busy = false;
                }
                return;
            }
            default:
                await this.push(target);
        }
    }
    private focus(form: Form) {
        this.scroll = 0;
        const f = form.current;
        if (form.reviewing || f.options) this.ui.stopInput();
        else this.ui.startInput(f.value, f.limit);
    }
    private recover() {
        const command = this.pending;
        if (!command) throw Error('No hay operaciones pendientes.');
        this.dialog = { kind: 'pending', command };
    }
    private async send(request: () => Promise<Receipt>) {
        this.ui.stopInput();
        const form = this.dialog?.kind === 'form' || this.dialog?.kind === 'review' ? this.dialog.form : undefined;
        let receipt: Receipt;
        try {
            receipt = await request();
        } catch (e) {
            if (form && (form.local === 'query' || (e instanceof Rejection && e.status === 422))) {
                this.dialog = { kind: 'form', form };
                form.back();
                this.focus(form);
                throw e;
            }
            this.close();
            if (!this.ui.renderer.isDestroyed && !this.pending) await this.refresh();
            throw e;
        }
        this.close();
        if ('navigate' in receipt) return this.push(receipt.navigate);
        if ('review' in receipt) {
            this.dialog = { kind: 'review', command: receipt.review, form };
            this.notice = '';
            return;
        }
        this.reset();
        if ('local' in receipt) {
            const draft = this.here.sheet?.draft;
            if (draft) {
                this.api.savePlanDraft(draftTarget(draft), receipt.discard ? undefined : draft);
                for (const stack of this.stacks)
                    for (const entry of stack)
                        if (['plans', 'definition', 'plan', 'version', 'draft'].includes(entry.page.kind))
                            entry.dirty = true;
                if (receipt.discard) this.stack.pop();
            }
            await this.refresh();
            return;
        }
        for (const s of this.stacks) {
            // A report or a detail opened as text holds the old rows, not a reloadable resource.
            for (let i = s.length - 1; i > 0; i--) {
                const page = s[i]!.page;
                const kind = page.kind;
                if ('saved' in receipt && kind === 'incident' && page.id === receipt.deletedIncident) s.splice(i);
                if (kind === 'report' || kind === 'text' || kind === 'snapshot') s.splice(i, 1);
            }
            for (const entry of s) {
                entry.dirty = true;
                if ('saved' in receipt && entry.page.kind === 'windows' && entry.page.sensor.id === receipt.sensor?.id)
                    entry.page.sensor = { ...entry.page.sensor, name: receipt.sensor.name };
            }
        }
        if ('saved' in receipt) {
            this.notice = receipt.deletedIncident
                ? `Incidencia #${receipt.deletedIncident} eliminada`
                : 'Cambios guardados';
            const page = this.here.page;
            if (page.kind === 'mapping' && page.id === receipt.mapping) this.stack.pop();
            if (page.kind === 'registrationBatch' && page.id === receipt.registration) this.stack.pop();
            if (page.kind === 'plans' && page.copyTo && receipt.publication?.chamber === page.copyTo) this.stack.pop();
            if (
                page.kind === 'draft' &&
                receipt.publication &&
                (page.plan ? receipt.publication.plan === page.plan : receipt.publication.chamber === page.chamber)
            ) {
                this.stack.pop();
                if (this.here.page.kind === 'plans' && this.here.page.copyTo) this.stack.pop();
            }
            if (
                receipt.registration &&
                (this.here.page.kind !== 'registration' || this.here.page.id !== receipt.registration)
            )
                this.stack.push(location({ kind: 'registration', id: receipt.registration }));
            if (receipt.plan) this.stack.push(location({ kind: 'definition', id: receipt.plan }));
            await this.refresh(true);
            return;
        }
        const page: Page =
            'lot_id' in receipt ? { kind: 'lot', id: receipt.lot_id } : { kind: 'incident', id: receipt.incident_id };
        this.notice =
            'lot_id' in receipt
                ? `Operación #${receipt.operation_id} registrada · Lote #${receipt.lot_id}`
                : `Registro confirmado · Incidencia #${receipt.incident_id}`;
        const current = this.here.page;
        const sameRoute = page.kind === 'lot' && current.kind === 'route' && current.id === page.id;
        if (!sameRoute && (!('id' in current) || current.kind !== page.kind || current.id !== page.id))
            this.stack.push(location(page));
        await this.refresh();
    }
    private favorite(row?: Row) {
        const page = this.here.page;
        const target = page.kind === 'windows' ? page : row?.target;
        if (target?.kind !== 'windows') return;
        const id = target.sensor.id;
        return {
            ...button('f', this.favorites.has(id) ? '★ Quitar favorito' : '☆ Favorito'),
            run: async () => {
                this.api.toggleFavorite(id);
                this.favorites = this.api.favorites();
                for (const stack of this.stacks)
                    for (const entry of stack)
                        if (entry.page.kind === 'home' || entry.page.kind === 'sensors') entry.dirty = true;
                if (this.here.dirty) await this.refresh();
            },
        };
    }
    private actions(): Action[] {
        const sheet = this.here.sheet;
        const commands: Action[] = [];
        const add = (key: string, label: string, run: Action['run']) => commands.push({ key, label, run });
        for (const k of [...(this.selected?.keys ?? []), ...(sheet?.keys ?? [])]) {
            if (!this.allowed(k.target)) continue;
            add(k.key, k.label, () => this.open(k.target));
        }
        const row = this.selected;
        const favorite = this.favorite(row);
        if (favorite) commands.push(favorite);
        if (row?.target?.kind === 'lot' && this.writable) {
            const lot = row.target;
            add('m', 'Elegir porción para mover', () => this.open(lot));
        }
        if (this.writable) add('n', 'Recibir lote', () => this.open({ kind: 'receive' }));
        add('P', 'Planes', () => this.open({ kind: 'plans' }));
        add('G', 'Catálogo de ubicaciones', () => this.open({ kind: 'catalogue', resource: 'chambers' }));
        add('S', 'Catálogo de sensores', () => this.open({ kind: 'catalogue', resource: 'sensors' }));
        add('H', 'Altas tardías', () => this.open({ kind: 'registrations' }));
        if (this.pending) add('u', 'Recuperar operación', () => this.recover());
        sheet?.stats?.forEach((stat, i) => {
            if (stat.tab !== undefined || stat.jump || stat.target)
                add(`f${i + 5}`, `${stat.label} · ${stat.value}`, () => this.follow(stat));
        });
        add(
            '/',
            sheet?.search === 'incident'
                ? 'Incidencias por código de lote'
                : sheet?.search
                  ? 'Buscar lote por código'
                  : 'Filtrar filas',
            () => this.search(!!sheet?.search),
        );
        if (!sheet?.search) add('l', 'Ir a lote por código', () => this.search(true));
        add('r', 'Actualizar', () => this.refresh(true));
        tabs.forEach((name, index) => add(String(index + 1), name, () => this.switchTab(index)));
        add('q', 'Salir', () => this.ui.renderer.destroy());
        return commands;
    }
    private matches() {
        const q = normalize(this.ui.input.value);
        return this.actions().filter((c) => normalize(c.label).includes(q));
    }
    private handle(event: KeyEvent) {
        if (event.ctrl && event.name === 'c') return;
        const name =
            event.sequence === '?' || event.sequence === '/'
                ? event.sequence
                : ['linefeed', 'kpenter'].includes(event.name)
                  ? 'return'
                  : event.name;
        const typing =
            this.dialog?.kind === 'search' ||
            this.dialog?.kind === 'commands' ||
            (this.dialog?.kind === 'form' && !this.dialog.form.reviewing && !this.dialog.form.current.options);
        if (
            typing &&
            !this.busy &&
            !this.ui.helping &&
            !['escape', 'return', 'enter', 'tab', 'f1'].includes(name) &&
            !(
                (this.dialog?.kind === 'commands' || this.dialog?.kind === 'search') &&
                ['up', 'down', 'pageup', 'pagedown'].includes(name)
            )
        )
            return;
        event.preventDefault();
        if (event.eventType === 'release') return;
        const key = event.ctrl ? 'ctrl+' + name : event.shift && name.length === 1 ? name.toUpperCase() : name;
        const repeated = event.repeated === true || event.eventType === 'repeat';
        if (!this.helpKey(key, repeated)) this.dispatch(() => this.press(key, event.shift, repeated));
    }
    private helpKey(key: string, repeated = false) {
        const toggle = key === 'f1' || key === '?';
        if (this.ui.helping) {
            if (toggle || key === 'escape') {
                if (!repeated) this.ui.closeHelp();
            } else this.ui.scrollHelp(key, arrows[key] ?? 0);
            return true;
        }
        if (!toggle) return false;
        if (!repeated && !this.busy) {
            const controls = this.dialog
                ? this.helpContext.controls
                : this.actions().filter(
                      (c) => !['1', '2', '3', '4', 'q', 'P', 'G', 'S', 'H', 'l', 'r'].includes(c.key),
                  );
            this.ui.openHelp(shortcuts(this.helpContext.title, controls));
        }
        return true;
    }
    private dispatch(run: () => Promise<void>) {
        if (this.busy || this.ui.renderer.isDestroyed) return;
        this.error = '';
        this.notice = '';
        const exclusive = !!this.dialog;
        if (exclusive) this.busy = true;
        run()
            .catch((e) => {
                this.error = message(e);
            })
            .finally(() => {
                if (exclusive) this.busy = false;
                if (exclusive && !this.dialog && this.here.page.kind === 'home' && this.here.dirty)
                    void this.refresh(false, true);
                this.draw();
            });
    }
    private async mouse(event: Pointer) {
        if (event.kind === 'key') return event.key === 'shift+tab' ? this.press('tab', true) : this.press(event.key);
        if (this.loading) return;
        const d = this.dialog;
        if (d) {
            if (event.kind === 'wheel') return this.press(event.delta < 0 ? 'up' : 'down');
            if (event.kind !== 'row') return;
            if (event.option === undefined) return;
            if (d.kind === 'commands' || d.kind === 'search') {
                d.index = event.option;
                return this.press('return');
            }
            if (d.kind === 'form' && !d.form.reviewing) {
                const form = d.form;
                if (event.option <= form.index) {
                    form.index = event.option;
                    this.focus(form);
                    return;
                }
                const option = form.current.options?.[event.option - form.fields.length];
                if (option) form.current.value = String(option.id);
            }
            return;
        }
        if (event.kind === 'stat') {
            const stat = this.here.sheet?.stats?.[event.index];
            if (stat) return this.follow(stat);
            return;
        }
        if (event.kind === 'chart') {
            if (this.here.page.kind !== 'windows') return this.open({ kind: 'windows', sensor: event.series.sensor });
            if (event.id && this.list().items.some((r) => r.id === event.id)) this.here.main.id = event.id;
            else this.notice = event.id ? 'Ventana fuera del filtro' : 'Sin ventana en ese punto';
            return;
        }
        if (event.kind === 'detail') {
            this.detail = !!this.details(this.selected).length;
            return;
        }
        this.detail = event.side && this.layout.hasDetail && !!this.details(this.selected).length;
        this.here.side = event.side && this.layout.side;
        if (event.kind === 'wheel') {
            this.move(event.delta, '', true);
            return;
        }
        const list = this.list();
        const row = list.items[event.index];
        if (!row?.target) return;
        const tile = row.tiles?.find((t) => t.id === event.tile);
        list.cursor.id = tile?.id ?? row.id;
        this.detailOffset = 0;
        if (event.open) return this.open(tile?.target ?? row.target);
    }
    private async press(k: string, shift = false, repeated = false) {
        const enter = k === 'return' || k === 'enter';
        const d = this.dialog;
        const height = d
            ? this.ui.layout().height
            : this.detail || this.here.side
              ? this.layout.sideHeight
              : this.layout.height;
        const delta = arrows[k] ?? (k === 'pageup' ? -height : k === 'pagedown' ? height : 0);
        if (d && k === 'escape') {
            if (d.kind === 'review' && d.form) {
                this.dialog = { kind: 'form', form: d.form };
                d.form.back();
                this.focus(d.form);
            } else if (d.kind === 'form' && d.form.reviewing && d.form.back()) this.focus(d.form);
            else this.close();
            return;
        }
        if (d?.kind === 'commands') {
            const actions = this.matches();
            if (delta) d.index = Math.max(0, Math.min(actions.length - 1, d.index + delta));
            const action = actions[d.index];
            if (enter && action) {
                this.close();
                await action.run();
            }
            return;
        }
        if (d?.kind === 'search') {
            const choices = this.suggestions(d.code);
            if (delta) d.index = Math.max(-1, Math.min(choices.length - 1, d.index + delta));
            if (enter) {
                const choice = choices[d.index];
                if (choice && 'id' in choice) {
                    this.close();
                    this.jump(choice.id);
                } else await this.find(choice?.code ?? this.ui.input.value.trim(), d.code);
            }
            return;
        }
        if (d?.kind === 'pending' || d?.kind === 'review' || (d?.kind === 'form' && d.form.reviewing)) {
            if (delta) this.scroll = Math.max(0, this.scroll + delta);
            if (k === 's' && !repeated) {
                this.notice = d.kind === 'form' && d.form.local ? '' : 'Enviando…';
                this.draw();
                await this.send(() =>
                    d.kind === 'form'
                        ? d.form.confirm()
                        : d.kind === 'pending'
                          ? this.api.retry(d.command)
                          : this.api.submit(d.command),
                );
            }
            return;
        }
        if (d?.kind === 'form') {
            const form = d.form;
            if (delta && form.current.options) form.choose(delta);
            if (enter || k === 'tab') {
                if (!form.current.options) form.current.value = this.ui.input.value;
                if (shift && k === 'tab') form.back();
                else await form.advance();
                if (form.reviewing && form.local === 'query') return this.send(() => form.confirm());
                this.focus(form);
            }
            return;
        }
        if (k === 'q') {
            this.ui.renderer.destroy();
            return;
        }
        if (k === 'escape') return this.back();
        if (k === 'r') return this.refresh(true);
        if (/^[1-4]$/.test(k)) return this.switchTab(Number(k) - 1);
        if (this.loading) return;
        if (k === 'ctrl+p') {
            this.dialog = { kind: 'commands', index: 0 };
            this.ui.startInput('');
            return;
        }
        if (k === 'tab' || k === 'left' || k === 'right') {
            if (k !== 'tab' && this.selected?.tiles) {
                const { items, cursor, selected } = this.list();
                const row = items[selected]!;
                const cells = row.tiles!.filter((t) => t.target);
                const next = cells[cells.findIndex((t) => t.id === row.id) + (k === 'left' ? -1 : 1)];
                if (next) cursor.id = next.id;
                return;
            }
            if (this.layout.side) this.here.side = k === 'tab' ? !this.here.side : k === 'right';
            else if (this.details(this.selected).length) this.detail = k === 'tab' ? !this.detail : k === 'right';
            return;
        }
        if (delta || k === 'home' || k === 'end') {
            this.move(delta, k);
            return;
        }
        const row = this.selected;
        if (enter && row?.target) return this.open(row.target);
        const command = this.actions().find((c) => c.key === k);
        if (command) return command.run();
        const page = this.here.page;
        if (k === 'c' && (page.kind === 'room' || (page.kind === 'setpoints' && !page.before))) {
            if (!this.writable) throw Error('Esta sesión no tiene permiso de escritura en producción.');
            throw Error('La consigna manual requiere una cámara con referencia y plan en la fecha elegida.');
        }
    }

    private draw() {
        if (this.ui.renderer.isDestroyed) return;
        const here = this.here,
            sheet = here.sheet,
            d = this.dialog;
        const { width } = this.ui;
        const layout = d ? this.ui.layout() : this.layout;
        const { height } = layout;
        if (!d && sheet?.side) {
            if (!layout.side && here.side) {
                here.main.id = here.activity.id ?? sheet.side.find((r) => r.target)?.id;
                here.side = false;
            } else if (layout.side && here.main.id && sheet.side.some((r) => contains(r, here.main.id!))) {
                here.activity.id = here.main.id;
                here.main = { offset: 0 };
                here.side = true;
            }
        }
        const main = this.list(false);
        const side = layout.side ? this.list(true) : undefined;
        const rows = main.items;
        const pending = this.pending;
        const error = this.error || (here.failure && [this.notice, here.failure].filter(Boolean).join(' · '));
        const status =
            this.loading || (here.page.kind === 'home' && this.dashboard)
                ? 'Consultando…'
                : pending
                  ? 'Pendiente'
                  : here.failure
                    ? 'Sin actualizar'
                    : '';
        const focused = side && here.side ? side : main;
        const selected = focused.items[focused.selected];
        const detail = this.details(selected);
        if (!detail.length) this.detail = false;
        if (!d) this.detailOffset = Math.min(this.detailOffset, Math.max(0, detail.length - layout.sideHeight));
        const keys = [...(selected?.keys ?? []), ...(sheet?.keys ?? [])].filter((c) => this.allowed(c.target));
        const actions = keys.filter((c) => c.key === c.key.toLowerCase()).map((c) => button(c.key, c.label));
        const favorite = this.favorite(selected);
        if (favorite) actions.unshift(favorite);
        if (this.writable && this.tab === 2) actions.push(button('n', 'Recibir lote'));
        if (pending) actions.unshift(button('u', 'Recuperar'));
        if (layout.side || detail.length)
            actions.push(button('tab', layout.side || layout.detail ? 'Panel' : this.detail ? 'Lista' : 'Detalle'));
        actions.push(button('q', 'Salir'));
        const history = here.page.kind === 'windows';
        const frame: Frame = {
            tab: this.tab,
            title:
                (sheet?.title ?? tabs[this.tab]!) +
                (here.query ? ' / ' + here.query : '') +
                (!layout.stats && sheet?.stats
                    ? ' · ' + sheet.stats.map((s) => `${s.short ?? s.label} ${s.value}`).join(' · ')
                    : ''),
            status: status || (!d && width >= 100 ? this.notice : ''),
            selected: here.side ? -1 : main.selected,
            offset: main.offset,
            side: side && { ...side, selected: here.side ? side.selected : -1 },
            sideFocus: here.side,
            stats: sheet?.stats,
            charts: sheet?.charts,
            history,
            cursor: selected?.id,
            items: rows.length
                ? rows
                : [
                      {
                          text: this.loading
                              ? 'Consultando…'
                              : here.failure
                                ? 'r  Reintentar'
                                : (sheet?.empty ?? 'Sin resultados'),
                      },
                  ],
            message: error || (width < 100 || status ? this.notice : ''),
            error: !!error,
            actions,
            controls: [
                button('escape', 'Atrás'),
                ...(selected ? [button('return', 'Abrir')] : []),
                button('/', 'Buscar'),
                button('ctrl+p', 'Comandos'),
                button('r', 'Actualizar'),
            ],
            detail,
            detailTitle: sheet?.detailTitle,
            detailFocus: this.detail,
            detailOffset: this.detailOffset,
        };
        if (d) {
            frame.dialog = true;
            frame.sideFocus = false;
            frame.detail = undefined;
            frame.detailFocus = false;
            frame.message = error || this.notice;
            frame.actions = [];
            frame.controls = [button('return', 'Aceptar'), button('escape', 'Cancelar')];
            if (d.kind === 'search') {
                const choices = this.suggestions(d.code);
                frame.title = d.code ? '◆ Buscar lote' : `⌕ ${sheet?.title ?? tabs[this.tab]}`;
                frame.prompt = d.code ? 'Código exacto del lote' : 'Filtrar';
                frame.items = [
                    section(`${d.code ? 'Lotes en esta vista' : 'Coincidencias'} · ${choices.length}`),
                    ...choices.map((c, option) => ({ text: c.text, option })),
                ];
                frame.selected = d.index < 0 ? -1 : d.index + 1;
                frame.offset = visible(frame.selected, 0, height);
            }
            if (d.kind === 'commands') {
                const matches = this.matches();
                frame.title = `⌘ Comandos · ${matches.length}`;
                frame.prompt = 'Buscar';
                frame.items = matches.map((c, option) => ({
                    text: c.label,
                    indicator: { value: c.key },
                    option,
                    tone: 'accent',
                }));
                if (!matches.length) frame.items = [{ text: 'Sin coincidencias' }];
                frame.selected = matches.length ? d.index : -1;
                frame.offset = visible(d.index, 0, height);
            }
            if (d.kind === 'pending' || d.kind === 'review' || d.kind === 'form') {
                const form = d.kind === 'form' ? d.form : null;
                frame.title = form
                    ? `◆ ${form.title} · ${form.reviewing ? 'Revisión' : `${form.index + 1} / ${form.fields.length}`}`
                    : d.kind === 'review'
                      ? '◆ Revisar cambios derivados'
                      : '! Operación sin confirmar';
                if (d.kind !== 'form' || d.form.reviewing) {
                    const lines = d.kind !== 'form' ? recovery(d.command, this.api, d.kind === 'review') : d.form.lines;
                    frame.items = expand(lines, width);
                    this.scroll = Math.min(this.scroll, Math.max(0, frame.items.length - height));
                    frame.offset = this.scroll;
                    frame.selected = -1;
                    frame.controls =
                        d.kind === 'pending'
                            ? [button('escape', 'Salir sin reenviar'), button('s', 'Reenviar el mismo comando')]
                            : d.kind === 'review'
                              ? [
                                    button('escape', d.form ? 'Revisar campos' : 'Cancelar'),
                                    button('s', 'Confirmar recorrido'),
                                ]
                              : [
                                    button('escape', 'Revisar campos'),
                                    button(
                                        's',
                                        form?.local === 'discard'
                                            ? 'Descartar borrador'
                                            : form?.local
                                              ? 'Guardar en borrador'
                                              : d.form.submitLabel,
                                    ),
                                ];
                } else if (form) {
                    frame.items = expand<Item>(form.lines, width);
                    frame.selected = frame.items.findIndex((item) => item.option === form.index);
                    frame.offset = visible(frame.selected, 0, height);
                    const opts = form.current.options;
                    if (opts) {
                        frame.items.push({ text: form.current.label, section: true });
                        const at = frame.items.length;
                        frame.items.push(
                            ...opts.map((o, option) => ({
                                text: `${form.option === option ? '◆' : '○'}  ${o.name}`,
                                option: form.fields.length + option,
                            })),
                        );
                        if (form.option >= 0) frame.selected = at + form.option;
                        frame.offset = Math.min(
                            Math.max(0, frame.items.length - height),
                            Math.max(0, at + Math.max(0, form.option) - Math.floor(height / 2)),
                        );
                    } else frame.prompt = form.current.label;
                    frame.controls = [
                        button('return', 'Siguiente'),
                        button('shift+tab', 'Anterior'),
                        button('escape', 'Cancelar'),
                    ];
                }
            }
        }
        this.helpContext = {
            title: d ? frame.title : (sheet?.title ?? tabs[this.tab]!),
            controls: frame.controls,
        };
        frame.controls = [button('f1', 'Ayuda'), ...frame.controls];
        this.ui.render(frame, layout);
    }
}

if (import.meta.main) {
    const [action, code] = Bun.argv.slice(2);
    const browser = process.env.CONSIGNAS_BROWSER === '1';
    const handle = process.env.TTYD_USER;
    const token = browser ? (handle?.length === 28 ? `tty.${handle}` : undefined) : process.env.CONSIGNAS_TOKEN;
    if (action === '--help' || action === '-h') {
        console.log('bun start [lote CÓDIGO] · CONSIGNAS_API_URL y CONSIGNAS_TOKEN · ? Ayuda');
    } else if (action && (action !== 'lote' || !code)) {
        console.error('Uso: bun start [lote CÓDIGO]');
        process.exitCode = 1;
    } else if (!token) {
        console.error(
            browser
                ? 'Sesión no válida. Vuelve a entrar.'
                : 'Define CONSIGNAS_TOKEN en el entorno o en clients/tui/.env.',
        );
        process.exitCode = 1;
    } else {
        const api = new Api(process.env.CONSIGNAS_API_URL || 'http://127.0.0.1:8000/api', token);
        const renderer = await createCliRenderer({ exitOnCtrlC: true, useMouse: true, enableMouseMovement: true });
        let disconnect = '';
        const heartbeat = browser
            ? setInterval(async () => {
                  try {
                      await api.get('/operator');
                  } catch (error) {
                      if (renderer.isDestroyed) return;
                      disconnect =
                          error instanceof Rejection && [401, 403].includes(error.status)
                              ? 'Sesión caducada o acceso revocado. Recarga la página para volver a entrar.'
                              : 'Se perdió la conexión con la API. Recarga la página para reintentar.';
                      renderer.destroy();
                  }
              }, 30_000)
            : undefined;
        try {
            const app = new App(api, new Terminal(renderer));
            await app.start(code);
            await renderer.closed;
        } finally {
            clearInterval(heartbeat);
            if (!renderer.isDestroyed) renderer.destroy();
            if (disconnect) console.log(disconnect);
            if (browser) await api.endTerminalSession();
        }
    }
}
