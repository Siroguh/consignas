import {
    Client,
    Draft,
    errorMessage,
    matchOperation,
    type Data,
    type Hass,
    type Operation,
    type Reply,
} from './client.ts';
import { button, element, fields, type Field } from './fields.ts';
import { style } from './style.ts';
import { calendarDate, decimal, readingFormat, sensorName } from './presentation.ts';

type Config = {
    type: string;
    entry_id: string;
    title?: string;
    chamber_id?: number;
    chamber_code?: string;
    temperature_entity?: string;
    humidity_entity?: string;
};
type Content = {
    kind: string;
    text?: string;
    href?: string;
    title?: string;
    empty?: string;
    entries?: { label: string; content: Content }[];
    technical?: { label: string; content: Content }[];
    items?: Content[];
    columns?: { label: string; numeric?: boolean }[];
    rows?: { cells: Content[]; detail: Content; href?: string }[];
};
const definitions = [
    ['consignas-camera-card', 'Consignas · Cámara', 'Lecturas físicas, consignas, ocupación y plan de la cámara.'],
    ['consignas-lot-card', 'Consignas · Nuevo lote', 'Recepción de lotes y acceso a sus fichas.'],
    ['consignas-movement-card', 'Consignas · Movimientos', 'Ubicaciones, traslados, correcciones e historial.'],
    ['consignas-app-card', 'Consignas · Aplicación', 'Cámaras, lotes, planes, incidencias y todas las operaciones.'],
] as const;

class ConsignasCard extends HTMLElement {
    static cardType = 'consignas-app-card';
    static getConfigElement() {
        return document.createElement('consignas-card-editor');
    }
    static getStubConfig() {
        return { type: `custom:${this.cardType}`, entry_id: '' };
    }
    config?: Config;
    private state?: Hass;
    private client?: Client;
    private draft?: Draft;
    private operations: Operation[] = [];
    private started = false;
    private generation = 0;
    private timer?: ReturnType<typeof setInterval>;
    private homeVisible = false;
    private busy = false;
    private view?: Data;
    private status = element('p', '', 'status');
    private body = element('div', undefined, 'body');
    private toolbar = element('div', undefined, 'toolbar');
    private heading = element('h2', 'Consignas');
    private card = document.createElement('ha-card');
    private live?: HTMLElement;
    private search = '';

    constructor() {
        super();
        this.attachShadow({ mode: 'open' });
        const css = element('style', style);
        this.status.setAttribute('role', 'status');
        this.status.setAttribute('aria-live', 'polite');
        this.heading.tabIndex = -1;
        this.body.tabIndex = -1;
        this.card.append(this.heading, this.toolbar, this.status, this.body);
        this.shadowRoot!.append(css, this.card);
    }
    setConfig(config: Config) {
        if (!config || !config.type) throw new Error('Configura el tipo de tarjeta.');
        if (JSON.stringify(this.config) === JSON.stringify(config)) return;
        this.config = { ...config };
        this.started = false;
        this.generation++;
        this.client = undefined;
        this.draft = undefined;
        this.heading.textContent =
            config.title || definitions.find(([type]) => config.type.endsWith(type))?.[1] || 'Consignas';
        if (this.state && this.isConnected) void this.start();
    }
    set hass(hass: Hass) {
        this.state = hass;
        if (this.client) this.client.hass = hass;
        this.updateLive();
        if (!this.started && this.isConnected) void this.start();
    }
    getCardSize() {
        return this.config?.type.endsWith('camera-card') ? 6 : 8;
    }
    connectedCallback() {
        if (!this.started && this.state) void this.start();
        this.timer = setInterval(() => {
            if (this.homeVisible && !this.busy && !this.draft?.pending && this.config?.type.endsWith('camera-card'))
                void this.home();
        }, 60000);
    }
    disconnectedCallback() {
        clearInterval(this.timer);
    }
    private message(text: string, error = false) {
        this.status.textContent = text;
        this.status.className = `status${error ? ' error' : ''}`;
    }
    private async task(action: () => Promise<void>) {
        if (this.busy) return;
        this.busy = true;
        this.card.setAttribute('aria-busy', 'true');
        try {
            await action();
        } catch (error) {
            this.message(
                error instanceof Error ? error.message : String((error as { message?: string })?.message || error),
                true,
            );
        } finally {
            this.busy = false;
            this.card.removeAttribute('aria-busy');
            if (!this.started && this.state && this.isConnected) {
                this.body.replaceChildren();
                void this.start();
            }
        }
    }
    private async start() {
        if (!this.config || !this.state || this.started || this.busy) return;
        this.started = true;
        if (!this.config.entry_id) {
            this.message('Selecciona la conexión de Consignas en el editor de esta tarjeta.');
            return;
        }
        const generation = this.generation;
        await this.task(async () => {
            this.client = new Client(this.state!, this.config!.entry_id);
            this.draft = new Draft(
                sessionStorage,
                `consignas:draft:${this.config!.entry_id}:${this.config!.type}:${this.config!.chamber_id || this.config!.chamber_code || ''}:${this.config!.title || ''}`,
            );
            const catalogue = await this.client.get('/operations');
            if (generation !== this.generation) return;
            if (catalogue.protocol_version !== 1 || !Array.isArray(catalogue.operations))
                throw new Error('La versión del servidor no es compatible.');
            this.operations = catalogue.operations as unknown as Operation[];
            this.navigation();
            if (this.draft.pending) {
                this.show(this.draft.pending.review ?? this.draft.pending.form, this.draft.pending.command.data);
                this.message(
                    this.draft.pending.review
                        ? 'Hay una revisión pendiente de confirmación.'
                        : 'Hay una operación pendiente. Reintenta para recuperar su recibo.',
                );
            } else await this.loadHome();
        });
        if (!this.operations.length) {
            this.toolbar.replaceChildren(
                button('Reintentar conexión', () => {
                    this.started = false;
                    return this.start();
                }),
            );
        }
    }
    private async home() {
        await this.task(() => this.loadHome());
    }
    private async loadHome() {
        if (this.draft?.pending) {
            this.show(this.draft.pending.review ?? this.draft.pending.form, this.draft.pending.command.data);
            return;
        }
        this.message('');
        this.homeVisible = true;
        if (this.config!.type.endsWith('camera-card')) await this.camera();
        else if (this.config!.type.endsWith('lot-card')) this.show(await this.client!.get('/forms/post-lots'));
        else if (this.config!.type.endsWith('movement-card')) await this.navigate('/workspace/lots');
        else this.menu();
    }
    private navigation() {
        this.toolbar.replaceChildren();
        if (this.draft?.pending) return;
        this.toolbar.append(
            button('Inicio', () => this.home()),
            button('Toda la aplicación', () => this.menu()),
        );
    }
    private menu() {
        if (this.draft?.pending) return;
        this.homeVisible = false;
        this.live = undefined;
        this.view = undefined;
        this.message('');
        this.navigation();
        const nav = element('nav', undefined, 'nav');
        nav.setAttribute('aria-label', 'Secciones de Consignas');
        for (const [label, path] of [
            ['Lotes', 'lots'],
            ['Cámaras', 'chambers'],
            ['Planes', 'plans'],
            ['Incidencias', 'incidents'],
            ['Sensores', 'sensors'],
        ]) {
            nav.append(button(label, () => this.task(() => this.navigate(`/workspace/${path}`))));
        }
        const search = element('input');
        search.type = 'search';
        search.placeholder = 'Buscar una operación…';
        search.setAttribute('aria-label', 'Buscar una operación');
        search.className = 'search';
        search.value = this.search;
        const list = element('div');
        const draw = () => {
            list.replaceChildren();
            const groups = new Map<string, Operation[]>();
            for (const op of this.operations.filter((op) =>
                `${op.title} ${op.group}`.toLocaleLowerCase().includes(this.search.toLocaleLowerCase()),
            ))
                groups.set(op.group, [...(groups.get(op.group) || []), op]);
            for (const [group, ops] of groups) {
                list.append(element('h3', group));
                const links = element('div', undefined, 'actions');
                for (const op of ops)
                    links.append(
                        button(op.title, () =>
                            this.task(async () => this.show(await this.client!.get(`/forms/${op.id}`))),
                        ),
                    );
                list.append(links);
            }
        };
        search.addEventListener('input', () => {
            this.search = search.value;
            draw();
        });
        draw();
        this.body.replaceChildren(nav, search, list);
    }
    private async navigate(href: string) {
        if (href === '/operations' || href === '/') {
            this.menu();
            return;
        }
        const { operation, parameters, query, form } = matchOperation(this.operations, href);
        this.homeVisible = false;
        this.live = undefined;
        if (form) this.show(await this.client!.get(`/forms/${operation.id}`, parameters));
        else {
            const path = new URL(href, 'https://consignas.invalid').pathname;
            this.show(await this.client!.get(path, query));
        }
    }
    private show(view: Data, saved?: Data) {
        this.view = view;
        this.homeVisible = false;
        this.live = undefined;
        this.body.replaceChildren();
        this.navigation();
        this.body.append(element('h3', String(view.title || 'Consignas')));
        if (typeof view.description === 'string') this.body.append(element('p', view.description, 'muted'));
        if (typeof view.summary === 'string') this.body.append(element('p', view.summary, 'muted'));
        if (view.kind === 'form') this.form(view, saved);
        else if (view.kind === 'review') this.review(view);
        else {
            const definitions = (view.fields || []) as unknown as Field[];
            if (definitions.length) {
                const details = element('details');
                details.append(element('summary', 'Filtros de consulta'));
                this.form({ ...view, kind: 'form', method: 'get', fields: view.fields }, undefined, details);
                this.body.append(details);
            }
            const links = Array.isArray(view.links) ? (view.links as Data[]) : [];
            this.links(links.filter((link) => !link.write));
            const editing = links.filter((link) => link.write);
            if (editing.length > 1) {
                const details = element('details');
                details.append(element('summary', 'Registrar o modificar datos'));
                this.links(editing, details);
                this.body.append(details);
            } else this.links(editing);
            this.content(view.content as unknown as Content, this.body);
            if (view.details) {
                const details = element('details');
                details.append(element('summary', 'Más información'));
                this.content(view.details as unknown as Content, details);
                this.body.append(details);
            }
            this.links(view.pagination);
        }
        this.body.scrollTop = 0;
        this.heading.focus({ preventScroll: true });
    }
    private links(value: Data[string], parent: HTMLElement = this.body) {
        if (!Array.isArray(value)) return;
        const links = element('div', undefined, 'actions');
        for (const item of value as Data[])
            if (typeof item.href === 'string')
                links.append(
                    button(String(item.label || 'Abrir'), () => this.task(() => this.navigate(String(item.href)))),
                );
        if (links.childElementCount) parent.append(links);
    }
    private content(node: Content | undefined, parent: HTMLElement) {
        if (!node) return;
        if (node.kind === 'value') {
            const value = node.href
                ? button(node.text || 'Ver', () => this.task(() => this.navigate(node.href!)), 'link')
                : element('span', node.text || '—');
            if (node.title) value.title = node.title;
            parent.append(value);
            return;
        }
        if (node.kind === 'record') {
            const dl = element('dl');
            for (const entry of node.entries || []) {
                const div = element('div');
                div.append(element('dt', entry.label));
                const dd = element('dd');
                this.content(entry.content, dd);
                div.append(dd);
                dl.append(div);
            }
            if (dl.childElementCount) parent.append(dl);
            if (node.technical?.length) {
                const details = element('details', undefined, 'technical');
                details.append(element('summary', 'Detalles técnicos y referencias internas'));
                this.content({ kind: 'record', entries: node.technical }, details);
                parent.append(details);
            }
            return;
        }
        if (node.kind === 'list') {
            if (!node.items?.length) {
                parent.append(element('p', node.empty || 'No hay registros.', 'muted'));
                return;
            }
            const list = element('ul');
            for (const item of node.items) {
                const li = element('li');
                this.content(item, li);
                list.append(li);
            }
            parent.append(list);
            return;
        }
        if (node.kind === 'table') {
            const wrap = element('div', undefined, 'table');
            wrap.tabIndex = 0;
            wrap.setAttribute('role', 'region');
            wrap.setAttribute('aria-label', 'Registros de la consulta; desplaza para ver todas las columnas');
            const table = element('table');
            table.append(element('caption', 'Registros de la consulta'));
            const head = element('thead');
            const tr = element('tr');
            for (const col of [...(node.columns || []), { label: 'Detalle' }]) {
                const th = element('th', col.label);
                th.scope = 'col';
                tr.append(th);
            }
            head.append(tr);
            table.append(head);
            const body = element('tbody');
            for (const row of node.rows || []) {
                const tr = element('tr');
                for (const [index, cell] of row.cells.entries()) {
                    const td = element('td');
                    if (node.columns?.[index]?.numeric) td.className = 'numeric';
                    this.content(cell, td);
                    tr.append(td);
                }
                const td = element('td');
                if (
                    row.detail &&
                    (row.detail.entries?.length || row.detail.technical?.length || row.detail.kind !== 'record')
                ) {
                    const details = element('details');
                    details.append(element('summary', 'Más información'));
                    this.content(row.detail, details);
                    td.append(details);
                }
                if (row.href) td.append(button('Abrir ficha', () => this.task(() => this.navigate(row.href!)), 'link'));
                tr.append(td);
                body.append(tr);
            }
            table.append(body);
            wrap.append(table);
            parent.append(wrap);
        }
    }
    private form(view: Data, saved?: Data, parent: HTMLElement = this.body) {
        const form = element('form');
        const inputs = element('fieldset');
        inputs.style.border = '0';
        inputs.style.padding = '0';
        const definitions = view.fields as unknown as Field[];
        const collect = fields(inputs, definitions, saved);
        inputs.disabled = Boolean(this.draft?.pending) || view.blocked === true;
        const actions = element('div', undefined, 'actions sticky');
        const submit = element(
            'button',
            this.draft?.pending
                ? 'Reintentar la misma operación'
                : String(view.submit_label || (view.method === 'get' ? 'Consultar' : 'Guardar cambios')),
            'primary',
        );
        submit.type = 'submit';
        submit.disabled = view.blocked === true;
        actions.append(submit);
        form.append(inputs, actions);
        parent.append(form);
        form.addEventListener('submit', (event) => {
            event.preventDefault();
            void this.task(async () => {
                this.message('');
                submit.disabled = true;
                try {
                    const data = collect();
                    if (view.method === 'get') {
                        const query: Data = {};
                        for (const field of definitions)
                            if (data[field.name] !== null && data[field.name] !== '') {
                                query[field.name] =
                                    field.kind === 'datetime-local'
                                        ? `${data[field.name]}${String(data[field.name]).endsWith('Z') ? '' : 'Z'}`
                                        : data[field.name];
                            }
                        const result = await this.client!.get(String(view.action), query);
                        this.show(result);
                        return;
                    }
                    if (!this.draft!.pending)
                        data['command_id' in data ? 'command_id' : '_command_id'] = crypto.randomUUID();
                    this.draft!.freeze({ method: String(view.method), path: String(view.action), data }, view);
                    inputs.disabled = true;
                    await this.send();
                } finally {
                    submit.disabled = false;
                    inputs.disabled = Boolean(this.draft?.pending) || view.blocked === true;
                    submit.textContent = this.draft?.pending
                        ? 'Reintentar la misma operación'
                        : String(view.submit_label || 'Guardar cambios');
                    this.navigation();
                }
            });
        });
    }
    private review(view: Data) {
        this.body.append(
            element('p', 'Revisa estos cambios concretos en los movimientos posteriores antes de confirmar.'),
        );
        this.content(view.content as unknown as Content, this.body);
        const actions = element('div', undefined, 'actions sticky');
        actions.append(
            button(
                'Confirmar los cambios revisados',
                () =>
                    this.task(async () => {
                        this.draft!.confirmReview();
                        this.show(this.draft!.pending!.form, this.draft!.pending!.command.data);
                        await this.send();
                    }),
                'primary',
            ),
        );
        actions.append(
            button('Volver al borrador', () => {
                const pending = this.draft!.pending!;
                this.draft!.clear();
                this.show(pending.form, pending.command.data);
            }),
        );
        this.body.append(actions);
    }
    private async send() {
        let reply: Reply;
        const generation = this.generation;
        try {
            reply = await this.draft!.send(this.client!);
        } catch (error) {
            this.navigation();
            throw new Error(
                `No hay confirmación. El borrador está guardado para reintentar sin duplicar. ${error instanceof Error ? error.message : ''}`,
            );
        }
        if (generation !== this.generation) return;
        if (!reply.ok) {
            this.message(errorMessage(reply), true);
            return;
        }
        if (reply.result.kind === 'review') {
            this.show(reply.result);
            return;
        }
        this.message('Operación guardada.');
        this.status.className = 'status success';
        this.body.replaceChildren(element('p', 'La aplicación ha confirmado la operación.'));
        const destination = String(reply.result.destination || '/operations');
        this.body.append(button('Ver resultado', () => this.task(() => this.navigate(destination)), 'primary'));
        this.navigation();
    }
    private async camera() {
        let chamber: Data | undefined;
        let page = 1;
        do {
            const result = await this.client!.get('/workspace/chambers', { per_page: 100, page });
            const data = result.data as Data;
            const rows = data.data as Data[];
            chamber = rows.find((row) =>
                this.config!.chamber_id ? row.id === this.config!.chamber_id : row.code === this.config!.chamber_code,
            );
            if (chamber || !data.next_page_url) break;
            page++;
        } while (page <= 100);
        if (!chamber)
            throw new Error(
                'Selecciona una cámara existente en el editor. Esta cámara no está disponible en Consignas.',
            );
        const id = Number(chamber.id);
        this.heading.textContent = this.config!.title || String(chamber.name);
        const result = await this.client!.get(`/workspace/chambers/${id}/setpoint`);
        const data = result.data as Data;
        if (!data.state || data.deferred) throw new Error('La cámara está sincronizando. Actualiza en unos instantes.');
        const state = data.state as Data;
        this.navigation();
        this.body.replaceChildren();
        this.live = element('div', undefined, 'metrics');
        this.body.append(this.live);
        this.updateLive();
        this.body.append(
            element(
                'span',
                (
                    {
                        empty: 'Cámara vacía',
                        unassigned: 'Sin plan aplicable',
                        manual: 'Consigna manual',
                        automatic: 'Consigna automática',
                    } as Record<string, string>
                )[String(state.mode)] || String(state.mode),
                'badge',
            ),
        );
        this.body.append(element('h3', 'Consigna efectiva'));
        const applied = state.applied as Data | null;
        this.body.append(
            element(
                'p',
                applied
                    ? `Temperatura: ${decimal(applied.temperature_min)}–${decimal(applied.temperature_max)} °C · Humedad: ${decimal(applied.humidity_min)}–${decimal(applied.humidity_max)} %`
                    : 'Sin consigna definida.',
            ),
        );
        if (state.next_stage_on)
            this.body.append(
                element('p', `Próximo cambio de etapa: ${calendarDate(String(state.next_stage_on))}`, 'muted'),
            );
        const participants = (state.participants || []) as Data[];
        const codes = new Map<number, string>();
        await Promise.all(
            participants.map(async (participant) => {
                const lot = await this.client!.get(`/workspace/lots/${participant.lot_id}`);
                codes.set(Number(participant.lot_id), String(((lot.data as Data).data as Data).code));
            }),
        );
        this.body.append(element('h3', `Lotes presentes · ${participants.length}`));
        const list = element('ul');
        if (!participants.length) this.body.append(element('p', 'No hay lotes en esta cámara.', 'muted'));
        for (const participant of participants) {
            const item = element('li');
            const reference = participant.lot_id === state.reference_lot_id ? ' · Referencia' : '';
            item.append(
                button(
                    `${codes.get(Number(participant.lot_id)) || 'Lote sin código disponible'} · ${decimal(participant.quantity)} piezas${reference}`,
                    () => this.task(() => this.navigate(`/workspace/lots/${participant.lot_id}`)),
                    'link',
                ),
            );
            list.append(item);
        }
        this.body.append(list);
        const actions = element('div', undefined, 'actions');
        const targets = [
            ['Ver cámara', `/workspace/chambers/${id}`],
            ['Plan', `/workspace/chambers/${id}/plan`],
            ['Historial de consignas', `/workspace/chambers/${id}/setpoint-history`],
            ['Consigna manual', `/workspace/chambers/${id}/manual-setpoints/new`],
            ...(state.active_manual_id
                ? [['Volver a automático', `/workspace/chambers/${id}/manual-setpoint-withdrawals/new`]]
                : []),
        ];
        for (const [label, path] of targets) {
            try {
                matchOperation(this.operations, path);
                actions.append(button(label, () => this.task(() => this.navigate(path))));
            } catch {
                /* The operator's permissions determine available actions. */
            }
        }
        this.body.append(
            actions,
            element(
                'small',
                `Consignas consultadas: ${new Date().toLocaleTimeString()}. Las lecturas físicas proceden de Home Assistant.`,
            ),
        );
        this.toolbar.append(button('Actualizar', () => this.home()));
    }
    private updateLive() {
        if (!this.live || !this.state) return;
        this.live.replaceChildren();
        for (const [name, entity, unit] of [
            ['Temperatura real', this.config?.temperature_entity, '°C'],
            ['Humedad real', this.config?.humidity_entity, '%'],
        ]) {
            const state = entity ? this.state.states[entity] : undefined;
            const metric = element('div', undefined, 'metric');
            const available =
                state &&
                state.state !== '' &&
                !['unavailable', 'unknown'].includes(state.state) &&
                Number.isFinite(Number(state.state));
            metric.append(
                element('small', name),
                element(
                    'strong',
                    available
                        ? `${readingFormat.format(Number(state.state))} ${state.attributes.unit_of_measurement || unit}`
                        : 'Sin lectura',
                ),
            );
            this.live.append(metric);
        }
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
        if (name === 'chamber_code') delete this.config.chamber_id;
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
        select.append(new Option('Seleccionar…', ''));
        this.entries.forEach((entry) => select.append(new Option(entry.title, entry.entry_id)));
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
            const choices = element('datalist');
            choices.id = 'chambers';
            chamber.setAttribute('list', choices.id);
            root.append(choices);
            if (this.state && this.config.entry_id)
                void new Client(this.state, this.config.entry_id)
                    .get('/workspace/chambers', { per_page: 100 })
                    .then((result) => {
                        for (const row of (result.data as Data).data as Data[])
                            choices.append(new Option(String(row.name), String(row.code)));
                    })
                    .catch(() => {
                        chamber.placeholder = 'Configura primero la clave de operador';
                    });
            for (const [key, label] of [
                ['temperature_entity', 'Sensor físico de temperatura'],
                ['humidity_entity', 'Sensor físico de humedad'],
            ] as const) {
                const input = text(key, label);
                const choices = element('datalist');
                choices.id = key;
                input.setAttribute('list', choices.id);
                Object.keys(this.state?.states || {})
                    .filter((id) => id.startsWith('sensor.'))
                    .forEach((id) =>
                        choices.append(
                            new Option(sensorName(String(this.state!.states[id]!.attributes.friendly_name || id)), id),
                        ),
                    );
                root.append(choices);
            }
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
for (const [type] of definitions) {
    class Card extends ConsignasCard {
        static override cardType = type;
    }
    customElements.define(type, Card);
}
const registry = window as unknown as {
    customCards: { type: string; name: string; description: string; preview: boolean }[];
};
registry.customCards ||= [];
definitions.forEach(([type, name, description]) =>
    registry.customCards.push({ type, name, description, preview: true }),
);
