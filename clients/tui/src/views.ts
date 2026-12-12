import type { Api, Limits, Lot, Portion, State } from './api';

export const madrid = 'Europe/Madrid';
const clock = new Intl.DateTimeFormat('es-ES', { timeZone: madrid, hour: '2-digit', minute: '2-digit' });
const calendar = new Intl.DateTimeFormat('sv-SE', {
    timeZone: madrid,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
});
export const today = () => calendar.format(new Date());
export const time = (v: string | number) => clock.format(new Date(v));
export const day = (v: string) => v.split('-').reverse().join('/');
export const stamp = (v: string | number) => `${day(calendar.format(new Date(v)))} ${time(v)}`;
export const val = (s: string) => Number(s).toLocaleString('es-ES', { maximumFractionDigits: 2 });
export const limits = (l?: Limits | null) =>
    l ? `${l.temperature_min}–${l.temperature_max} °C  ${l.humidity_min}–${l.humidity_max} %` : 'Sin consigna';
export const metric = (s: string) => (s === 'temperature' ? 'Temperatura' : 'Humedad');
export const modes = { automatic: 'Automática', manual: 'Manual', empty: 'Vacía', unassigned: 'Sin plan' };
const interval = 300000;
type Reading = {
    starts_at: string;
    ends_at: string;
    mean: string | null;
    unit: string;
    numeric_count: number;
    sample_count: number;
};
type Sensor = { id: number; name: string; metric: string };
type Occupant = {
    id: number;
    code: string;
    quantity: string;
    age_days: number;
    intake: { due_on: string; destination_id: number } | null;
};
type Room = {
    id: number;
    name: string;
    code: string;
    kind: string;
    quantity: string;
    lots: Occupant[];
    state: State | null;
    sensors: (Sensor & { reading: Reading | null })[];
};
type Occupancy = { as_of: string; quantity: string; lot_count: number; chambers: Room[] };
type Incident = {
    id: number;
    category_name: string;
    title: string;
    description: string;
    revision: number;
    chamber_id: number | null;
    status: 'open' | 'following' | 'closed';
    fact_status: 'active' | 'ended' | 'recorded' | 'unknown' | 'superseded';
    new_evidence_since_closure: boolean;
    lots: { id: number; code: string }[];
    occurred_on: string;
};
type Episode = {
    run_id: number;
    scope_key: string;
    starts_at: string;
    ends_at: string;
    threshold_at: string;
    details: {
        metric: string;
        measured_microseconds: number;
        assumed_microseconds: number;
        first_interval: number;
        last_interval: number;
    };
};
type Filter = 'Activos' | 'Abiertas' | 'Seguimiento' | 'Evidencia nueva' | 'Cerradas' | 'Todas';
const filters: Record<Filter, Record<string, string | boolean>> = {
    Activos: { fact_status: 'active' },
    Abiertas: { status: 'open' },
    Seguimiento: { status: 'following' },
    'Evidencia nueva': { new_evidence_since_closure: true },
    Cerradas: { status: 'closed' },
    Todas: {},
};
const facts = {
    active: 'Activo',
    ended: 'Terminado',
    recorded: 'Registrado',
    unknown: 'Desconocido',
    superseded: 'Sustituido',
};
const management = { open: 'Abierta', following: 'Seguimiento', closed: 'Cerrada' };
type Scope = { lot?: number; chamber?: number; label?: string };
export type Page =
    | { kind: 'home' | 'rooms' | 'active' | 'sensors' }
    | { kind: 'lots'; page: number }
    | { kind: 'lot' | 'route' | 'room' | 'plan' | 'incident'; id: number }
    | { kind: 'setpoints'; id: number; before?: number }
    | { kind: 'windows'; sensor: Sensor; until?: number }
    | { kind: 'incidents'; filter: Filter; before?: number; scope?: Scope }
    | { kind: 'evidence'; episode: Episode }
    | { kind: 'text'; title: string; lines: string[] };
export type Operation =
    | { kind: 'receive' }
    | { kind: 'move'; lot: Lot; portion: Portion }
    | { kind: 'note'; lot: Lot }
    | { kind: 'action'; id: number };
export type Target = Page | Operation;
export type Shortcut = { key: string; label: string; target: Target };
export type Row = { id: string; text: string; detail?: string[]; target?: Target; keys?: Shortcut[]; warn?: boolean };
export type Sheet = {
    title: string;
    rows: Row[];
    keys?: Shortcut[];
    empty?: string;
    search?: 'code' | 'incident';
    header?: string;
    document?: boolean;
};
export const roots: Page[] = [
    { kind: 'home' },
    { kind: 'rooms' },
    { kind: 'active' },
    { kind: 'incidents', filter: 'Activos' },
];
export const tabs = ['Inicio', 'Cámaras', 'Lotes', 'Incidencias'];
export const key = (key: string, label: string, target: Target): Shortcut => ({ key, label, target });
const line = (id: string, text: string, target?: Target, detail?: string[]): Row => ({ id, text, target, detail });
const lotPage = (id: number): Page => ({ kind: 'lot', id });
const roomPage = (id: number): Page => ({ kind: 'room', id });
const cases = (scope: Scope): Page => ({ kind: 'incidents', filter: 'Todas', scope });
const lotKeys = (id: number, code: string) => [
    key('h', 'Recorrido', { kind: 'route', id }),
    key('i', 'Incidencias', cases({ lot: id, label: code })),
];
const roomKeys = (id: number, name: string) => [
    key('p', 'Plan', { kind: 'plan', id }),
    key('s', 'Consignas', { kind: 'setpoints', id }),
    key('i', 'Incidencias', cases({ chamber: id, label: name })),
];
const issue = (i: Incident) =>
    `${facts[i.fact_status]} · ${management[i.status]}${i.new_evidence_since_closure ? ' · Evidencia nueva' : ''}`;
const lotCodes = (i: Incident) => i.lots.map((l) => l.code).join(', ');
const lotLink = (l: Occupant, state: State | null) =>
    line(
        `lot${l.id}`,
        `${l.code}   ${l.quantity} ud   Día ${l.age_days}${state?.reference_lot_id === l.id ? '   Referencia' : ''}`,
        lotPage(l.id),
    );
const occupancy = (api: Api) => api.get<Occupancy>('/occupancy');

function reading(sensor: Room['sensors'][number], asOf: string) {
    const r = sensor.reading;
    if (!r) return 'Sin ventanas';
    const stale = Date.parse(r.ends_at) < Math.floor(Date.parse(asOf) / interval) * interval;
    const value = r.mean == null ? 'Sin valor' : `${val(r.mean)} ${r.unit}`;
    return `${value} · ${stale ? 'Antigua ' + stamp(r.ends_at) : time(r.ends_at)}${r.numeric_count < r.sample_count ? ' · Parcial' : ''}`;
}

function roomRow(room: Room, asOf: string): Row {
    const { id, name, state, lots, sensors } = room;
    const measurements = sensors.map((s) => `${s.name}  ${reading(s, asOf)}`);
    const detail = [name, `${room.quantity} piezas · ${lots.length} lotes`, `Registrada  ${limits(state?.applied)}`];
    if (state?.next_stage_on) detail.push(`Próxima etapa  ${day(state.next_stage_on)}`);
    detail.push('', ...measurements, '', ...lots.map((l) => lotLink(l, state).text));
    const values = sensors.map((s) => {
        const r = s.reading;
        if (!r || r.mean == null || Date.parse(r.ends_at) < Math.floor(Date.parse(asOf) / interval) * interval)
            return '—';
        return val(r.mean) + r.unit;
    });
    const label = name.split(' ')[0] || name;
    return {
        ...line(
            `room${id}`,
            `${label.padEnd(9)} ${room.quantity.padStart(6)} ud   ${limits(state?.applied).padEnd(23)}  ${values.join(' ')}`,
            roomPage(id),
            detail,
        ),
        keys: roomKeys(id, name),
    };
}

async function home(api: Api): Promise<Sheet> {
    const groups: Filter[] = ['Activos', 'Abiertas', 'Seguimiento', 'Evidencia nueva'];
    const [snapshot, summaries] = await Promise.all([
        occupancy(api),
        Promise.all(
            groups.map(async (filter) => {
                const { data, next_before } = await api.get<{ data: Incident[]; next_before: number | null }>(
                    '/incidents',
                    { ...filters[filter], limit: 10 },
                );
                const label =
                    filter === 'Activos' ? 'Hechos activos' : filter === 'Abiertas' ? 'Incidencias abiertas' : filter;
                return line(
                    filter,
                    `${label}  ${data.length}${next_before ? '+' : ''}`,
                    { kind: 'incidents', filter },
                    data.map((i) => `${issue(i)} · ${i.title} · ${lotCodes(i)}`),
                );
            }),
        ),
    ]);
    const changes: { date: string; row: Row }[] = [];
    for (const room of snapshot.chambers) {
        const date = room.state?.next_stage_on;
        if (date)
            changes.push({
                date,
                row: line(`next${room.id}`, `${day(date)}   Etapa · ${room.name}`, roomPage(room.id)),
            });
        for (const lot of room.lots)
            if (lot.intake) {
                const { due_on, destination_id } = lot.intake;
                changes.push({
                    date: due_on,
                    row: line(
                        `due${lot.id}`,
                        `${day(due_on)}   ${lot.code} · ${room.name} → ${api.chamber(destination_id)}`,
                        lotPage(lot.id),
                    ),
                });
            }
    }
    const rooms = snapshot.chambers.map((c) => roomRow(c, snapshot.as_of));
    return {
        title: `Producción · ${stamp(snapshot.as_of).split(' ')[0]}`,
        search: 'code',
        rows: [
            line(
                'lots',
                `${snapshot.quantity} piezas en curso   ·   ${snapshot.lot_count} lotes`,
                { kind: 'active' },
                rooms.map((r) => r.text),
            ),
            ...summaries,
            ...changes.sort((a, b) => a.date.localeCompare(b.date)).map((c) => c.row),
            line('rooms', 'Cámaras     Piezas      Consigna registrada       Últimos 5 min', { kind: 'rooms' }),
            ...rooms,
        ],
    };
}

async function lots(api: Api, page?: number): Promise<Sheet> {
    const rows: Row[] = [];
    if (page) {
        const result = await api.get<{ data: Lot[]; next_page_url: string | null }>('/lots', { page, per_page: 50 });
        for (const l of result.data)
            rows.push({
                ...line(
                    `lot${l.id}`,
                    `${l.code}   ${day(l.created_on)}   ${l.initial_quantity} ud iniciales`,
                    lotPage(l.id),
                ),
                keys: lotKeys(l.id, l.code),
            });
        if (result.next_page_url) rows.push(line('more', 'Más lotes →', { kind: 'lots', page: page + 1 }));
        return {
            title: `Todos los lotes · Página ${page}`,
            rows,
            search: 'code',
            keys: [key('f', 'En curso', { kind: 'active' })],
        };
    }
    const snapshot = await occupancy(api);
    const byLot = new Map<number, { lot: Occupant; rooms: string[]; total: bigint }>();
    for (const c of snapshot.chambers)
        for (const lot of c.lots) {
            const entry = byLot.get(lot.id) ?? { lot, rooms: [] as string[], total: 0n };
            entry.total += BigInt(lot.quantity.replace(/\.0+$/, ''));
            entry.rooms.push(`${c.name} · ${lot.quantity} ud`);
            byLot.set(lot.id, entry);
        }
    for (const { lot, rooms, total } of byLot.values())
        rows.push({
            ...line(
                `lot${lot.id}`,
                `${lot.code}   Día ${lot.age_days}   ${total} ud   ${rooms.join(' / ')}`,
                lotPage(lot.id),
                rooms,
            ),
            keys: lotKeys(lot.id, lot.code),
        });
    return {
        title: `En curso · ${snapshot.quantity} piezas`,
        rows,
        search: 'code',
        keys: [key('f', 'Todos los lotes', { kind: 'lots', page: 1 })],
    };
}

async function lot(api: Api, id: number): Promise<Sheet> {
    type Intake = { status: string; due_on: string; destination_id: number; chamber_id: number };
    const [{ data, intake, unfinished_quantity, history_knowledge }, portions] = await Promise.all([
        api.get<{
            data: Lot;
            intake: Intake | null;
            unfinished_quantity: string;
            history_knowledge: { gaps: unknown[] };
        }>(`/lots/${id}`),
        api.portions(id),
    ]);
    const rows: Row[] = portions.map((p) => {
        const origin = p.parent_id ? `de #${p.parent_id}` : 'Recepción';
        const detail = [
            `Porción #${p.id} · ${origin}`,
            `${api.chamber(p.chamber_id)} · ${p.quantity} piezas`,
            day(p.occurred_on),
            p.fact_basis === 'position_confirmation' ? 'Posición confirmada' : 'Movimiento declarado',
        ];
        const target: Operation | undefined =
            !p.finished && intake?.status !== 'pending' ? { kind: 'move', lot: data, portion: p } : undefined;
        return {
            ...line(
                `portion${p.id}`,
                `#${p.id}   ${p.quantity} ud   ${api.chamber(p.chamber_id)}   ${day(p.occurred_on)}   ${origin}`,
                { kind: 'text', title: data.code, lines: detail },
                detail,
            ),
            keys: target ? [key('m', 'Mover o finalizar', target)] : [],
        };
    });
    if (intake?.status === 'pending')
        rows.push(
            line(
                'intake',
                `${day(intake.due_on)}   Salida automática → ${api.chamber(intake.destination_id)}`,
                roomPage(intake.destination_id),
            ),
        );
    rows.push(
        line('route', `Recorrido${history_knowledge.gaps.length ? ' · Historia incompleta' : ''}`, {
            kind: 'route',
            id,
        }),
        line('cases', 'Incidencias', cases({ lot: id, label: data.code })),
    );
    return {
        title: `${data.code}   ${day(data.created_on)}   ${unfinished_quantity} de ${data.initial_quantity} en curso`,
        rows,
        keys: [...lotKeys(id, data.code), key('a', 'Anotar incidencia', { kind: 'note', lot: data })],
    };
}

async function route(api: Api, id: number): Promise<Sheet> {
    type Movement = {
        movement_id: number;
        occurred_on: string;
        input_portion_id: number;
        status: string;
        fact_basis: string;
        revision: number;
        outputs: { id: number; chamber_id: number; quantity: string; branch: string }[];
    };
    const [history, lot] = await Promise.all([
        api.get<{ movements: Movement[]; history_knowledge: { gaps: { from: string; to: string }[] } }>(
            `/lots/${id}/route`,
        ),
        api.get<{ data: Lot; intake: { chamber_id: number; received_on: string } | null }>(`/lots/${id}`),
    ]);
    const rows: Row[] = [];
    if (lot.intake)
        rows.push(
            line(
                'receive',
                `${day(lot.intake.received_on)}  Recepción · ${api.chamber(lot.intake.chamber_id)} · ${lot.data.initial_quantity} ud`,
            ),
        );
    for (const gap of history.history_knowledge.gaps)
        rows.push({ ...line(gap.from, `${day(gap.from)} – ${day(gap.to)}  Sin historial confirmado`), warn: true });
    for (const m of history.movements) {
        const what =
            m.status === 'cancelled'
                ? 'Anulado'
                : m.fact_basis === 'position_confirmation'
                  ? 'Posición confirmada'
                  : 'Traslado';
        const outputs = m.outputs.map(
            (o) =>
                `#${o.id} ${api.chamber(o.chamber_id)} · ${o.quantity} ud${o.branch === 'remainder' ? ' restantes' : ''}`,
        );
        const title = `${day(m.occurred_on)}  ${what} #${m.movement_id} · r${m.revision} · origen #${m.input_portion_id}`;
        rows.push(line(String(m.movement_id), title, { kind: 'text', title, lines: outputs }, outputs));
        for (const o of m.outputs)
            rows.push(
                line(
                    `out${o.id}`,
                    `   ↳ #${o.id}  ${o.quantity} ud  ${api.chamber(o.chamber_id)}${o.branch === 'remainder' ? ' · Resto' : ''}`,
                ),
            );
    }
    return { title: `${lot.data.code} · Recorrido`, rows };
}

async function processing(api: Api, id: number) {
    const { processing: p } = await api.get<{
        processing: {
            last_error: string | null;
            last_evaluated_at: string | null;
            pending_input_changes: boolean;
        } | null;
    }>(`/chambers/${id}/deviation-runs`, { limit: 1 });
    const status = p?.last_error
        ? 'Error de evaluación'
        : !p?.last_evaluated_at || p.pending_input_changes
          ? 'Evaluación pendiente'
          : 'Evaluación';
    return {
        ...line('evaluation', `${status} · ${p?.last_evaluated_at ? stamp(p.last_evaluated_at) : 'Sin fecha'}`),
        warn: status !== 'Evaluación',
    };
}

async function room(api: Api, id: number): Promise<Sheet> {
    const [snapshot, evaluation] = await Promise.all([occupancy(api), processing(api, id)]);
    const c = snapshot.chambers.find((c) => c.id === id);
    if (!c) throw Error('Cámara fuera de la ocupación actual.');
    const s = c.state;
    const rows = [
        line('state', `Registrada · ${s ? modes[s.mode] : 'Sin registro'}   ${limits(s?.applied)}`, {
            kind: 'setpoints',
            id,
        }),
        line(
            'plan',
            `Plan   ${limits(s?.nominal)}${s?.next_stage_on ? '   Próxima etapa ' + day(s.next_stage_on) : ''}`,
            { kind: 'plan', id },
        ),
        evaluation,
        line('cases', 'Incidencias', cases({ chamber: id, label: c.name })),
        ...c.lots.map((l) => lotLink(l, s)),
    ];
    for (const sensor of c.sensors) {
        const r = sensor.reading;
        const detail = [sensor.name, metric(sensor.metric), reading(sensor, snapshot.as_of)];
        if (r)
            detail.push(
                `${stamp(r.starts_at)} – ${time(r.ends_at)}`,
                `${r.numeric_count}/${r.sample_count} muestras numéricas`,
            );
        rows.push({
            ...line(
                `sensor${sensor.id}`,
                `${sensor.name}   ${reading(sensor, snapshot.as_of)}`,
                { kind: 'windows', sensor },
                detail,
            ),
            keys: [key('h', 'Histórico', { kind: 'windows', sensor })],
        });
    }
    if (!c.sensors.length) rows.push(line('empty', 'Sin sensores vinculados'));
    return { title: `${c.name} · ${c.quantity} piezas`, rows, keys: roomKeys(id, c.name) };
}

async function plan(api: Api, id: number): Promise<Sheet> {
    type Rule = {
        metric: string;
        mode: string;
        duration_hours: string;
        window_hours: string | null;
        permitted_below: string;
        permitted_above: string;
    };
    type Step = Limits & { id: number; name: string; duration_days: number | null; rules: Rule[] | null };
    const [{ current_version: v }, { state }] = await Promise.all([
        api.get<{ current_version: { title: string; revision: number; steps: Step[] } | null }>(`/chambers/${id}/plan`),
        api.get<{ state: State }>(`/chambers/${id}/setpoint`),
    ]);
    if (!v) return { title: api.chamber(id), rows: [], empty: 'Sin plan asignado' };
    const rows = v.steps.map((step) => {
        const duration = step.duration_days ? `${step.duration_days} días` : 'Hasta finalizar';
        const title = `${step.id === state.step_id ? 'Actual · ' : ''}${step.name} · ${duration}`;
        const lines = [
            limits(step),
            ...(step.rules ?? []).map(
                (r) =>
                    `${metric(r.metric)} · −${r.permitted_below} / +${r.permitted_above} · ${r.duration_hours} h${r.window_hours ? ' en ' + r.window_hours + ' h' : ' continuas'}`,
            ),
        ];
        return line(String(step.id), `${title}   ${limits(step)}`, { kind: 'text', title, lines }, lines);
    });
    return { title: `${v.title} · v${v.revision} · ${api.chamber(id)}`, rows };
}

async function setpoints(api: Api, id: number, before?: number): Promise<Sheet> {
    type Entry = { revision: number; effective_on: string; recorded_at: string; snapshot: State };
    const { data, next_before } = await api.get<{ data: Entry[]; next_before: number | null }>(
        `/chambers/${id}/setpoint-history`,
        { before },
    );
    const rows = data.map(({ revision, effective_on, recorded_at, snapshot: s }) => {
        const title = `${day(effective_on)} · r${revision} · ${modes[s.mode]}`;
        const lines = [
            `Registrada  ${limits(s.applied)}`,
            `Nominal  ${limits(s.nominal)}`,
            `Registro  ${stamp(recorded_at)}`,
            `Referencia  ${s.reference_lot_id ? '#' + s.reference_lot_id : '—'}`,
        ];
        return line(String(revision), `${title}   ${limits(s.applied)}`, { kind: 'text', title, lines }, lines);
    });
    if (next_before) rows.push(line('more', 'Anteriores →', { kind: 'setpoints', id, before: next_before }));
    return { title: `${api.chamber(id)} · Consignas registradas`, rows };
}

async function windows(api: Api, sensor: Sensor, until?: number): Promise<Sheet> {
    type Window = Reading & { minimum: string | null; maximum: string | null };
    const to = until ?? Math.floor(Date.now() / interval) * interval;
    const from = to - 24 * 3600000;
    const { data } = await api.get<{ data: Window[] }>(`/sensors/${sensor.id}/reading-windows`, {
        from: new Date(from).toISOString(),
        to: new Date(to).toISOString(),
    });
    const map = new Map(data.map((r) => [Date.parse(r.starts_at), r]));
    const values = data.flatMap((r) => (r.mean == null ? [] : [Number(r.mean)]));
    const min = Math.min(...values),
        max = Math.max(...values);
    const rows: Row[] = [];
    let graph = '';
    for (let start = to - interval; start >= from; start -= interval) {
        const r = map.get(start);
        const label = `${stamp(start)}–${time(start + interval)}`;
        let value = 'Sin ventana';
        let mark = '·';
        if (r) {
            value = `Sin valor · ${r.sample_count} muestras`;
            if (r.mean != null && r.minimum != null && r.maximum != null) {
                value = `${val(r.mean)} ${r.unit}   ${val(r.minimum)}–${val(r.maximum)}   ${r.numeric_count}/${r.sample_count}`;
                mark = '▁▂▃▄▅▆▇█'[max === min ? 3 : Math.round(((Number(r.mean) - min) * 7) / (max - min))]!;
            }
        }
        if (rows.length < 48) graph = mark + graph;
        rows.push({
            ...line(String(start), `${label}   ${mark}  ${value}`),
            warn: r?.mean == null || r.numeric_count < r.sample_count,
        });
    }
    return {
        title: `${sensor.name} · 5 min · Media  Mín–Máx  Válidas/Total`,
        header: `4 h ${graph}  · hueco  b −24 h  v Hoy`,
        rows,
        keys: [
            key('b', '24 h antes', { kind: 'windows', sensor, until: from }),
            key('v', 'Últimas 24 h', { kind: 'windows', sensor }),
        ],
    };
}

async function incidents(api: Api, page: Extract<Page, { kind: 'incidents' }>): Promise<Sheet> {
    const { filter, scope, before } = page;
    const { data, next_before } = await api.get<{ data: Incident[]; next_before: number | null }>('/incidents', {
        ...filters[filter],
        before,
        lot_id: scope?.lot,
        chamber_id: scope?.chamber,
    });
    const rows = data.map((i) => {
        const chamber = i.chamber_id ? api.chamber(i.chamber_id).split(' ')[0] + '   ' : '';
        const title = `${chamber}${issue(i)}   ${lotCodes(i)}   ${i.title}`;
        const detail = [
            `#${i.id} · ${day(i.occurred_on)} · r${i.revision}`,
            i.title,
            issue(i),
            lotCodes(i),
            i.chamber_id ? api.chamber(i.chamber_id) : '',
            i.description,
        ];
        return line(String(i.id), title, { kind: 'incident', id: i.id }, detail);
    });
    if (next_before) rows.push(line('more', 'Más incidencias →', { ...page, before: next_before }));
    const names = Object.keys(filters) as Filter[];
    const next = names[(names.indexOf(filter) + 1) % names.length]!;
    return {
        title: `${filter} · ${scope?.label ?? 'Todos los lotes'}`,
        rows,
        search: 'incident',
        empty: 'Sin incidencias en este filtro',
        keys: [
            key('f', `Filtro: ${next}`, { kind: 'incidents', scope, filter: next }),
            ...names.map((name, n) =>
                key(String.fromCharCode(65 + n), name, { kind: 'incidents', scope, filter: name }),
            ),
        ],
    };
}

async function incident(api: Api, id: number): Promise<Sheet> {
    type Finding = { portion_id: number; quantity: string; expected_limits: Limits; applied_limits: Limits };
    type Case = Incident & {
        deviation: Episode | null;
        findings: Finding[];
        ended_on: string | null;
        responsible_actor_id: number | null;
    };
    type Action = { id: number; recorded_at: string; actor_name: string; description: string };
    const [{ data: i }, actions] = await Promise.all([
        api.get<{ data: Case }>(`/incidents/${id}`),
        api.cursor<Action>(`/incidents/${id}/actions`, { view: 'current' }, 'before'),
    ]);
    const rows = [
        line('status', `${issue(i)}   ${day(i.occurred_on)}${i.ended_on ? ' – ' + day(i.ended_on) : ''}`),
        line('category', i.category_name),
        line('description', i.description),
    ];
    if (i.responsible_actor_id) rows.push(line('actor', `Responsable #${i.responsible_actor_id}`));
    for (const l of i.lots) rows.push(line(`lot${l.id}`, `Lote ${l.code}`, lotPage(l.id)));
    if (i.chamber_id)
        rows.push(
            line('room', `Cámara ahora · ${api.chamber(i.chamber_id)}`, roomPage(i.chamber_id)),
            await processing(api, i.chamber_id),
        );
    for (const f of i.findings) {
        const title = `#${f.portion_id} · ${f.quantity} piezas · Consigna histórica`;
        const lines = [`Esperada  ${limits(f.expected_limits)}`, `Registrada  ${limits(f.applied_limits)}`];
        rows.push(line(`finding${f.portion_id}`, title, { kind: 'text', title, lines }, lines));
    }
    if (i.deviation) {
        const d = i.deviation;
        const mins = (n: number) => `${(n / 60000000).toLocaleString('es-ES', { maximumFractionDigits: 2 })} min`;
        rows.push(
            line('evidence', `Evidencia histórica #${d.run_id} · ${metric(d.details.metric)}`, {
                kind: 'evidence',
                episode: d,
            }),
            line('span', `${stamp(d.starts_at)} – ${stamp(d.ends_at)} · Umbral ${stamp(d.threshold_at)}`),
            line(
                'duration',
                `Fuera de rango medido ${mins(d.details.measured_microseconds)} · Supuesto sin datos ${mins(d.details.assumed_microseconds)}`,
            ),
        );
    }
    rows.push(
        line(
            'actions',
            `Actuaciones · ${actions.length}`,
            api.operator?.can_write_production ? { kind: 'action', id } : undefined,
        ),
    );
    for (const a of actions)
        rows.push(line(`a${a.id}`, `${stamp(a.recorded_at)} · ${a.actor_name} · ${a.description}`));
    return {
        title: `#${id} · r${i.revision} · ${i.title}`,
        rows,
        keys: [key('a', 'Nueva actuación', { kind: 'action', id })],
    };
}

async function evidence(api: Api, d: Episode): Promise<Sheet> {
    type Interval = {
        from: string;
        to: string;
        state: string;
        samples: {
            sensor_id: number;
            numeric_value: string | null;
            missing_reason: string | null;
            observation: { unit: string | null };
        }[];
    };
    type Stream = { rule: { minimum: string; maximum: string }; intervals: Interval[] };
    const run = await api.get<{ content: { context: { streams: Record<string, Stream> } } }>(
        `/deviation-runs/${d.run_id}`,
    );
    const stream = run.content.context.streams[d.scope_key];
    if (!stream) throw Error('El cálculo no contiene el intervalo solicitado.');
    const rows = stream.intervals.slice(d.details.first_interval, d.details.last_interval + 1).map((v) => {
        const label =
            v.state === 'measured_outside'
                ? 'Fuera de rango'
                : v.state === 'within_range'
                  ? 'En rango'
                  : 'Sin cobertura';
        const samples = v.samples.map(
            (s) =>
                `#${s.sensor_id}  ${s.numeric_value == null ? 'Sin medición' : val(s.numeric_value) + ' ' + s.observation.unit}`,
        );
        const title = `${stamp(v.from)}–${time(v.to)} · ${label}`;
        return line(v.from, `${title}   ${samples.join('  ')}`, { kind: 'text', title, lines: samples }, samples);
    });
    return {
        title: `Evidencia histórica #${d.run_id} · ${metric(d.details.metric)} ${stream.rule.minimum}–${stream.rule.maximum}`,
        rows,
    };
}

export async function load(api: Api, page: Page): Promise<Sheet> {
    switch (page.kind) {
        case 'home':
            return home(api);
        case 'active':
            return lots(api);
        case 'lots':
            return lots(api, page.page);
        case 'lot':
            return lot(api, page.id);
        case 'route':
            return route(api, page.id);
        case 'rooms': {
            const snap = await occupancy(api);
            return {
                title: 'Cámara     Piezas     Consigna registrada       Últimos 5 min',
                rows: snap.chambers.map((c) => roomRow(c, snap.as_of)),
                keys: [key('g', 'Sensores', { kind: 'sensors' })],
            };
        }
        case 'sensors': {
            const [snap, sensors] = await Promise.all([occupancy(api), api.pages<Sensor>('/sensors')]);
            return {
                title: 'Sensores',
                rows: sensors.map((sensor) => {
                    const room = snap.chambers.find((r) => r.sensors.some((s) => s.id === sensor.id));
                    return line(String(sensor.id), `${sensor.name} · ${room?.name ?? 'Sin vincular'}`, {
                        kind: 'windows',
                        sensor,
                    });
                }),
            };
        }
        case 'room':
            return room(api, page.id);
        case 'plan':
            return plan(api, page.id);
        case 'setpoints':
            return setpoints(api, page.id, page.before);
        case 'windows':
            return windows(api, page.sensor, page.until);
        case 'incidents':
            return incidents(api, page);
        case 'incident':
            return incident(api, page.id);
        case 'evidence':
            return evidence(api, page.episode);
        case 'text':
            return { title: page.title, rows: page.lines.map((s, n) => line(String(n), s)), document: true };
    }
}
