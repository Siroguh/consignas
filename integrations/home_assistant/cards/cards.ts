import { Client, errorMessage, type Data, type Command, type Hass } from './client.ts';
import { calendarDate, decimal } from './presentation.ts';
import { style } from './style.ts';

type Config = {
    type: string;
    entry_id: string;
    title?: string;
    chamber_code?: string;
};
type Room = { id: number; name: string; code: string; kind: string };
const saltingRoom = 'villarroya-01-01-102';
type Lot = { id: number; code: string; initial_quantity: string; created_on: string; revision: number };
type Portion = {
    id: number;
    parent_id: number | null;
    chamber_id: number;
    quantity: string;
    occurred_on: string;
    finished: boolean;
    fact_basis: string;
};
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
    destination_id: number | null;
    pending_portion_id: number | null;
    received_on: string;
    due_on: string;
    movement_id: number | null;
    status: string;
};
type Limits = { temperature_min: string; temperature_max: string; humidity_min: string; humidity_max: string };
type Step = Limits & { id: number; position: number; name: string; duration_days: number | null; rules: Data[] };
type Participant = { lot_id: number; quantity: string; portion_ids: number[] };
type Manual = { id: number; starts_on: string; reason: string; ending: Data | null };
type State = {
    mode: string;
    pending_since?: string;
    applied_at?: string;
    withdrawn_manual_id?: number;
    applied: Limits | null;
    nominal: Limits | null;
    active_manual_id: number | null;
    reference_lot_id: number | null;
    reference_created_on: string | null;
    step_id: number | null;
    next_stage_on: string | null;
    participants: Participant[];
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
    ['consignas-camera-card', 'Cámara', 'Consigna aplicada, plan y ocupación.'],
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
const dayCount = (n: number) => `${n} ${n === 1 ? 'día' : 'días'}`;
function elapsed(since: string) {
    const minutes = Math.max(0, Math.floor((Date.now() - Date.parse(since)) / 60000));
    const hours = Math.floor(minutes / 60);
    return hours >= 24 ? `${dayCount(Math.floor(hours / 24))} y ${hours % 24} h` : `${hours} h ${minutes % 60} min`;
}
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
function responseFields(row: HTMLElement, response: Data, maxMinutes: number) {
    row.insertAdjacentHTML(
        'beforeend',
        `<label>Gravedad<select name="severity"><option value="warning">Aviso</option><option value="error">Error</option></select></label><label>Abrir incidencia<input name="open_incident" type="checkbox"></label><label>Recuperación (min)<input type="number" min="0" required name="recovery_minutes"></label><label>Título de alerta<input name="alert_title" maxlength="255"></label>`,
    );
    row.querySelector<HTMLSelectElement>('[name=severity]')!.value = String(response.severity);
    row.querySelector<HTMLInputElement>('[name=open_incident]')!.checked = Boolean(response.open_incident);
    const recovery = row.querySelector<HTMLInputElement>('[name=recovery_minutes]')!;
    recovery.max = String(maxMinutes);
    recovery.value = String(response.recovery_minutes ?? 0);
    row.querySelector<HTMLInputElement>('[name=alert_title]')!.value = String(response.title ?? '');
    row.append(button('Quitar regla', () => row.remove()));
}
function readResponse(row: ParentNode) {
    return {
        severity: value(row, 'severity'),
        open_incident: row.querySelector<HTMLInputElement>('[name=open_incident]')!.checked,
        recovery_minutes: number(row, 'recovery_minutes'),
        title: value(row, 'alert_title') || null,
    };
}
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
    fixed: 'Consigna fija de salado',
    manual: 'Consigna manual',
    confirmed: 'Consigna aplicada',
    pending: 'Pendiente de aplicar',
    empty: 'Cámara vacía',
    unassigned: 'Sin plan',
    open: 'Abierta',
    following: 'En seguimiento',
    closed: 'Cerrada',
    active: 'Activa',
    ended: 'Finalizada',
    superseded: 'Recalculada',
    recorded: 'Registrada',
};

function setpointColumn(label: string, limits: Limits | null) {
    const column = element('section', undefined, 'metric');
    column.append(element('small', label));
    if (limits) {
        column.append(
            element('strong', `${decimal(limits.temperature_min)}–${decimal(limits.temperature_max)} °C`),
            element('strong', `${decimal(limits.humidity_min)}–${decimal(limits.humidity_max)} %`),
        );
    } else column.append(element('p', 'Sin consigna', 'muted'));
    return column;
}

function stageProgress(steps: Step[], state: State, on: string) {
    if (!state.reference_created_on) return;
    const index = steps.findIndex((step) => step.id === state.step_id);
    if (index < 0) return;
    const { position, duration_days: duration } = steps[index]!;
    const previous = steps.slice(0, index).reduce((sum, step) => sum + (step.duration_days ?? 0), 0);
    const day = days(state.reference_created_on, on) - previous + 1;
    if (day < 1 || (duration && day > duration)) return;
    const label = `Etapa ${position} · Día ${day}`;
    if (!duration) return element('div', label);
    const left = duration - day;
    const text = `${label} de ${duration} · ${left === 1 ? 'Queda' : 'Quedan'} ${dayCount(left)}`;
    const stage = element('div', text);
    const bar = element('progress');
    bar.max = duration;
    bar.value = day;
    bar.setAttribute('aria-label', text);
    stage.append(bar);
    return stage;
}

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
    private start() {
        if (!this.isConnected || !this.config || !this.ha) return;
        this.header.replaceChildren();
        if (this.config.title && this.localName !== 'consignas-camera-card')
            this.header.append(element('h2', this.config.title));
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
            element('p', 'Sin respuesta del servidor. Reintenta el mismo envío antes de continuar.'),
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
            const manual = cmd.path.match(/^\/chambers\/(\d+)\/(?:manual-|setpoint-confirmations)/);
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
        return this.rooms.filter((r) => r.kind === 'chamber' && r.code !== saltingRoom);
    }
    async receive() {
        const form = element('form');
        form.innerHTML = `<label class="field">Lote<input required name="code" maxlength="255"></label><label class="field">Piezas<input required name="quantity" inputmode="numeric" pattern="[1-9][0-9]*"></label><label class="field">Entrada en 102<input type="date" name="date" required></label><p>El lote quedará en la 102. A partir de los 15 días podrás repartirlo desde su ficha en Lotes.</p>${reason}<button class="primary">Registrar lote</button>`;
        const date = form.querySelector<HTMLInputElement>('[name=date]')!;
        date.value = date.max = today();
        form.onsubmit = (e) => {
            e.preventDefault();
            void this.save('/lots', {
                code: value(form, 'code'),
                quantity: value(form, 'quantity'),
                occurred_on: date.value,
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
        type Occupant = { id: number; intake: Pick<Intake, 'destination_id' | 'due_on'> | null };
        const [, occupancy] = await Promise.all([
            this.catalogue(),
            this.client.get<{ chambers: { lots: Occupant[] }[] }>('/occupancy'),
        ]);
        const pending = new Map<number, string>();
        for (const room of occupancy.chambers)
            for (const lot of room.lots) {
                if (lot.intake?.destination_id === null) pending.set(lot.id, lot.intake.due_on);
            }
        const root = element('div');
        root.append(
            button('Recibir lote', () => this.open(() => this.receive())),
            button('Datos pendientes', () => this.open(() => this.registrations())),
        );
        if (!this.lots.length) root.append(element('p', 'Sin lotes'));
        for (const lot of [...this.lots]
            .reverse()
            .sort((a, b) => Number(pending.has(b.id)) - Number(pending.has(a.id)))) {
            const row = element('div', undefined, 'row');
            row.append(
                button(lot.code, () => this.open(() => this.lot(lot.id)), 'link'),
                element(
                    'p',
                    `${decimal(lot.initial_quantity)} piezas · ${calendarDate(lot.created_on)} · ${days(lot.created_on)} días`,
                ),
            );
            const due = pending.get(lot.id);
            if (due)
                row.append(
                    element(
                        'strong',
                        due <= today() ? 'Reparto pendiente en 102' : `Reparto disponible el ${calendarDate(due)}`,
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
                    `102 · ${calendarDate(intake.received_on)}` +
                        (intake.destination_id
                            ? ` → ${this.room(intake.destination_id)} · ${calendarDate(intake.due_on)}`
                            : intake.pending_portion_id
                              ? ` · Reparto disponible desde el ${calendarDate(intake.due_on)}`
                              : ' · Reparto registrado'),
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
            form.innerHTML = `<label>Entrada en 102<input type="date" required name="date"></label>${intake.destination_id ? '<label>Destino<select required name="destination"></select></label>' : ''}${reason}<button>Corregir recepción</button>`;
            form.querySelector('input')!.value = intake.received_on;
            if (intake.destination_id) options(form.querySelector('select')!, this.destinations, intake.destination_id);
            form.onsubmit = (e) => {
                e.preventDefault();
                void this.save(
                    path + '/intake',
                    {
                        received_on: value(form, 'date'),
                        ...(intake.destination_id ? { destination_id: number(form, 'destination') } : {}),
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
                if (p.finished) continue;
                if (intake?.pending_portion_id === p.id) {
                    if (intake.due_on <= today()) root.append(this.distribute(p, info.route_revision, intake.due_on));
                    else root.append(element('p', `Podrás repartir estas piezas el ${calendarDate(intake.due_on)}.`));
                } else if (intake?.status !== 'pending') {
                    root.append(this.move(p), this.distribute(p, info.route_revision));
                }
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
    distribute(p: Portion, revision: number, due?: string) {
        const box = details('Repartir entre cámaras');
        const f = element('form');
        const rows = element('div');
        const rooms = this.rooms.filter((r) => r.kind === 'chamber' && r.id !== p.chamber_id);
        const available = BigInt(p.quantity.split('.')[0]!);
        const balance = element('output', '', 'field');
        const addButton = button('Añadir cámara', () => add());
        const submit = element('button', 'Registrar reparto', 'primary');
        f.innerHTML = `<label>Fecha del reparto<input type="date" name="date" required></label>`;
        const date = f.querySelector('input')!;
        date.value = date.max = today();
        date.min = due && due > p.occurred_on ? due : p.occurred_on;
        f.append(rows, addButton, balance);
        f.insertAdjacentHTML(
            'beforeend',
            `<label>Referencia en origen si hay empate<select name="reference"></select></label>${reason}`,
        );
        const reference = f.querySelector<HTMLSelectElement>('[name=reference]')!;
        let checked = this.rooms.some((r) => r.id === p.chamber_id && r.code === saltingRoom);
        let checking = false;
        f.append(submit);
        const allocations = () =>
            Array.from(rows.children, (row) => ({
                destination_id: number(row, 'destination'),
                quantity: value(row, 'quantity'),
            }));
        const count = (qty: string) => (/^[1-9]\d*$/.test(qty) ? BigInt(qty) : 0n);
        function update() {
            const items = allocations();
            const total = items.reduce((sum, item) => sum + count(item.quantity), 0n);
            const destinations = items.map((item) => item.destination_id).filter(Boolean);
            const repeated = new Set(destinations).size !== destinations.length;
            const left = available - total;
            balance.textContent = repeated
                ? 'Elige una cámara distinta en cada fila.'
                : left < 0n
                  ? `Sobran ${decimal(-left)} piezas en el reparto.`
                  : `${decimal(total)} salen · ${decimal(left)} quedan en origen`;
            submit.disabled =
                checking ||
                repeated ||
                left < 0n ||
                !items.length ||
                items.some((item) => !item.destination_id || !count(item.quantity));
            reference.required = left === 0n && reference.options.length > 0;
            reference.parentElement!.hidden = !reference.required;
            addButton.disabled = items.length >= rooms.length;
            return left;
        }
        function add() {
            const left = update();
            const row = element('fieldset');
            row.innerHTML =
                '<label>Cámara<select name="destination" required></select></label><label>Piezas<input name="quantity" required inputmode="numeric" maxlength="80" pattern="[1-9][0-9]*"></label>';
            options(row.querySelector('select')!, rooms);
            row.querySelector('input')!.value = left > 0n ? String(left) : '';
            row.append(
                button('Quitar cámara', () => {
                    row.remove();
                    update();
                }),
            );
            rows.append(row);
            update();
        }
        add();
        f.oninput = update;
        f.onchange = update;
        f.onsubmit = async (e) => {
            e.preventDefault();
            let left = update();
            if (submit.disabled) return;
            if (left === 0n && !checked) {
                checking = true;
                update();
                try {
                    const ids = await this.client.get<number[]>(`/lot-portions/${p.id}/departure-reference-choices`);
                    if (ids.length)
                        options(
                            reference,
                            ids.map((id) => ({ id, name: this.lots.find((l) => l.id === id)?.code ?? `Lote #${id}` })),
                        );
                    checked = true;
                } catch (error) {
                    this.notice.textContent = String(error);
                    return;
                } finally {
                    checking = false;
                    left = update();
                }
            }
            if (!f.isConnected || submit.disabled || !f.reportValidity()) return;
            void this.save(`/lot-portions/${p.id}/distributions`, {
                expected_route_revision: revision,
                occurred_on: date.value,
                allocations: allocations(),
                next_reference_lot_id: left === 0n ? Number(reference.value) || null : null,
                reason: value(f, 'reason'),
            });
        };
        box.append(f);
        return box;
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
        const fixed = this.rooms.some((r) => r.id === p.chamber_id && r.code === saltingRoom);
        if (fixed) f.querySelector('details')!.remove();
        else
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
                next_reference_lot_id: fixed ? null : number(f, 'reference') || null,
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
    private async stay(participant: Participant, chamber: number, on: string) {
        const portions = new Map<number, Portion>();
        let after = 0;
        do {
            const page = await this.client.get<{ data: Portion[]; next_after: number | null }>(
                `/lots/${participant.lot_id}/portions`,
                { include_consumed: 'true', limit: 100, ...(after ? { after } : {}) },
            );
            for (const p of page.data) portions.set(p.id, p);
            after = page.next_after ?? 0;
        } while (after);
        const ages: number[] = [];
        for (const id of participant.portion_ids) {
            let p = portions.get(id);
            if (!p || p.chamber_id !== chamber) return;
            // Una división no reinicia la estancia de las piezas que se quedan.
            while (p.parent_id && p.fact_basis !== 'position_confirmation') {
                const parent = portions.get(p.parent_id);
                if (!parent || parent.chamber_id !== chamber) break;
                p = parent;
            }
            ages.push(days(p.occurred_on, on));
        }
        if (!ages.length) return;
        const min = Math.min(...ages);
        const max = Math.max(...ages);
        return min === max ? dayCount(min) : `${min}–${max} días`;
    }
    async camera(room: Room) {
        const root = element('div');
        const path = `/chambers/${room.id}`;
        const snapshot = await this.client.get<{ revision: number; on: string; state: State; outside_plan: boolean }>(
            path + '/setpoint',
        );
        const { state: s, on } = snapshot;
        const adjustable = room.kind === 'chamber' && room.code !== saltingRoom && s.mode !== 'fixed';
        const [manual, stage, stays] = await Promise.all([
            s.mode === 'manual' && s.active_manual_id
                ? this.client
                      .get<{ data: Manual[] }>(path + '/manual-setpoints', { manual_id: s.active_manual_id })
                      .then(({ data }) => data.find((m) => m.id === s.active_manual_id && !m.ending))
                      .catch(() => undefined)
                : undefined,
            adjustable && s.step_id
                ? this.client
                      .get<{ current_version: { steps: Step[] } | null }>(path + '/plan', { on })
                      .then(({ current_version }) => stageProgress(current_version?.steps ?? [], s, on))
                      .catch(() => undefined)
                : undefined,
            Promise.all(s.participants.map((p) => this.stay(p, room.id, on).catch(() => undefined))),
        ]);
        if (!this.config.chamber_code) root.append(element('h3', room.name));
        const mode = element('h3', modes[s.mode] || s.mode, 'badge');
        if (adjustable && s.nominal) {
            const icon = document.createElement('ha-icon');
            icon.setAttribute(
                'icon',
                s.pending_since
                    ? 'mdi:clock-outline'
                    : s.mode === 'confirmed'
                      ? 'mdi:check-circle-outline'
                      : 'mdi:hand-back-right-outline',
            );
            icon.setAttribute('aria-hidden', 'true');
            icon.style.color =
                s.mode === 'confirmed' && !snapshot.outside_plan ? 'var(--success-color)' : 'var(--warning-color)';
            mode.prepend(icon, ' ');
        }
        if (manual) mode.append(` · ${dayCount(days(manual.starts_on, on))}`);
        root.append(mode);
        if (snapshot.outside_plan) root.append(element('p', 'Consigna fuera del rango de uno o más lotes.', 'status'));
        if (s.pending_since)
            root.append(
                element(
                    'p',
                    `${s.mode === 'manual' ? 'Cambio pendiente desde' : 'Desde'} ${this.time(s.pending_since)} · ${elapsed(s.pending_since)}`,
                    'status',
                ),
            );
        if (s.applied_at)
            root.append(
                element(
                    'p',
                    `${s.withdrawn_manual_id ? 'Último ajuste físico' : 'Aplicada el'} ${this.time(s.applied_at)}`,
                ),
            );
        if (s.mode === 'fixed') {
            root.append(setpointColumn('Durante toda la estancia', s.applied));
        } else if (s.applied || s.nominal) {
            const comparison = element('div', undefined, 'metrics');
            comparison.append(
                setpointColumn(
                    s.withdrawn_manual_id || (s.applied && !s.applied_at && !s.active_manual_id)
                        ? 'Consigna anterior'
                        : 'Aplicada',
                    s.applied,
                ),
                setpointColumn('Según el plan', s.nominal),
            );
            root.append(comparison);
        }
        if (stage) root.append(stage);
        if (s.mode === 'manual') root.append(element('p', `Motivo: ${manual?.reason || 'no disponible'}`, 'status'));
        if (s.next_stage_on) root.append(element('p', `Siguiente etapa: ${calendarDate(s.next_stage_on)}`));
        const total = s.participants.reduce((count, p) => count + BigInt(p.quantity.split('.')[0]!), 0n);
        const count = s.participants.length;
        root.append(element('h3', `${decimal(total)} piezas · ${count} ${count === 1 ? 'lote' : 'lotes'}`));
        for (const [i, p] of s.participants.entries()) {
            const lot = this.lots.find((l) => l.id === p.lot_id);
            const label = [lot?.code || p.lot_id, `${decimal(p.quantity)} piezas`, stays[i]];
            if (p.lot_id === s.reference_lot_id) label.push('Referencia');
            root.append(
                button(label.filter(Boolean).join(' · '), () => this.open(() => this.lot(p.lot_id)), 'link'),
                element('br'),
            );
        }
        const actions = element('div', undefined, 'actions');
        actions.append(
            button('Reglas de cámara', () => this.open(() => this.chamberRules(room))),
            button('Alertas de cámara', () => this.open(() => this.alerts(true, undefined, room.id))),
        );
        if (room.code === saltingRoom)
            actions.append(button('Alertas por lote en salado', () => this.open(() => this.plan(room))));
        if (adjustable)
            actions.append(
                button('Plan de la cámara', () => this.open(() => this.plan(room))),
                button(
                    s.nominal ? 'Aplicar consigna del plan' : 'Aplicar consigna del plan de otra fecha',
                    () => this.open(() => this.applyPlan(room, on, !!s.nominal)),
                    s.nominal && s.mode !== 'confirmed' ? 'primary' : '',
                ),
                button(s.nominal ? 'Aplicar otros valores' : 'Registrar consigna pasada', () =>
                    this.open(async () => {
                        const f = element('form');
                        f.innerHTML = `<h3>Consigna manual</h3><label>Inicio<input name="starts_on" type="date" required></label>
                            <label>Retirada (opcional)<input name="ends_on" type="date"></label>
                            <p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid o desde la primera recepción si la cámara estaba vacía. Si indicas una retirada, el plan quedará pendiente de aplicar desde esa fecha. Se conservarán los últimos valores hasta el siguiente ajuste o vaciado.</p>
                            ${limitsMarkup}${reason}<button class="primary">Aplicar</button>`;
                        const start = f.querySelector<HTMLInputElement>('[name=starts_on]')!;
                        const end = f.querySelector<HTMLInputElement>('[name=ends_on]')!;
                        start.max = end.max = on;
                        if (s.nominal) {
                            start.value = on;
                            showLimits(f, s.applied ?? s.nominal);
                        }
                        f.oninput = () => end.setCustomValidity('');
                        f.onsubmit = (e) => {
                            e.preventDefault();
                            if (end.value && end.value <= start.value) {
                                end.setCustomValidity('La retirada debe ser posterior al inicio.');
                                end.reportValidity();
                                return;
                            }
                            void this.save(path + '/manual-setpoints', {
                                starts_on: start.value,
                                ...(end.value ? { ends_on: end.value } : {}),
                                limits: limits(f),
                                reason: value(f, 'reason'),
                                expected_revision: snapshot.revision,
                            });
                        };
                        return f;
                    }),
                ),
            );
        const activeId = s.active_manual_id;
        if (adjustable && activeId)
            actions.append(
                button('Retirar consigna manual', () =>
                    this.open(async () => this.withdrawal(path, on, snapshot.revision, activeId, manual)),
                ),
            );
        if (adjustable)
            actions.append(
                button('Historial de consignas manuales', () =>
                    this.open(() => this.withdrawals(path, on, snapshot.revision)),
                ),
            );
        root.append(actions);
        return root;
    }
    async applyPlan(room: Room, on: string, occupied: boolean) {
        const path = `/chambers/${room.id}/setpoint-confirmations`;
        const f = element('form');
        f.innerHTML = `<label>Fecha de ajuste<input type="date" name="applied_on" required></label>
            <p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid o desde la primera recepción si la cámara estaba vacía. Se respetan los ajustes posteriores.</p>
            <div aria-live="polite"></div><button class="primary" disabled>Aplicar</button>`;
        f.prepend(element('h3', room.name));
        const date = f.querySelector('input')!;
        date.max = on;
        const preview = f.querySelector('div')!;
        const save = f.querySelector('button')!;
        let request = 0;
        const update = async () => {
            const seq = ++request;
            save.disabled = true;
            const applied_on = date.value;
            preview.replaceChildren();
            if (!applied_on || applied_on > on) return;
            preview.textContent = 'Consultando el plan…';
            try {
                const { revision, step_id, nominal } = await this.client.get<{
                    revision: number;
                    step_id: number;
                    nominal: Limits;
                }>(path + '/create', { applied_on });
                if (seq !== request) return;
                preview.replaceChildren(
                    setpointColumn(`Plan del ${calendarDate(applied_on)}`, nominal),
                    element(
                        'p',
                        'Se registrarán estos valores como aplicados en la fecha elegida. El equipo se ajusta en la cámara.',
                    ),
                );
                save.disabled = false;
                f.onsubmit = (e) => {
                    e.preventDefault();
                    if (!save.disabled && applied_on === date.value && seq === request)
                        void this.save(path, { expected_revision: revision, step_id, applied_on });
                };
            } catch (error) {
                if (seq === request)
                    preview.textContent = error instanceof Error ? error.message : 'No se pudo consultar el plan.';
            }
        };
        f.onsubmit = (e) => e.preventDefault();
        date.oninput = () => void update();
        if (occupied) {
            date.value = on;
            await update();
        }
        f.append(button('Volver a la cámara', () => this.open(() => this.cameras(room.code))));
        return f;
    }
    manualLabel(m: Manual) {
        const until = m.ending ? calendarDate(String(m.ending.effective_on)) : 'vigente';
        return `#${m.id} · ${calendarDate(m.starts_on)} → ${until} · ${m.reason}`;
    }
    withdrawal(path: string, on: string, revision: number, id: number, m?: Manual) {
        const f = element('form');
        f.innerHTML = `<label>Fecha de retirada<input name="ends_on" type="date" required></label><p>La consigna del plan quedará pendiente de aplicar. Se conservarán los últimos valores hasta el siguiente ajuste o vaciado.</p><p>Hoy: al guardar. Fechas pasadas: a las 00:00 de Madrid.</p>${reason}<button class="primary">${m?.ending ? 'Corregir fecha de retirada' : 'Retirar consigna manual'}</button>`;
        f.prepend(element('h3', m ? this.manualLabel(m) : `Consigna manual vigente #${id}`));
        const end = f.querySelector<HTMLInputElement>('[name=ends_on]')!;
        if (m) end.min = m.starts_on;
        end.max = m?.ending ? String(m.ending.effective_on) : on;
        if (!m?.ending) {
            end.value = on;
            f.querySelector<HTMLInputElement>('[name=reason]')!.value = 'Retirada de la consigna manual';
        }
        f.onsubmit = (e) => {
            e.preventDefault();
            void this.save(path + '/manual-setpoint-withdrawals', {
                manual_id: id,
                ends_on: end.value,
                reason: value(f, 'reason'),
                expected_revision: revision,
            });
        };
        return f;
    }
    async withdrawals(path: string, on: string, revision: number, before?: number) {
        const page = await this.client.get<{ data: Manual[]; next_before: number | null }>(path + '/manual-setpoints', {
            ...(before ? { before } : {}),
            limit: 25,
        });
        const root = element('div');
        root.append(element('h3', 'Consignas manuales'));
        if (!page.data.length) root.append(element('p', 'No hay consignas manuales registradas.'));
        for (const m of page.data) {
            const label = this.manualLabel(m);
            root.append(
                m.ending
                    ? button(label, () => this.open(async () => this.withdrawal(path, on, revision, m.id, m)))
                    : element('p', label),
            );
        }
        if (page.next_before)
            root.append(
                button('Anteriores', () => this.open(() => this.withdrawals(path, on, revision, page.next_before!))),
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
    async chamberRules(room: Room) {
        const path = `/chambers/${room.id}/alert-rule-versions`;
        const [{ data }, catalogue] = await Promise.all([
            this.client.get<{ data: { revision: number; effective_at: string; rules: Data[] }[] }>(path),
            this.client.get<{ conditions: { key: string; limits: string[] }[]; max_duration_minutes: number }>(
                '/alert-conditions',
            ),
        ]);
        const sensors: { id: number; metric: string; name: string }[] = [];
        const at = new Date().toISOString();
        let after = 0;
        do {
            const page = await this.client.get<{ data: typeof sensors; next_after: number | null }>(
                `/chambers/${room.id}/sensors`,
                { at, ...(after ? { after } : {}) },
            );
            sensors.push(...page.data);
            after = page.next_after ?? 0;
        } while (after);
        const current = data[0];
        const form = element('form'),
            rows = element('div');
        form.append(
            element('h3', `${room.name} · Reglas de cámara`),
            element(
                'p',
                current
                    ? `Versión ${current.revision} desde ${this.time(current.effective_at)}`
                    : 'Sin versión publicada',
            ),
            element(
                'p',
                'Se aplican también sin lotes. La publicación sustituye todas las reglas desde el próximo corte de cinco minutos. Para desactivarlas, quítalas y publica.',
            ),
        );
        const labels: Record<string, string> = {
            above: 'Por encima',
            below: 'Por debajo',
            outside: 'Fuera del intervalo',
            missing: 'Sin datos válidos',
            invalid: 'Muestras inválidas',
        };
        const add = (rule: Data) => {
            const row = element('fieldset');
            row.innerHTML = `<label>Clave<input name="key" required maxlength="80" pattern="[A-Za-z0-9_\\-]+"></label>
                <label>Magnitud<select name="metric"><option value="temperature">Temperatura</option><option value="humidity">Humedad</option></select></label>
                <label>Sensor<select name="sensor_id"></select></label><label>Condición<select required name="condition"></select></label>
                <label>Mínimo<input name="minimum" type="number" step="any"></label><label>Máximo<input name="maximum" type="number" step="any"></label>
                <label>Duración (min)<input name="duration_minutes" type="number" min="1" required></label>
                <label>Ventana móvil (min, vacía para continua)<input name="window_minutes" type="number" min="1"></label>`;
            const condition = row.querySelector<HTMLSelectElement>('[name=condition]')!;
            for (const c of catalogue.conditions) condition.append(option(labels[c.key] ?? c.key, c.key));
            const sensor = row.querySelector<HTMLSelectElement>('[name=sensor_id]')!;
            sensor.append(option('Todos los de esta magnitud', ''));
            for (const s of sensors) sensor.append(option(s.name, String(s.id)));
            if (rule.sensor_id && !sensors.some((s) => s.id === rule.sensor_id))
                sensor.append(option(`#${rule.sensor_id} · Sin asignación actual`, String(rule.sensor_id)));
            for (const field of row.querySelectorAll<HTMLInputElement>('[name]'))
                field.value = String(rule[field.name] ?? '');
            for (const field of row.querySelectorAll<HTMLInputElement>('[name$=_minutes]'))
                field.max = String(catalogue.max_duration_minutes);
            const update = () => {
                const limits = catalogue.conditions.find((c) => c.key === condition.value)?.limits ?? [];
                for (const name of ['minimum', 'maximum']) {
                    const input = row.querySelector<HTMLInputElement>(`[name=${name}]`)!;
                    input.required = limits.includes(name);
                    input.disabled = input.parentElement!.hidden = !input.required;
                }
                for (const opt of sensor.options) {
                    const mapped = sensors.find((s) => s.id === Number(opt.value));
                    opt.disabled = !!mapped && mapped.metric !== value(row, 'metric');
                }
                if (sensor.selectedOptions[0]?.disabled) sensor.value = '';
            };
            condition.onchange = update;
            row.querySelector<HTMLSelectElement>('[name=metric]')!.onchange = update;
            update();
            responseFields(row, rule.response as Data, catalogue.max_duration_minutes);
            rows.append(row);
        };
        for (const rule of current?.rules ?? []) add(rule);
        form.append(
            rows,
            button('Añadir regla', () =>
                add({
                    metric: 'temperature',
                    condition: 'missing',
                    response: { severity: 'warning', open_incident: false },
                }),
            ),
        );
        form.insertAdjacentHTML('beforeend', `${reason}<button class="primary">Publicar reglas</button>`);
        form.onsubmit = (e) => {
            e.preventDefault();
            const rules = Array.from(rows.children, (row) => {
                const bound = (name: string) =>
                    row.querySelector<HTMLInputElement>(`[name=${name}]`)!.disabled ? null : value(row, name);
                return {
                    key: value(row, 'key'),
                    metric: value(row, 'metric'),
                    sensor_id: number(row, 'sensor_id') || null,
                    condition: value(row, 'condition'),
                    minimum: bound('minimum'),
                    maximum: bound('maximum'),
                    duration_minutes: number(row, 'duration_minutes'),
                    window_minutes: number(row, 'window_minutes') || null,
                    response: readResponse(row),
                };
            });
            void this.save(path, { expected_revision: current?.revision ?? 0, reason: value(form, 'reason'), rules });
        };
        form.append(element('h3', 'Calidad de captura · 24 h'));
        for (const s of sensors) form.append(button(s.name, () => this.open(() => this.quality(s))));
        return form;
    }
    async quality(sensor: { id: number; name: string }) {
        const root = element('div');
        const { data } = await this.client.get<{
            data: { reason: string; from: string; to: string; windows: number }[];
        }>(`/sensors/${sensor.id}/quality`);
        root.append(element('h3', `${sensor.name} · Calidad de captura · 24 h`));
        const labels: Record<string, string> = {
            missing: 'Sin muestras',
            invalid: 'Sin valores válidos',
            mixed: 'Muestras válidas e inválidas',
        };
        if (!data.length) root.append(element('p', 'Sin problemas de captura'));
        for (const gap of data)
            root.append(
                element(
                    'p',
                    `${labels[gap.reason] ?? gap.reason} · ${this.time(gap.from)} – ${this.time(gap.to)} · ${gap.windows} intervalos`,
                ),
            );
        return root;
    }
    async plan(room: Room) {
        const path = `/chambers/${room.id}/plan`;
        const fixed = room.code === saltingRoom;
        const [{ plan, current_version: v }, defaults] = await Promise.all([
            this.client.get<{
                plan: { id: number } | null;
                current_version: { title: string; steps: Step[]; revision: number } | null;
            }>(path),
            this.client.get<{ plan_rules: Data[]; max_duration_minutes: number; salting_limits: Limits }>(
                '/alert-conditions',
            ),
        ]);
        const f = element('form');
        if (fixed) f.append(setpointColumn('Consigna fija de salado', defaults.salting_limits));
        else {
            f.innerHTML = `<label>Título<input name="title" required></label><p>Duración en días. Deja vacía solo la última etapa.</p>`;
            f.querySelector('input')!.value = v?.title || room.name;
        }
        const stages = element('div');
        const stage = (step?: Step) => {
            const box = element('fieldset');
            if (!fixed)
                box.innerHTML = `<label>Etapa<input required name="name"></label><label>Días<input type="number" min="1" name="days"></label>${limitsMarkup}`;
            if (step && !fixed) {
                box.querySelector('input')!.value = step.name;
                box.querySelector<HTMLInputElement>('[name=days]')!.value = String(step.duration_days || '');
                showLimits(box, step);
            }
            const rules = details('Reglas de alertas');
            rules.open = true;
            const add = (r: Data) => {
                const row = element('fieldset');
                row.innerHTML = `<select aria-label="Magnitud" name="metric"><option value="temperature">Temperatura</option><option value="humidity">Humedad</option></select><select name="mode" aria-label="Modo"><option value="continuous">Continua</option><option value="cumulative">Acumulada</option></select><label>Tolerancia inferior<input name="permitted_below" required></label><label>Tolerancia superior<input name="permitted_above" required></label><label>Horas<input name="duration_hours" required></label><label>Ventana en horas (acumulada)<input name="window_hours"></label>`;
                for (const field of row.querySelectorAll<HTMLInputElement>('[name]'))
                    field.value = String(r[field.name] ?? '');
                responseFields(row, r.response as Data, defaults.max_duration_minutes);
                rules.append(row);
            };
            for (const r of step ? step.rules : defaults.plan_rules) add(r);
            rules.append(button('Añadir regla', () => add(defaults.plan_rules[0])));
            box.append(rules);
            if (!fixed) box.append(button('Quitar etapa', () => box.remove()));
            stages.append(box);
        };
        if (fixed) stage(v?.steps[0]);
        else if (v) v.steps.forEach(stage);
        else stage();
        f.append(stages);
        if (!fixed) f.append(button('Añadir etapa', () => stage()));
        f.insertAdjacentHTML(
            'beforeend',
            `${reason}<button class="primary">${fixed ? 'Guardar reglas' : 'Publicar versión'}</button>`,
        );
        f.onsubmit = (e) => {
            e.preventDefault();
            const steps = Array.from(stages.children, (box) => ({
                name: fixed ? 'Salado' : value(box, 'name'),
                duration_days: fixed ? null : number(box, 'days') || null,
                ...(fixed ? defaults.salting_limits : limits(box)),
                rules: Array.from(box.querySelectorAll('details fieldset'), (row) => ({
                    metric: value(row, 'metric'),
                    mode: value(row, 'mode'),
                    permitted_below: value(row, 'permitted_below'),
                    permitted_above: value(row, 'permitted_above'),
                    duration_hours: value(row, 'duration_hours'),
                    window_hours: value(row, 'mode') === 'cumulative' ? value(row, 'window_hours') || null : null,
                    response: readResponse(row),
                })),
            }));
            void this.save(plan ? `/plans/${plan.id}/versions` : path, {
                title: fixed ? 'Salado' : value(f, 'title'),
                steps,
                reason: value(f, 'reason'),
                ...(plan ? { expected_revision: v!.revision } : {}),
            });
        };
        const root = element('div');
        root.append(
            element(
                'h3',
                fixed ? 'Alertas por lote en salado' : `${room.name} · ${v ? `Versión ${v.revision}` : 'Nuevo plan'}`,
            ),
        );
        if (!plan && !fixed) {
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
    async alerts(active = true, before?: number, chamber?: number) {
        const root = element('div');
        type Alert = {
            id: number;
            title: string;
            severity: string;
            chamber_id: number;
            threshold_at: string;
            incident_id: number | null;
        };
        const page = await this.client.get<{ data: Alert[]; next_before: number | null }>('/alerts', {
            active,
            ...(before ? { before } : {}),
            ...(chamber ? { chamber_id: chamber } : {}),
        });
        root.append(
            element('h3', active ? 'Alertas activas' : 'Alertas finalizadas'),
            button(active ? 'Ver finalizadas' : 'Ver activas', () =>
                this.open(() => this.alerts(!active, undefined, chamber)),
            ),
        );
        if (!page.data.length) root.append(element('p', 'Sin alertas'));
        for (const a of page.data) {
            const row = element('div');
            row.append(
                button(
                    `${a.severity === 'warning' ? 'Aviso' : 'Error'} · ${a.title}`,
                    () => this.open(() => this.alert(a.id)),
                    'link',
                ),
                element('p', `${this.room(a.chamber_id)} · ${this.time(a.threshold_at)}`),
            );
            if (a.incident_id)
                row.append(button('Ver incidencia', () => this.open(() => this.incident(a.incident_id!))));
            root.append(row);
        }
        if (page.next_before)
            root.append(button('Anteriores', () => this.open(() => this.alerts(active, page.next_before!, chamber))));
        return root;
    }
    async alert(id: number, before?: number) {
        const root = element('div');
        const path = `/alerts/${id}`;
        const [alert, page] = await Promise.all([
            this.client.get<{
                starts_at: string;
                ends_at: string;
                active: boolean;
                threshold_at: string;
                details: Data;
                incident_id: number | null;
                condition: string;
            }>(path),
            this.client.get<{ data: Data[]; next_before: number | null }>(
                path + '/measurements',
                before ? { before } : {},
            ),
        ]);
        const d = alert.details;
        const minutes = (us: unknown) => (Number(us) / 60000000).toLocaleString('es-ES', { maximumFractionDigits: 2 });
        root.append(
            element('h3', String(d.title)),
            element('p', `Inicio: ${this.time(alert.starts_at)} · Umbral: ${this.time(alert.threshold_at)}`),
            element('p', `${alert.active ? 'Evaluada hasta' : 'Fin'}: ${this.time(alert.ends_at)}`),
            element(
                'p',
                `${alert.condition === 'missing' ? 'Sin datos válidos' : 'Condición observada'}: ${minutes(d.measured_microseconds)} min · Desconocido: ${minutes(d.unknown_microseconds)} min`,
            ),
        );
        if (alert.incident_id)
            root.append(button('Ver incidencia', () => this.open(() => this.incident(alert.incident_id!))));
        root.append(element('h3', 'Mediciones actuales del periodo'));
        if (!page.data.length) root.append(element('p', 'Sin mediciones'));
        for (const w of page.data)
            root.append(
                element(
                    'p',
                    `#${w.sensor_id} · ${this.time(String(w.starts_at))} · ${w.mean ?? '—'} ${w.unit} · ${w.lane === 'live' ? 'Directa' : 'Recorder'}`,
                ),
            );
        if (page.next_before)
            root.append(button('Más mediciones', () => this.open(() => this.alert(id, page.next_before!))));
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
        this.link('Alertas', () => this.alerts());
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
        this.link('Alertas', () => this.alerts());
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
        if (this.config.type.endsWith('camera-card')) {
            const chamber = text('chamber_code', 'Cámara');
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
        } else text('title', 'Título');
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
