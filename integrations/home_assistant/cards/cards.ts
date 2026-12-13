import { Client, errorMessage, type Data, type Command, type Hass } from './client.ts';
import { calendarDate, decimal, readingFormat } from './presentation.ts';
import { style } from './style.ts';

type Config = {
    type: string;
    entry_id: string;
    title?: string;
    chamber_code?: string;
    temperature_entity?: string;
    humidity_entity?: string;
};
type Room = { id: number; name: string; code: string; kind: string };
type Lot = { id: number; code: string; initial_quantity: string; created_on: string; revision: number };
type Portion = { id: number; chamber_id: number; quantity: string; occurred_on: string; finished: boolean };
type Movement = {
    movement_id: number;
    revision: number;
    destination_id: number;
    quantity: string;
    occurred_on: string;
    status: string;
};
type Intake = {
    revision: number;
    destination_id: number;
    received_on: string;
    due_on: string;
    movement_id: number | null;
    status: string;
};
type Limits = { temperature_min: string; temperature_max: string; humidity_min: string; humidity_max: string };
type Step = Limits & { name: string; duration_days: number | null; rules: Data[] };
type State = {
    mode: string;
    applied: Limits | null;
    active_manual_id: number | null;
    reference_lot_id: number;
    next_stage_on: string | null;
    participants: { lot_id: number; quantity: string }[];
};
type Incident = {
    chamber_id: number | null;
    occurred_on: string | null;
    origin: string;
    deviation: { starts_at: string; threshold_at: string; ends_at: string; active: boolean } | null;
    id: number;
    revision: number;
    title: string;
    description: string;
    status: string;
    fact_status: string;
    new_evidence_since_closure: boolean;
    lots: Lot[];
};
type Sensor = { id: number; name: string; metric: string };
type Reading = { starts_at: string; ends_at: string; mean: string | null; unit: string; invalid_count: number };
type Gap = { from: string; to: string };
type Registration = { registration_id: number; revision: number; code: string; status: string; content: Data };
type IncidentView = 'attention' | 'active' | 'open' | 'following' | 'evidence' | 'all';
const incidentViews: [IncidentView, string, Data][] = [
    ['attention', 'Atención', {}],
    ['active', 'Activas', { fact_status: 'active' }],
    ['open', 'Abiertas', { status: 'open' }],
    ['following', 'En seguimiento', { status: 'following' }],
    ['evidence', 'Evidencia nueva', { new_evidence_since_closure: true }],
    ['all', 'Todas', {}],
];
const definitions = [
    ['consignas-camera-card', 'Cámara', 'Consignas, ocupación, plan y medias de cinco minutos.'],
    ['consignas-lot-card', 'Nuevo lote', 'Recepción en 102 y registro histórico.'],
    ['consignas-movement-card', 'Movimientos', 'Traslados, divisiones y correcciones por lote.'],
    ['consignas-app-card', 'Consignas', 'Lotes, cámaras e incidencias.'],
] as const;
function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, css = '') {
    const node = document.createElement(tag);
    node.className = css;
    if (text !== undefined) node.textContent = text;
    return node;
}
function button(text: string, click: () => void, css = '') {
    const b = element('button', text, css);
    b.type = 'button';
    b.onclick = click;
    return b;
}
function details(title: string) {
    const d = element('details');
    d.append(element('summary', title));
    return d;
}
const today = () => new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Madrid' }).format(new Date());
const days = (from: string, to = today()) => (Date.parse(to) - Date.parse(from)) / 86400000;
const incidentFields =
    '<label>Título<input required name="title" maxlength="255"></label><label>Fecha<input type="date" name="date"></label><label>Descripción<textarea required name="description" maxlength="10000"></textarea></label>';
// Home Assistant can be served over local HTTP, where randomUUID is unavailable.
function commandId() {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6]! & 15) | 64;
    bytes[8] = (bytes[8]! & 63) | 128;
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}
const value = (root: ParentNode, name: string) =>
    root.querySelector<HTMLInputElement>(`[name="${name}"]`)!.value.trim();
const number = (root: ParentNode, name: string) => Number(value(root, name));
function option(text: string, value: string) {
    const node = element('option', text);
    node.value = value;
    return node;
}
function options(select: HTMLSelectElement, rows: { id: number; name: string }[], selected?: number) {
    select.append(option('Selecciona…', ''));
    for (const row of rows) select.append(option(row.name, String(row.id)));
    if (selected) select.value = String(selected);
}
function limits(root: ParentNode) {
    return {
        temperature_min: value(root, 'tmin'),
        temperature_max: value(root, 'tmax'),
        humidity_min: value(root, 'hmin'),
        humidity_max: value(root, 'hmax'),
    };
}
const limitsMarkup = `<div class="metrics"><label>°C mín.<input required name="tmin" type="number" step="any"></label><label>°C máx.<input required name="tmax" type="number" step="any"></label><label>% mín.<input required name="hmin" type="number" step="any"></label><label>% máx.<input required name="hmax" type="number" step="any"></label></div>`;
function showLimits(root: ParentNode, l: Limits) {
    root.querySelector<HTMLInputElement>('[name=tmin]')!.value = l.temperature_min;
    root.querySelector<HTMLInputElement>('[name=tmax]')!.value = l.temperature_max;
    root.querySelector<HTMLInputElement>('[name=hmin]')!.value = l.humidity_min;
    root.querySelector<HTMLInputElement>('[name=hmax]')!.value = l.humidity_max;
}
const reason = `<label class="field">Motivo<input name="reason" required maxlength="4096"></label>`;
const modes: Record<string, string> = {
    manual: 'Manual',
    automatic: 'Automática',
    empty: 'Vacía',
    unassigned: 'Sin plan',
    open: 'Abierta',
    following: 'En seguimiento',
    closed: 'Cerrada',
    active: 'Activa',
    ended: 'Finalizada',
    superseded: 'Recalculada',
    recorded: 'Registrada',
};

abstract class Card extends HTMLElement {
    static getConfigElement() {
        return document.createElement('consignas-card-editor');
    }
    static getStubConfig() {
        return { entry_id: '' };
    }
    config!: Config;
    client!: Client;
    rooms: Room[] = [];
    lots: Lot[] = [];
    private ha?: Hass;
    private busy = false;
    private timer?: ReturnType<typeof setInterval>;
    private page = 0;
    private current = () => this.home();
    private pending?: Command;
    private header = element('header');
    private live = new Map<string, HTMLElement>();
    private nav = element('div', undefined, 'nav');
    private notice = element('div', '', 'status');
    body = element('div', undefined, 'body');
    constructor() {
        super();
        const card = element('div');
        const shell = document.createElement('ha-card');
        this.notice.setAttribute('role', 'status');
        shell.append(this.header, this.nav, this.notice, this.body);
        card.append(shell);
        this.attachShadow({ mode: 'open' }).append(element('style', style), card);
    }
    setConfig(config: Config) {
        this.config = config;
        this.start();
    }
    set hass(h: Hass) {
        for (const [id, field] of this.live) {
            if (h.states[id] !== this.ha?.states[id]) this.updateReading(field, h.states[id]);
        }
        this.ha = h;
        if (this.client) this.client.hass = h;
        else this.start();
    }
    connectedCallback() {
        this.start();
    }
    disconnectedCallback() {
        clearInterval(this.timer);
        this.page++;
    }
    private updateReading(field: HTMLElement, state?: Hass['states'][string]) {
        field.textContent =
            state?.state.trim() && Number.isFinite(Number(state.state))
                ? `${readingFormat.format(Number(state.state))} ${state.attributes.unit_of_measurement || field.dataset.unit}`
                : 'Sin lectura';
    }
    private renderHeader(hass: Hass) {
        this.header.replaceChildren();
        this.live.clear();
        if (this.config.title) this.header.append(element('h2', this.config.title));
        const metrics = element('div', undefined, 'metrics');
        for (const [id, label, unit] of [
            [this.config.temperature_entity, 'Temperatura real', '°C'],
            [this.config.humidity_entity, 'Humedad real', '%'],
        ] as const) {
            if (!id) continue;
            const metric = element('div', undefined, 'metric');
            const field = element('strong');
            field.dataset.unit = unit;
            this.live.set(id, field);
            this.updateReading(field, hass.states[id]);
            metric.append(element('small', label), field);
            metrics.append(metric);
        }
        if (this.live.size) this.header.append(metrics);
    }
    private start() {
        if (!this.isConnected || !this.config || !this.ha) return;
        this.renderHeader(this.ha);
        clearInterval(this.timer);
        this.page++;
        this.body.replaceChildren();
        this.nav.replaceChildren();
        this.notice.replaceChildren();
        if (!this.config.entry_id) {
            this.notice.textContent = 'Selecciona la conexión de Consignas en el editor.';
            return;
        }
        this.client = new Client(this.ha, this.config.entry_id);
        this.nav.append(button('Inicio', () => this.open(() => this.home())));
        this.navigation();
        this.nav.append(button('Actualizar', () => this.open(this.current)));
        const stored = sessionStorage.getItem(this.key);
        this.pending = stored ? JSON.parse(stored) : undefined;
        if (this.pending) this.retry();
        else this.open(() => this.home());
        this.timer = setInterval(() => {
            if (
                !this.busy &&
                !this.pending &&
                !this.notice.querySelector('button') &&
                !this.body.querySelector('form,details[open]')
            )
                this.open(this.current);
        }, 60000);
    }
    get key() {
        return `consignas:${this.config.entry_id}:${this.localName}:${this.config.chamber_code || ''}`;
    }
    navigation() {}
    abstract home(): Promise<HTMLElement>;
    open(view: () => Promise<HTMLElement>, message = '') {
        if (this.busy || this.pending) return;
        const page = ++this.page;
        this.current = view;
        this.notice.textContent = 'Cargando…';
        this.body.replaceChildren();
        void view()
            .then((node) => {
                if (page !== this.page) return;
                this.body.replaceChildren(node);
                this.body.scrollTop = 0;
                this.notice.textContent = message;
            })
            .catch((err) => {
                if (page === this.page) this.notice.textContent = err?.message || String(err);
            });
    }
    private retry() {
        this.notice.replaceChildren(
            element('p', 'Sin confirmación. Reintenta el mismo envío antes de continuar.'),
            button('Reintentar', () => void this.send(this.pending!)),
        );
    }
    async save(path: string, data: Data, method = 'POST') {
        if (!this.pending) await this.send({ path, method, data: { ...data, command_id: commandId() } });
    }
    private async send(cmd: Command) {
        if (this.busy) return;
        this.pending = cmd;
        this.busy = true;
        const key = this.key;
        const page = this.page;
        try {
            sessionStorage.setItem(key, JSON.stringify(cmd));
            this.notice.textContent = 'Guardando…';
            const reply = await this.client.request(cmd.method, cmd.path, cmd.data);
            sessionStorage.removeItem(key);
            if (page !== this.page) return;
            this.pending = undefined;
            if (!reply.ok) {
                this.notice.textContent = errorMessage(reply);
                return;
            }
            if (reply.result.review_required) {
                const changes = reply.result.changes;
                const rows = (Array.isArray(changes) ? changes : (changes as Data).movements) as Data[];
                this.notice.replaceChildren(element('strong', 'Revisa los movimientos afectados'));
                for (const change of rows) {
                    const describe = (a: Data) =>
                        `${calendarDate(String(a.occurred_on))} · ${a.status === 'cancelled' ? 'Anulado' : `${decimal(a.quantity)} piezas → ${this.room(a.destination_id)}`}`;
                    this.notice.append(
                        element(
                            'p',
                            `#${change.movement_id} · Antes: ${describe(change.before as Data)}. Después: ${describe(change.after as Data)}.`,
                        ),
                    );
                }
                this.notice.append(
                    button(
                        'Confirmar cambios',
                        () => void this.send({ ...cmd, data: { ...cmd.data, reviewed_changes: changes } }),
                        'primary',
                    ),
                    button('Volver', () =>
                        this.body.childElementCount ? this.notice.replaceChildren() : this.open(() => this.home()),
                    ),
                );
                return;
            }
            this.busy = false;
            const manual = cmd.path.match(/^\/chambers\/(\d+)\/manual-/);
            if (manual)
                this.open(() => this.cameras(this.rooms.find((r) => r.id === Number(manual[1]))?.code), 'Guardado.');
            else if (cmd.path.startsWith('/lot-registrations')) this.open(() => this.registrations(), 'Guardado.');
            else this.open(this.current, 'Guardado.');
        } catch {
            if (page === this.page) this.retry();
        } finally {
            this.busy = false;
        }
    }
    async catalogue() {
        [this.rooms, this.lots] = await Promise.all([
            this.client.list<Room>('/chambers'),
            this.client.list<Lot>('/lots'),
        ]);
    }
    room(id: unknown) {
        return this.rooms.find((c) => c.id === id)?.name || `#${id}`;
    }
    get destinations() {
        return this.rooms.filter((r) => r.kind === 'chamber' && r.code !== 'villarroya-01-01-102');
    }
    async receive() {
        this.rooms = await this.client.list<Room>('/chambers');
        const form = element('form');
        form.innerHTML = `<label class="field">Lote<input required name="code" maxlength="255"></label><label class="field">Piezas<input required name="quantity" inputmode="numeric" pattern="[0-9]+"></label><label class="field">Entrada en 102<input type="date" name="date" required></label><label class="field">Destino tras 15 días<select required name="destination"></select></label>${reason}<button class="primary">Registrar lote</button>`;
        const date = form.querySelector<HTMLInputElement>('[name=date]')!;
        date.value = date.max = today();
        options(form.querySelector('select')!, this.destinations);
        form.onsubmit = (e) => {
            e.preventDefault();
            void this.save('/lots', {
                code: value(form, 'code'),
                quantity: value(form, 'quantity'),
                occurred_on: date.value,
                destination_id: number(form, 'destination'),
                reason: value(form, 'reason'),
            });
        };
        return form;
    }
    async registrations(before?: number) {
        const root = element('div');
        const page = await this.client.get<{ data: Registration[]; next_before: number }>(
            '/lot-registrations',
            before ? { before } : {},
        );
        root.append(button('Nuevo registro histórico', () => this.open(() => this.record())));
        for (const r of page.data)
            if (r.status === 'pending')
                root.append(
                    element('p'),
                    button(r.code || `Borrador ${r.registration_id}`, () =>
                        this.open(() => this.record(r.registration_id)),
                    ),
                );
        if (page.next_before)
            root.append(button('Anteriores', () => this.open(() => this.registrations(page.next_before))));
        return root;
    }
    async record(id?: number) {
        this.rooms = await this.client.list<Room>('/chambers');
        const path = id ? `/lot-registrations/${id}` : '/lot-registrations';
        const draft = id ? await this.client.get<Registration>(path) : undefined;
        const data = draft?.content || {};
        const f = element('form');
        f.innerHTML = `<h3>Registro histórico</h3><label>Lote<input name="code"></label><label>Piezas<input name="quantity" inputmode="numeric"></label><label>Entrada en 102<input type="date" name="received_on"></label><label>Destino tras 15 días<select name="destination"></select></label><label>Información pendiente<textarea name="pending"></textarea></label>`;
        for (const name of ['code', 'quantity', 'received_on', 'pending'])
            f.querySelector<HTMLInputElement>(`[name=${name}]`)!.value = String(data[name] ?? '');
        options(f.querySelector('select')!, this.destinations, Number(data.destination_id));
        const moves = element('div');
        const addMove = (m: Data = {}) => {
            const row = element('fieldset');
            row.innerHTML = `<legend>Movimiento</legend><label>Origen<select name="input"></select></label><label>Piezas<input name="quantity"></label><label>Destino<select name="destination"></select></label><label>Fecha<input type="date" name="date"></label><label><input type="checkbox"> Posición confirmada tras un periodo desconocido</label>`;
            const source = row.querySelector('select')!;
            source.append(option('Después de 102', 'intake'));
            for (let i = 1; i <= moves.children.length; i++)
                source.append(option(`Traslado ${i}`, `${i}:moved`), option(`Resto ${i}`, `${i}:remainder`));
            source.value = String(m.input ?? 'intake');
            options(row.querySelector('[name=destination]')!, this.rooms, Number(m.destination_id));
            row.querySelector<HTMLInputElement>('[name=quantity]')!.value = String(m.quantity ?? '');
            row.querySelector<HTMLInputElement>('[name=date]')!.value = String(m.occurred_on ?? '');
            row.querySelector<HTMLInputElement>('[type=checkbox]')!.checked = !!m.position_confirmation;
            moves.append(row);
        };
        for (const m of (data.movements || []) as Data[]) addMove(m);
        const gaps = this.gaps((data.gaps || []) as Gap[]);
        f.append(
            moves,
            button('Añadir movimiento', () => addMove()),
            button('Quitar último', () => moves.lastElementChild?.remove()),
            gaps,
        );
        f.insertAdjacentHTML(
            'beforeend',
            `<p><label><input type="checkbox" name="confirmed"> Distribución actual comprobada</label></p>${reason}<button class="primary">Guardar borrador</button>`,
        );
        const confirmed = f.querySelector<HTMLInputElement>('[name=confirmed]')!;
        confirmed.checked = !!data.current_confirmed;
        f.onsubmit = (e) => {
            e.preventDefault();
            void this.save(
                path,
                {
                    expected_revision: draft?.revision || 0,
                    reason: value(f, 'reason'),
                    document: {
                        code: value(f, 'code') || null,
                        quantity: value(f, 'quantity') || null,
                        received_on: value(f, 'received_on') || null,
                        destination_id: number(f, 'destination') || null,
                        pending: value(f, 'pending') || null,
                        current_confirmed: confirmed.checked,
                        gaps: this.readGaps(gaps),
                        movements: Array.from(moves.children, (row) => ({
                            input: value(row, 'input'),
                            destination_id: number(row, 'destination') || null,
                            quantity: value(row, 'quantity') || null,
                            occurred_on: value(row, 'date') || null,
                            position_confirmation: row.querySelector<HTMLInputElement>('[type=checkbox]')!.checked,
                        })),
                    },
                },
                id ? 'PATCH' : 'POST',
            );
        };
        const root = element('div');
        root.append(f);
        if (draft && data.current_confirmed && draft.status === 'pending') {
            const publish = button(
                `Publicar revisión ${draft.revision}`,
                () =>
                    void this.save(`${path}/publication`, {
                        expected_revision: draft.revision,
                        reason: 'Distribución comprobada',
                    }),
            );
            f.oninput = () => {
                publish.disabled = true;
            };
            root.append(publish);
        }
        return root;
    }
    gaps(rows: Gap[]) {
        const box = element('div');
        const add = (gap?: Gap) => {
            const row = element('fieldset');
            row.innerHTML =
                '<legend>Periodo desconocido</legend><label>Desde<input required type="date" name="from"></label><label>Hasta<input required type="date" name="to"></label>';
            row.querySelector<HTMLInputElement>('[name=from]')!.value = gap?.from || '';
            row.querySelector<HTMLInputElement>('[name=to]')!.value = gap?.to || '';
            row.append(button('Eliminar periodo', () => row.remove()));
            box.append(row);
        };
        box.append(button('Añadir periodo desconocido', () => add()));
        rows.forEach(add);
        return box;
    }
    readGaps(box: HTMLElement) {
        return Array.from(box.querySelectorAll('fieldset'), (row) => ({
            from: value(row, 'from'),
            to: value(row, 'to'),
        }));
    }
    async lotList() {
        await this.catalogue();
        const root = element('div');
        root.append(
            button('Recibir lote', () => this.open(() => this.receive())),
            button('Datos pendientes', () => this.open(() => this.registrations())),
        );
        if (!this.lots.length) root.append(element('p', 'Sin lotes'));
        for (const lot of [...this.lots].reverse()) {
            const row = element('div', undefined, 'row');
            row.append(
                button(lot.code, () => this.open(() => this.lot(lot.id)), 'link'),
                element(
                    'p',
                    `${decimal(lot.initial_quantity)} piezas · ${calendarDate(lot.created_on)} · ${days(lot.created_on)} días`,
                ),
            );
            root.append(row);
        }
        return root;
    }
    async lot(id: number) {
        await this.catalogue();
        const path = `/lots/${id}`;
        const [info, route] = await Promise.all([
            this.client.get<{
                data: Lot;
                intake: Intake | null;
                route_revision: number;
                history_knowledge: { revision: number; gaps: Gap[] };
            }>(path),
            this.client.get<{ movements: Movement[]; route_revision: number }>(path + '/route'),
        ]);
        const root = element('div');
        const { data: lot, intake, history_knowledge: history } = info;
        root.append(
            element('h3', lot.code),
            element(
                'p',
                `${decimal(lot.initial_quantity)} piezas · ${days(lot.created_on)} días desde ${calendarDate(lot.created_on)}`,
            ),
        );
        if (intake)
            root.append(
                element(
                    'p',
                    `102 · ${calendarDate(intake.received_on)} → ${this.room(intake.destination_id)} · ${calendarDate(intake.due_on)}`,
                ),
            );
        const edit = details('Corregir lote');
        const label = element('form');
        label.innerHTML = `<label>Código<input required name="code"></label>${reason}<button>Corregir código</button>`;
        label.querySelector('input')!.value = lot.code;
        label.onsubmit = (e) => {
            e.preventDefault();
            void this.save(
                path,
                {
                    code: value(label, 'code'),
                    reason: value(label, 'reason'),
                    expected_revision: lot.revision,
                    expected_route_revision: info.route_revision,
                },
                'PATCH',
            );
        };
        edit.append(label);
        if (intake) {
            const form = element('form');
            form.innerHTML = `<label>Entrada en 102<input type="date" required name="date"></label><label>Destino<select required name="destination"></select></label>${reason}<button>Corregir recepción</button>`;
            form.querySelector('input')!.value = intake.received_on;
            options(form.querySelector('select')!, this.destinations, intake.destination_id);
            form.onsubmit = (e) => {
                e.preventDefault();
                void this.save(
                    path + '/intake',
                    {
                        received_on: value(form, 'date'),
                        destination_id: number(form, 'destination'),
                        reason: value(form, 'reason'),
                        expected_revision: intake.revision,
                        expected_route_revision: info.route_revision,
                    },
                    'PATCH',
                );
            };
            edit.append(form);
            const knowledge = element('form');
            const gaps = this.gaps(history.gaps);
            knowledge.append(gaps);
            knowledge.insertAdjacentHTML('beforeend', `${reason}<button>Guardar periodos desconocidos</button>`);
            knowledge.onsubmit = (e) => {
                e.preventDefault();
                void this.save(
                    path + '/history-knowledge',
                    {
                        expected_revision: history.revision,
                        gaps: this.readGaps(gaps),
                        reason: value(knowledge, 'reason'),
                    },
                    'PATCH',
                );
            };
            edit.append(knowledge);
        }
        root.append(edit, element('h3', 'Distribución actual'));
        let after = 0;
        do {
            const page = await this.client.get<{ data: Portion[]; next_after: number }>(
                path + '/portions',
                after ? { after } : {},
            );
            for (const p of page.data) {
                root.append(
                    element(
                        'p',
                        `${this.room(p.chamber_id)} · ${decimal(p.quantity)} piezas · ${calendarDate(p.occurred_on)}${p.finished ? '' : ` · ${days(p.occurred_on)} días`}`,
                    ),
                );
                if (!p.finished && intake?.status === 'transferred') root.append(this.move(p));
            }
            after = page.next_after;
        } while (after);
        root.append(element('h3', 'Recorrido'));
        for (const m of route.movements) {
            const row = details(
                `${calendarDate(m.occurred_on)} · ${m.status === 'cancelled' ? 'Anulado' : `${decimal(m.quantity)} → ${this.room(m.destination_id)}`}`,
            );
            if (m.movement_id !== intake?.movement_id) row.append(this.correct(m, route.route_revision));
            else row.append(element('p', 'Traslado de 102. Para cambiarlo, corrige la recepción.'));
            root.append(row);
        }
        const note = details('Anotar incidencia');
        const form = element('form');
        form.innerHTML =
            '<label>Hecho<textarea required name="description" maxlength="10000"></textarea></label><label>Fecha<input type="date" required name="date"></label><button>Registrar</button>';
        const noteDate = form.querySelector<HTMLInputElement>('[name=date]')!;
        noteDate.value = noteDate.max = today();
        form.onsubmit = (e) => {
            e.preventDefault();
            void this.save('/incidents', {
                lot_id: id,
                title: Array.from(value(form, 'description').split('\n')[0]!).slice(0, 255).join(''),
                description: value(form, 'description'),
                occurred_on: value(form, 'date') || null,
            });
        };
        note.append(form);
        root.append(
            note,
            button('Incidencias del lote', () => this.open(() => this.incidents(id))),
        );
        return root;
    }
    move(p: Portion) {
        const box = details('Trasladar');
        const f = element('form');
        f.innerHTML = `<label>Piezas<input required inputmode="numeric" pattern="[0-9]+" name="quantity"></label><label>Destino<select required name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><details><summary>Referencia</summary><label>Nuevo lote de referencia<select name="reference"></select></label></details>${reason}<output class="field"></output><button class="primary">Trasladar</button>`;
        f.querySelector('input')!.value = p.quantity.split('.')[0]!;
        const date = f.querySelector<HTMLInputElement>('[name=date]')!;
        date.value = date.max = today();
        date.min = p.occurred_on;
        const quantity = f.querySelector<HTMLInputElement>('[name=quantity]')!;
        const balance = f.querySelector('output')!;
        quantity.oninput = () => {
            const entered = quantity.value.trim();
            const available = BigInt(p.quantity.split('.')[0]!);
            const moved = /^\d+$/.test(entered) ? BigInt(entered) : 0n;
            const valid = moved > 0n && moved <= available;
            quantity.setCustomValidity(valid ? '' : `Entre 1 y ${decimal(available)} piezas`);
            balance.textContent = valid ? `${decimal(moved)} salen · ${decimal(available - moved)} quedan` : '';
        };
        quantity.dispatchEvent(new Event('input'));
        options(
            f.querySelector('select')!,
            this.rooms.filter((r) => r.id !== p.chamber_id),
        );
        options(
            f.querySelector('[name=reference]')!,
            this.lots.map((l) => ({ id: l.id, name: l.code })),
        );
        f.onsubmit = (e) => {
            e.preventDefault();
            void this.save(`/lot-portions/${p.id}/movements`, {
                quantity: value(f, 'quantity'),
                destination_id: number(f, 'destination'),
                occurred_on: value(f, 'date'),
                reason: value(f, 'reason'),
                next_reference_lot_id: number(f, 'reference') || null,
            });
        };
        box.append(f);
        return box;
    }
    correct(m: Movement, revision: number) {
        const f = element('form');
        f.innerHTML = `<label>Piezas<input name="quantity"></label><label>Destino<select name="destination"></select></label><label>Día del traslado<input type="date" required name="date"></label><label><input type="checkbox"> Anular registro</label>${reason}<button>Corregir movimiento</button>`;
        f.querySelector('input')!.value = m.quantity || '';
        options(f.querySelector('select')!, this.rooms, m.destination_id);
        f.querySelector<HTMLInputElement>('[name=date]')!.value = m.occurred_on;
        f.querySelector<HTMLInputElement>('[name=date]')!.max = today();
        f.onsubmit = (e) => {
            e.preventDefault();
            const cancel = f.querySelector<HTMLInputElement>('[type=checkbox]')!.checked;
            void this.save(
                `/movements/${m.movement_id}`,
                {
                    expected_revision: m.revision,
                    expected_route_revision: revision,
                    occurred_on: value(f, 'date'),
                    reason: value(f, 'reason'),
                    ...(cancel
                        ? { status: 'cancelled' }
                        : {
                              status: 'corrected',
                              quantity: value(f, 'quantity'),
                              destination_id: number(f, 'destination'),
                          }),
                },
                'PATCH',
            );
        };
        return f;
    }
    async cameras(code?: string) {
        await this.catalogue();
        const rows = this.rooms.filter((r) => r.kind !== 'terminal');
        if (code) {
            const room = rows.find((r) => r.code === code);
            if (!room) throw Error('Cámara no disponible');
            return this.camera(room);
        }
        const root = element('div');
        for (const r of rows) {
            const row = element('div', undefined, 'row');
            row.append(button(r.name, () => this.open(() => this.cameras(r.code)), 'link'));
            root.append(row);
        }
        return root;
    }
    async camera(room: Room) {
        const root = element('div');
        const path = `/chambers/${room.id}`;
        const [snapshot, sensors] = await Promise.all([
            this.client.get<{ revision: number; state: State }>(path + '/setpoint'),
            this.client.get<{ data: Sensor[] }>(path + '/sensors', { at: new Date().toISOString(), limit: 100 }),
        ]);
        const s = snapshot.state;
        root.append(element('h3', `${room.name} · ${modes[s.mode] || s.mode}`));
        const metrics = element('div', undefined, 'metrics');
        root.append(metrics);
        const readings = await Promise.all(
            sensors.data.map((sensor) =>
                this.client.get<{ data: Reading[]; to: string }>(`/sensors/${sensor.id}/reading-windows`),
            ),
        );
        for (const [index, sensor] of sensors.data.entries()) {
            const { data, to } = readings[index]!;
            const last = data.at(-1);
            const stale = last && Date.parse(to) - Date.parse(last.ends_at) >= 300000;
            const item = element('div', undefined, 'metric');
            item.append(
                element('small', `${sensor.name} · Media de 5 min`),
                element('strong', this.reading(stale ? undefined : last)),
                element(
                    'small',
                    last ? `${stale ? 'Último intervalo: ' : ''}${this.time(last.starts_at)}` : 'Últimas 24 h',
                ),
                button('Historial', () => this.open(() => this.climate(sensor)), 'link'),
            );
            metrics.append(item);
        }
        if (!sensors.data.length) root.append(element('p', 'Sin sensores asignados.'));
        if (s.applied)
            root.append(
                element(
                    'p',
                    `Consigna: ${decimal(s.applied.temperature_min)}–${decimal(s.applied.temperature_max)} °C · ${decimal(s.applied.humidity_min)}–${decimal(s.applied.humidity_max)} %`,
                ),
            );
        if (s.next_stage_on) root.append(element('p', `Siguiente etapa: ${calendarDate(s.next_stage_on)}`));
        const total = s.participants.reduce((count, p) => count + BigInt(p.quantity.split('.')[0]!), 0n);
        root.append(element('h3', `${decimal(total)} piezas · ${s.participants.length} lotes`));
        for (const p of s.participants) {
            const lot = this.lots.find((l) => l.id === p.lot_id);
            root.append(
                button(
                    `${lot?.code || p.lot_id} · ${decimal(p.quantity)} piezas${p.lot_id === s.reference_lot_id ? ' · Referencia' : ''}`,
                    () => this.open(() => this.lot(p.lot_id)),
                    'link',
                ),
                element('br'),
            );
        }
        if (room.kind === 'chamber') root.append(button('Plan de la cámara', () => this.open(() => this.plan(room))));
        if (s.applied)
            root.append(
                button('Ajustar consigna', () =>
                    this.open(async () => {
                        const f = element('form');
                        f.innerHTML = `<h3>Consigna manual</h3>${limitsMarkup}${reason}<button class="primary">Aplicar</button>`;
                        showLimits(f, s.applied!);
                        f.onsubmit = (e) => {
                            e.preventDefault();
                            void this.save(path + '/manual-setpoints', {
                                limits: limits(f),
                                reason: value(f, 'reason'),
                                expected_revision: snapshot.revision,
                            });
                        };
                        if (s.active_manual_id)
                            f.append(
                                button('Retirar ajuste', () => {
                                    if (f.reportValidity())
                                        void this.save(path + '/manual-setpoint-withdrawals', {
                                            manual_id: s.active_manual_id,
                                            reason: value(f, 'reason'),
                                            expected_revision: snapshot.revision,
                                        });
                                }),
                            );
                        return f;
                    }),
                ),
            );
        return root;
    }
    time(instant: string) {
        return new Date(instant).toLocaleString('es-ES', {
            timeZone: 'Europe/Madrid',
            dateStyle: 'short',
            timeStyle: 'short',
        });
    }
    reading(r?: Reading) {
        return r && r.mean !== null && !r.invalid_count
            ? `${readingFormat.format(Number(r.mean))} ${r.unit}`
            : 'Sin lectura';
    }
    async climate(sensor: Sensor, day = today()) {
        const root = element('div');
        root.append(element('h3', `${sensor.name} · medias de 5 min`));
        const date = element('input');
        date.type = 'date';
        date.max = today();
        date.value = day;
        date.onchange = () => {
            if (date.value && date.checkValidity()) this.open(() => this.climate(sensor, date.value));
        };
        root.append(date);
        const midnight = (day: string) => {
            const utc = Date.parse(day);
            const hour = Number(
                new Intl.DateTimeFormat('es-ES', {
                    timeZone: 'Europe/Madrid',
                    hour: '2-digit',
                    hourCycle: 'h23',
                }).format(utc),
            );
            return utc - hour * 3600000;
        };
        const from = midnight(day);
        const to = Math.min(
            Date.now() - 1000,
            midnight(new Date(Date.parse(day) + 86400000).toISOString().slice(0, 10)),
        );
        if (to < from + 300000) {
            root.append(element('p', 'Todavía no hay intervalos completos.'));
            return root;
        }
        const { data } = await this.client.get<{ data: Reading[] }>(`/sensors/${sensor.id}/reading-windows`, {
            from: new Date(from).toISOString(),
            to: new Date(to).toISOString(),
        });
        const windows = new Map(data.map((r) => [Date.parse(r.starts_at), r]));
        const table = element('table');
        table.innerHTML = '<thead><tr><th>Inicio · Madrid</th><th>Media</th></tr></thead>';
        const body = table.createTBody();
        for (let at = from; at + 300000 <= to; at += 300000) {
            const row = body.insertRow();
            row.insertCell().textContent = this.time(new Date(at).toISOString());
            row.insertCell().textContent = this.reading(windows.get(at));
        }
        root.append(table);
        return root;
    }
    async plan(room: Room) {
        const path = `/chambers/${room.id}/plan`;
        const { plan, current_version: v } = await this.client.get<{
            plan: { id: number } | null;
            current_version: { title: string; steps: Step[]; revision: number } | null;
        }>(path);
        const f = element('form');
        f.innerHTML = `<label>Título<input name="title" required></label><p>Duración en días. Deja vacía solo la última etapa.</p>`;
        f.querySelector('input')!.value = v?.title || room.name;
        const stages = element('div');
        const stage = (step?: Step) => {
            const box = element('fieldset');
            box.innerHTML = `<label>Etapa<input required name="name"></label><label>Días<input type="number" min="1" name="days"></label>${limitsMarkup}`;
            if (step) {
                box.querySelector('input')!.value = step.name;
                box.querySelector<HTMLInputElement>('[name=days]')!.value = String(step.duration_days || '');
                showLimits(box, step);
            }
            const rules = details('Desviaciones sostenidas');
            const add = (r: Data) => {
                const row = element('fieldset');
                row.innerHTML = `<select aria-label="Magnitud" name="metric"><option value="temperature">Temperatura</option><option value="humidity">Humedad</option></select><select name="mode" aria-label="Modo"><option value="continuous">Continua</option><option value="cumulative">Acumulada</option></select><label>Tolerancia inferior<input name="permitted_below" required></label><label>Tolerancia superior<input name="permitted_above" required></label><label>Horas<input name="duration_hours" required></label><label>Ventana en horas (acumulada)<input name="window_hours"></label>`;
                for (const field of row.querySelectorAll<HTMLInputElement>('[name]'))
                    field.value = String(r[field.name] ?? '');
                row.append(button('Quitar regla', () => row.remove()));
                rules.append(row);
            };
            const standard = (metric: string) => ({
                metric,
                mode: 'continuous',
                permitted_below: '0',
                permitted_above: '0',
                duration_hours: '8',
            });
            for (const r of step?.rules || [standard('temperature'), standard('humidity')]) add(r);
            rules.append(button('Añadir regla', () => add(standard('temperature'))));
            box.append(
                rules,
                button('Quitar etapa', () => box.remove()),
            );
            stages.append(box);
        };
        if (v) v.steps.forEach(stage);
        else stage();
        f.append(
            stages,
            button('Añadir etapa', () => stage()),
        );
        f.insertAdjacentHTML('beforeend', `${reason}<button class="primary">Publicar versión</button>`);
        f.onsubmit = (e) => {
            e.preventDefault();
            const steps = Array.from(stages.children, (box) => ({
                name: value(box, 'name'),
                duration_days: number(box, 'days') || null,
                ...limits(box),
                rules: Array.from(box.querySelectorAll('details fieldset'), (row) => ({
                    metric: value(row, 'metric'),
                    mode: value(row, 'mode'),
                    permitted_below: value(row, 'permitted_below'),
                    permitted_above: value(row, 'permitted_above'),
                    duration_hours: value(row, 'duration_hours'),
                    window_hours: value(row, 'window_hours') || null,
                })),
            }));
            void this.save(plan ? `/plans/${plan.id}/versions` : path, {
                title: value(f, 'title'),
                steps,
                reason: value(f, 'reason'),
                ...(plan ? { expected_revision: v!.revision } : {}),
            });
        };
        const root = element('div');
        root.append(element('h3', `${room.name} · ${v ? `Versión ${v.revision}` : 'Nuevo plan'}`));
        if (!plan) {
            const sources = await this.client.list<{ id: number; name: string }>('/plans');
            if (sources.length) {
                const copy = element('form');
                copy.innerHTML = `<label>Copiar plan<select required name="source"></select></label>${reason}<button>Copiar y aplicar</button>`;
                options(copy.querySelector('select')!, sources);
                copy.onsubmit = (e) => {
                    e.preventDefault();
                    void this.save(path, { source_plan_id: number(copy, 'source'), reason: value(copy, 'reason') });
                };
                root.append(copy);
            }
        }
        root.append(f);
        return root;
    }
    incidentRow(i: Incident) {
        const row = element('div', undefined, 'row');
        row.append(button(i.title, () => this.open(() => this.incident(i.id)), 'link'));
        const context = [
            i.occurred_on ? calendarDate(i.occurred_on) : '',
            i.chamber_id ? this.room(i.chamber_id) : '',
            i.lots?.map((lot) => lot.code).join(', '),
        ].filter(Boolean);
        if (context.length) row.append(element('p', context.join(' · ')));
        const state = [
            i.fact_status === 'recorded' ? '' : modes[i.fact_status] || i.fact_status,
            modes[i.status] || i.status,
            i.new_evidence_since_closure ? 'Evidencia nueva' : '',
        ].filter(Boolean);
        row.append(element('small', state.join(' · ')));
        return row;
    }
    async attention(lot?: number, limit = 6) {
        const root = element('div');
        const groups = incidentViews.filter(([key]) => !['attention', 'all'].includes(key));
        const pages = await Promise.all(
            groups.map(async ([key, label, query]) => ({
                key,
                label,
                page: await this.client.get<{ data: Incident[]; next_before: number | null }>('/incidents', {
                    ...query,
                    ...(lot ? { lot_id: lot } : {}),
                    limit,
                }),
            })),
        );
        const incidents = new Map<number, Incident>();
        for (const { page } of pages) for (const incident of page.data) incidents.set(incident.id, incident);
        for (const incident of [...incidents.values()].sort((a, b) => b.id - a.id))
            root.append(this.incidentRow(incident));
        if (!incidents.size) root.append(element('p', 'Sin incidencias que atender'));
        for (const { key, label, page } of pages)
            if (page.next_before)
                root.append(button(`Más · ${label}`, () => this.open(() => this.incidents(lot, undefined, key))));
        return root;
    }
    async incidents(lot?: number, before?: number, view: IncidentView = 'attention') {
        if (!this.rooms.length) this.rooms = await this.client.list<Room>('/chambers');
        const root = element('div');
        const filters = element('div', undefined, 'toolbar');
        for (const [key, label] of incidentViews) {
            const filter = button(
                label,
                () => this.open(() => this.incidents(lot, undefined, key)),
                key === view ? 'primary' : '',
            );
            filter.setAttribute('aria-pressed', String(key === view));
            filters.append(filter);
        }
        root.append(filters);
        if (view === 'attention') {
            root.append(await this.attention(lot));
            return root;
        }
        const page = await this.client.get<{ data: Incident[]; next_before: number }>('/incidents', {
            ...incidentViews.find(([key]) => key === view)![2],
            ...(lot ? { lot_id: lot } : {}),
            ...(before ? { before } : {}),
        });
        if (!page.data.length) root.append(element('p', 'Sin incidencias'));
        for (const i of page.data) root.append(this.incidentRow(i));
        if (page.next_before)
            root.append(button('Anteriores', () => this.open(() => this.incidents(lot, page.next_before, view))));
        return root;
    }
    async incident(id: number, before?: number) {
        const root = element('div');
        const path = `/incidents/${id}`;
        const [{ data: i }, actions] = await Promise.all([
            this.client.get<{ data: Incident }>(path),
            this.client.get<{ data: Data[]; next_before: number | null }>(path + '/actions', {
                view: 'current',
                ...(before ? { before } : {}),
            }),
        ]);
        root.append(
            element('h3', i.title),
            element('p', i.description),
            element('p', modes[i.fact_status] || i.fact_status),
        );
        if (i.lots?.length) root.append(element('p', `Lotes: ${i.lots.map((lot) => lot.code).join(', ')}`));
        if (i.new_evidence_since_closure) root.append(element('strong', 'Nuevos datos tras el cierre'));
        if (i.deviation) {
            const d = i.deviation;
            root.append(
                element('p', `Inicio: ${this.time(d.starts_at)} · Umbral alcanzado: ${this.time(d.threshold_at)}`),
                element('p', `${d.active ? 'Evaluada hasta' : 'Fin'}: ${this.time(d.ends_at)}`),
            );
        } else if (i.occurred_on) root.append(element('p', calendarDate(i.occurred_on)));
        if (i.origin === 'manual') {
            const edit = details('Corregir anotación');
            const form = element('form');
            form.innerHTML = `${incidentFields}<button>Guardar corrección</button>`;
            form.querySelector<HTMLInputElement>('[name=title]')!.value = i.title;
            form.querySelector<HTMLInputElement>('[name=date]')!.value = i.occurred_on ?? '';
            form.querySelector('textarea')!.value = i.description;
            form.onsubmit = (e) => {
                e.preventDefault();
                void this.save(
                    path,
                    {
                        title: value(form, 'title'),
                        description: value(form, 'description'),
                        occurred_on: value(form, 'date') || null,
                        expected_revision: i.revision,
                    },
                    'PATCH',
                );
            };
            edit.append(form);
            root.append(edit);
        }
        const f = element('form');
        f.innerHTML =
            '<label>Estado<select name="status"><option value="open">Abierta</option><option value="following">En seguimiento</option><option value="closed">Cerrada</option></select></label><button>Guardar estado</button>';
        f.querySelector('select')!.value = i.status;
        f.onsubmit = (e) => {
            e.preventDefault();
            void this.save(
                path + '/management',
                { status: value(f, 'status'), expected_revision: i.revision },
                'PATCH',
            );
        };
        root.append(f, element('h3', 'Actuaciones'));
        for (const a of actions.data) {
            const edit = details(String(a.description));
            const form = element('form');
            form.innerHTML =
                '<label>Descripción<textarea required name="description"></textarea></label><button>Corregir actuación</button>';
            form.querySelector('textarea')!.value = String(a.description);
            form.onsubmit = (e) => {
                e.preventDefault();
                void this.save(
                    `${path}/actions/${a.action_id}`,
                    { description: value(form, 'description'), expected_revision: a.revision },
                    'PATCH',
                );
            };
            edit.append(form);
            root.append(edit);
        }
        const next = actions.next_before;
        if (next) root.append(button('Actuaciones anteriores', () => this.open(() => this.incident(id, next))));
        const note = element('form');
        note.innerHTML =
            '<label>Nueva actuación<textarea name="description" required></textarea></label><button class="primary">Anotar</button>';
        note.onsubmit = (e) => {
            e.preventDefault();
            void this.save(path + '/actions', { description: value(note, 'description') });
        };
        root.append(note);
        return root;
    }
    protected link(text: string, load: () => Promise<HTMLElement>) {
        this.nav.append(button(text, () => this.open(load)));
    }
}
class CameraCard extends Card {
    home() {
        return this.cameras(this.config.chamber_code);
    }
}
class LotCard extends Card {
    home() {
        return this.receive();
    }
    override navigation() {
        this.link('Históricos', () => this.registrations());
        this.link('Lotes', () => this.lotList());
    }
}
class MovementCard extends Card {
    home() {
        return this.lotList();
    }
}
class AppCard extends Card {
    async home() {
        this.rooms = await this.client.list<Room>('/chambers');
        return this.attention();
    }
    override navigation() {
        this.link('Cámaras', () => this.cameras());
        this.link('Lotes', () => this.lotList());
        this.link('Incidencias', () => this.incidents());
    }
}
class CardEditor extends HTMLElement {
    private config?: Config;
    private state?: Hass;
    private entries: { entry_id: string; title: string }[] = [];
    private loading = false;
    constructor() {
        super();
        this.attachShadow({ mode: 'open' });
    }
    setConfig(config: Config) {
        this.config = { ...config };
        this.render();
    }
    set hass(hass: Hass) {
        this.state = hass;
        if (!this.loading) {
            this.loading = true;
            void hass
                .callWS<{ entry_id: string; title: string }[]>({
                    type: 'config_entries/get',
                    domain: 'registros_camaras_v2',
                })
                .then((entries) => {
                    this.entries = entries;
                    this.render();
                });
        }
    }
    private change(name: string, value: string) {
        this.config = { ...this.config!, [name]: value };

        this.dispatchEvent(
            new CustomEvent('config-changed', { detail: { config: this.config }, bubbles: true, composed: true }),
        );
    }
    private render() {
        if (!this.config) return;
        const root = this.shadowRoot!;
        root.replaceChildren(element('style', style));
        const connection = element('label', undefined, 'field');
        connection.append(element('span', 'Conexión de Consignas'));
        const select = element('select');
        select.append(option('Seleccionar…', ''));
        this.entries.forEach((entry) => select.append(option(entry.title, entry.entry_id)));
        select.value = this.config.entry_id || '';
        select.addEventListener('change', () => {
            this.change('entry_id', select.value);
            this.render();
        });
        connection.append(select);
        root.append(connection);
        const text = (name: keyof Config, label: string) => {
            const field = element('label', undefined, 'field');
            field.append(element('span', label));
            const input = element('input');
            input.value = String(this.config![name] || '');
            input.addEventListener('change', () => this.change(name, input.value));
            field.append(input);
            root.append(field);
            return input;
        };
        text('title', 'Título');
        if (this.config.type.endsWith('camera-card')) {
            const chamber = text('chamber_code', 'Cámara');
            text('temperature_entity', 'Entidad de temperatura');
            text('humidity_entity', 'Entidad de humedad');
            const choices = element('datalist');
            choices.id = 'chambers';
            chamber.setAttribute('list', choices.id);
            root.append(choices);
            if (this.state && this.config.entry_id)
                void new Client(this.state, this.config.entry_id)
                    .list<Room>('/chambers')
                    .then((rooms) => {
                        for (const row of rooms) choices.append(option(row.name, row.code));
                    })
                    .catch(() => {
                        chamber.placeholder = 'Configura primero la clave de operador';
                    });
        }
        root.append(
            element(
                'p',
                'La URL y la clave de operador se configuran en la integración. Las tarjetas vienen incluidas con Consignas.',
                'muted',
            ),
        );
    }
}

customElements.define('consignas-card-editor', CardEditor);
customElements.define('consignas-camera-card', CameraCard);
customElements.define('consignas-lot-card', LotCard);
customElements.define('consignas-movement-card', MovementCard);
customElements.define('consignas-app-card', AppCard);
const registry = window as unknown as {
    customCards: { type: string; name: string; description: string; preview: boolean }[];
};
registry.customCards ||= [];
for (const [type, name, description] of definitions)
    registry.customCards.push({ type, name, description, preview: true });
