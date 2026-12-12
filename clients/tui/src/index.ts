import { createCliRenderer, type KeyEvent } from '@opentui/core';
import { Api, type Command, type Receipt } from './api';
import { Form, recovery } from './operations';
import { Terminal, wrap, type Frame } from './terminal';
import { load, roots, tabs, time, type Page, type Sheet, type Target, type Row } from './views';

type Location = {
    page: Page;
    sheet?: Sheet;
    selected: number;
    offset: number;
    query: string;
    asOf?: number;
    dirty?: boolean;
    failure?: string;
};
type Action = { key: string; label: string; run: () => void | Promise<void> };
type Dialog =
    | { kind: 'search'; code: boolean }
    | { kind: 'commands'; index: number }
    | { kind: 'form'; form: Form }
    | { kind: 'pending'; command: Command };
const location = (page: Page): Location => ({ page, selected: 0, offset: 0, query: '' });
const message = (error: unknown) => (error instanceof Error ? error.message : 'Error inesperado');
const normalize = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
const visible = (selected: number, offset: number, height: number) =>
    Math.max(0, Math.min(selected, Math.max(offset, selected - height + 1)));
const operation = (kind: string) => ['move', 'receive', 'action', 'note'].includes(kind);
const arrows: Record<string, number> = { up: -1, down: 1, k: -1, j: 1 };

class App {
    private stacks = roots.map((page) => [location(page)]);
    private tab = 0;
    private generation = 0;
    private loading = false;
    private busy = false;
    private dialog?: Dialog;
    private notice = '';
    private error = '';
    private detail = false;
    private detailOffset = 0;
    private scroll = 0;
    private startingCode?: string;

    constructor(
        private api: Api,
        private ui: Terminal,
    ) {
        ui.renderer.on('destroy', () => api.close());
        ui.renderer.on('resize', () => {
            if (!ui.wide) this.detail = false;
            this.draw();
        });
        ui.renderer.keyInput.on('keypress', (event) => this.handle(event));
        ui.input.on('input', () => {
            if (this.dialog?.kind === 'commands') this.dialog.index = 0;
            if (this.dialog?.kind === 'form' && !this.dialog.form.current.options && !this.dialog.form.reviewing)
                this.dialog.form.current.value = ui.input.value;
            this.draw();
        });
    }
    get stack() {
        return this.stacks[this.tab]!;
    }
    get here() {
        return this.stack.at(-1)!;
    }
    get rows(): Row[] {
        const { sheet, query } = this.here;
        const rows = sheet?.document
            ? wrap(
                  sheet.rows.map((r) => r.text),
                  this.ui.width - 5,
              ).map((text, index): Row => ({ id: String(index), text }))
            : (sheet?.rows ?? []);
        return query
            ? rows.filter((r) => normalize([r.text, ...(r.detail ?? [])].join(' ')).includes(normalize(query)))
            : rows;
    }
    get selected() {
        return this.rows[this.here.selected];
    }
    get writable() {
        return this.api.operator?.can_write_production === true;
    }
    get pending() {
        return this.api.pending();
    }

    async start(code?: string) {
        this.startingCode = code;
        await this.refresh(true);
    }

    private async refresh(connect = false) {
        const seq = ++this.generation;
        const here = this.here;
        const id = this.selected?.id;
        this.loading = true;
        this.error = '';
        this.draw();
        try {
            if (connect || !this.api.operator) await this.api.connect();
            if (seq !== this.generation) return;
            if (this.startingCode) {
                const code = this.startingCode;
                this.startingCode = undefined;
                const lot = await this.api.lookup(code);
                if (seq !== this.generation) return;
                this.tab = 2;
                return await this.push({ kind: 'lot', id: lot.id });
            }
            const sheet = await load(this.api, here.page);
            if (seq !== this.generation) return;
            here.sheet = sheet;
            here.asOf = Date.now();
            here.dirty = false;
            here.failure = undefined;
            here.selected = id ? this.rows.findIndex((row) => row.id === id) : Math.min(here.selected, 0);
            if (here.selected < 0) {
                here.offset = 0;
                this.detail = false;
                this.notice ||= 'La selección ya no está disponible. Elige otra fila con ↑↓.';
            }
        } catch (e) {
            if (seq === this.generation) here.failure = message(e);
        } finally {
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
        this.stack.push(location(page));
        await this.refresh();
    }
    private async switchTab(index: number) {
        this.reset();
        if (index === this.tab) this.stack.splice(1);
        this.tab = index;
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
        this.here.selected = Math.max(
            0,
            this.rows.findIndex((row) => row.id === id),
        );
        this.here.offset = 0;
    }
    private search(code = false) {
        this.dialog = { kind: 'search', code };
        this.ui.startInput(code ? '' : this.here.query);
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
        switch (target.kind) {
            case 'move':
            case 'receive':
            case 'action':
            case 'note': {
                if (!this.writable) throw Error('El operador no tiene permiso de producción.');
                if (this.pending) return this.recover();
                if (this.here.failure) throw Error('Actualiza los datos antes de registrar una operación.');
                const form = new Form(this.api, target);
                this.dialog = { kind: 'form', form };
                this.focus(form);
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
        if (!command) throw Error('No hay operaciones pendientes para este operador.');
        this.dialog = { kind: 'pending', command };
    }
    private async send(request: () => Promise<Receipt>) {
        this.ui.stopInput();
        let receipt: Receipt;
        try {
            receipt = await request();
        } catch (e) {
            this.close();
            if (!this.ui.renderer.isDestroyed && !this.pending) await this.refresh();
            throw e;
        }
        this.close();
        this.reset();
        for (const s of this.stacks) for (const entry of s) entry.dirty = true;
        const page: Page =
            'lot_id' in receipt ? { kind: 'lot', id: receipt.lot_id } : { kind: 'incident', id: receipt.incident_id };
        this.notice =
            'lot_id' in receipt
                ? `Operación #${receipt.operation_id} registrada · Lote #${receipt.lot_id}`
                : `Registro confirmado · Incidencia #${receipt.incident_id}`;
        const current = this.here.page;
        if (!('id' in current) || current.kind !== page.kind || current.id !== page.id) this.stack.push(location(page));
        await this.refresh();
    }
    private actions(): Action[] {
        const sheet = this.here.sheet;
        const commands: Action[] = [];
        const add = (key: string, label: string, run: Action['run']) => commands.push({ key, label, run });
        for (const k of [...(this.selected?.keys ?? []), ...(sheet?.keys ?? [])]) {
            if (operation(k.target.kind) && !this.writable) continue;
            add(k.key, k.label, () => this.open(k.target));
        }
        const row = this.selected;
        if (row?.target?.kind === 'lot' && this.writable) {
            const lot = row.target;
            add('m', 'Elegir porción para mover', () => this.open(lot));
        }
        if (this.writable) add('n', 'Recibir lote', () => this.open({ kind: 'receive' }));
        if (this.pending) add('u', 'Recuperar operación', () => this.recover());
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
    private async help() {
        const lines = [
            '↑↓ o j/k   Seleccionar · RePág/AvPág   Desplazar',
            'Enter   Abrir · Esc   Volver o cancelar · Tab   Panel',
            'Ctrl+P   Comandos · ?   Ayuda',
            '',
            ...this.actions().map((c) => `${c.key}   ${c.label}`),
        ];
        await this.push({ kind: 'text', title: 'Ayuda · ' + tabs[this.tab], lines });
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
            !['escape', 'return', 'enter', 'tab'].includes(name) &&
            !(this.dialog?.kind === 'commands' && ['up', 'down'].includes(name))
        )
            return;
        event.preventDefault();
        if (this.busy || event.eventType === 'release') return;
        this.error = '';
        this.notice = '';
        const key = event.ctrl ? 'ctrl+' + name : event.shift && name.length === 1 ? name.toUpperCase() : name;
        const exclusive = !!this.dialog;
        if (exclusive) this.busy = true;
        this.press(key, event.shift, event.repeated === true || event.eventType === 'repeat')
            .catch((e) => {
                this.error = message(e);
            })
            .finally(() => {
                if (exclusive) this.busy = false;
                this.draw();
            });
    }
    private async press(k: string, shift: boolean, repeated: boolean) {
        const enter = k === 'return' || k === 'enter';
        const delta = arrows[k] ?? (k === 'pageup' ? -this.ui.height : k === 'pagedown' ? this.ui.height : 0);
        const d = this.dialog;
        if (d && k === 'escape') {
            if (d.kind === 'form' && d.form.reviewing && d.form.back()) this.focus(d.form);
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
            if (enter) await this.find(this.ui.input.value.trim(), d.code);
            return;
        }
        if (d?.kind === 'pending' || (d?.kind === 'form' && d.form.reviewing)) {
            if (delta) this.scroll = Math.max(0, this.scroll + delta);
            if (k === 's' && !repeated) {
                this.notice = 'Enviando…';
                this.draw();
                await this.send(() => (d.kind === 'pending' ? this.api.retry(d.command) : d.form.confirm()));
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
        if (k === '?') return this.help();
        if (k === 'tab' && this.ui.wide && this.selected?.detail?.length) {
            this.detail = !this.detail;
            return;
        }
        if (delta || k === 'home' || k === 'end') {
            if (this.detail) {
                const len = wrap(this.selected?.detail ?? [], this.ui.width - this.ui.listWidth - 5).length;
                this.detailOffset = Math.max(0, Math.min(len - this.ui.height, this.detailOffset + delta));
                return;
            }
            this.detailOffset = 0;
            const last = this.rows.length - 1;
            this.here.selected =
                k === 'home' ? 0 : k === 'end' ? last : Math.max(0, Math.min(last, this.here.selected + delta));
            return;
        }
        const row = this.selected;
        if (enter && row) {
            if (row.target) return this.open(row.target);
            if (!this.here.sheet?.document)
                return this.push({
                    kind: 'text',
                    title: this.here.sheet?.title ?? '',
                    lines: [row.text, ...(row.detail ?? [])],
                });
        }
        const command = this.actions().find((c) => c.key === k);
        if (command) await command.run();
    }

    private draw() {
        if (this.ui.renderer.isDestroyed) return;
        const here = this.here,
            sheet = here.sheet,
            d = this.dialog;
        const { width, height } = this.ui;
        const rows = this.rows;
        const pending = this.pending;
        const error = this.error || (here.failure && [this.notice, here.failure].filter(Boolean).join(' · '));
        const status = this.loading
            ? 'Consultando…'
            : pending
              ? 'u Pendiente'
              : here.failure
                ? 'Sin actualizar'
                : here.asOf
                  ? time(here.asOf) + ' Madrid'
                  : '';
        const selected = rows[here.selected];
        const keys = [...(selected?.keys ?? []), ...(sheet?.keys ?? [])].filter(
            (c) => !operation(c.target.kind) || this.writable,
        );
        const hint = keys
            .filter((c) => c.key === c.key.toLowerCase())
            .map((c) => `${c.key} ${c.label}`)
            .join('  ');
        const shortcuts = [this.writable && this.tab === 2 ? 'n Recibir lote' : '', hint].filter(Boolean).join('  ');
        here.offset = visible(here.selected, here.offset, height);
        const frame: Frame = {
            tab: this.tab,
            title: (sheet?.title ?? tabs[this.tab]!) + (here.query ? ' / ' + here.query : ''),
            status,
            selected: selected ? here.selected : -1,
            offset: here.offset,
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
            message:
                error ||
                this.notice ||
                (pending
                    ? 'u  Operación sin confirmar'
                    : sheet?.header || shortcuts || (this.writable ? 'n Recibir lote' : 'Solo lectura')),
            error: !!error,
            hint: '↑↓ Elegir  Enter Abrir  Esc Atrás  / Buscar  r Actualizar  Ctrl+P  ? Ayuda  q',
            detail: selected?.detail,
            detailFocus: this.detail,
            detailOffset: this.detailOffset,
        };
        if (sheet?.document) {
            frame.hint = '↑↓ Desplazar   Esc Volver';
        }
        if (d) {
            frame.detail = undefined;
            frame.detailFocus = false;
            frame.message = error || this.notice;
            frame.hint = 'Enter Aceptar   Esc Cancelar';
            if (d.kind === 'search') frame.prompt = d.code ? 'Código exacto del lote' : 'Filtrar';
            if (d.kind === 'commands') {
                frame.title = 'Comandos';
                frame.prompt = 'Buscar';
                frame.items = this.matches().map((c) => ({ text: `${c.key.padEnd(3)} ${c.label}` }));
                frame.selected = d.index;
                frame.offset = visible(d.index, 0, height);
            }
            if (d.kind === 'pending' || d.kind === 'form') {
                const form = d.kind === 'form' ? d.form : null;
                frame.title = form ? form.title : `Operación sin confirmar · Operador #${this.api.operator!.actor_id}`;
                if (d.kind === 'pending' || d.form.reviewing) {
                    const lines = d.kind === 'pending' ? recovery(d.command) : d.form.lines;
                    frame.items = wrap(lines, width - 5).map((text) => ({ text }));
                    this.scroll = Math.min(this.scroll, Math.max(0, frame.items.length - height));
                    frame.offset = this.scroll;
                    frame.selected = -1;
                    frame.hint =
                        d.kind === 'pending'
                            ? 's Reenviar el mismo comando   Esc Salir sin reenviar'
                            : 's Confirmar   Esc Revisar campos   ↑↓ Desplazar';
                } else if (form) {
                    frame.items = form.lines.map((text) => ({ text }));
                    frame.selected = form.selected;
                    frame.offset = 0;
                    const opts = form.current.options;
                    if (opts) {
                        frame.items.push({ text: '─'.repeat(Math.max(0, width - 6)) });
                        const space = Math.max(1, height - frame.items.length);
                        const start = visible(form.option, 0, space);
                        const at = frame.items.length;
                        frame.items.push(...opts.slice(start, start + space).map((o) => ({ text: o.name })));
                        if (form.option >= 0) frame.selected = at + form.option - start;
                        frame.message = error || `↑↓ ${form.current.label} · ${form.option + 1}/${opts.length}`;
                    } else frame.prompt = form.current.label;
                    frame.hint = 'Enter o Tab Siguiente   Mayús+Tab Anterior   Esc Cancelar';
                }
            }
        }
        this.ui.render(frame);
    }
}

const [action, code] = Bun.argv.slice(2);
if (action === '--help' || action === '-h') {
    console.log('bun start [lote CÓDIGO] · CONSIGNAS_API_URL y CONSIGNAS_TOKEN · ? Ayuda');
} else if (action && (action !== 'lote' || !code)) {
    console.error('Uso: bun start [lote CÓDIGO]');
    process.exitCode = 1;
} else if (!process.env.CONSIGNAS_TOKEN) {
    console.error('Define CONSIGNAS_TOKEN en el entorno o en clients/tui/.env.');
    process.exitCode = 1;
} else {
    const api = new Api(process.env.CONSIGNAS_API_URL || 'http://127.0.0.1:8000/api', process.env.CONSIGNAS_TOKEN);
    const renderer = await createCliRenderer({ exitOnCtrlC: true, useMouse: false });
    try {
        const app = new App(api, new Terminal(renderer));
        await app.start(code);
        await renderer.closed;
    } finally {
        if (!renderer.isDestroyed) renderer.destroy();
    }
}
