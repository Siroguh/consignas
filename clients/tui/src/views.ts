import type { Api, Limits, Lot, Portion, State } from './api';
import { choice, query, select, text, type Edit, type Search } from './operations';
import { assign, catalogue, createResource, mapping, rename, type MappingPage } from './catalogue';
import { chamberRules, editor, plans, planKeys, versions, type Draft, type PlanPage, type Version } from './plans';
import { editAction, editGaps, editLot, editMovement, incidentKeys, manualKeys } from './production';
import type { Gap } from './commands';
import type { Movement } from './corrections';
import { registration, registrations, type BatchPage } from './registrations';
import { chamberHistory, details, documentPage, explore, history, inspect, lotHistory, runPage, runs } from './history';
import { analysisKeys, sources, sensorHistory } from './diagnostics';

export const madrid = 'Europe/Madrid';
const clock = new Intl.DateTimeFormat('es-ES', { timeZone: madrid, hour: '2-digit', minute: '2-digit' });
export const calendar = new Intl.DateTimeFormat('sv-SE', {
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
export const interval = 300000;
type Reading = {
    starts_at: string;
    ends_at: string;
    mean: string | null;
    unit: string;
    numeric_count: number;
    sample_count: number;
};
export type Sensor = { id: number; name: string; metric: string };
type Window = { minimum: string | null; maximum: string | null } & (
    | (Reading & { lane: 'live' | 'history' })
    | (Omit<Reading, 'sample_count' | 'numeric_count'> & {
          lane: 'ha_statistics';
          sample_count: null;
          numeric_count: null;
      })
);
export type Series = { sensor: Sensor; from: number; to: number; points: (Window | null)[] };
export type Stat = {
    label: string;
    short?: string;
    value: string;
    delta?: bigint;
    tone?: Tone;
    target?: Page;
    jump?: string;
    tab?: number;
};
type Tone = 'temperature' | 'humidity' | 'accent' | 'danger' | 'muted' | 'lilac';
export type Column = { title: string; width?: number; optional?: boolean };
export type Cell = { value: string; tone?: Tone; ratio?: number };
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
export type Occupancy = { as_of: string; quantity: string; lot_count: number; chambers: Room[] };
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
    id?: number;
    run_id?: number;
    condition?: string;
    scope_key: string;
    starts_at: string;
    ends_at: string;
    threshold_at: string;
    details: {
        metric: string;
        measured_microseconds: number;
        assumed_microseconds?: number;
        unknown_microseconds?: number;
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
    | { kind: 'explore' | 'snapshot'; load: (api: Api) => Promise<Sheet> | Sheet }
    | PlanPage
    | MappingPage
    | { kind: 'catalogue'; resource: 'chambers' | 'sensors' }
    | { kind: 'registrations' }
    | { kind: 'registration'; id: number }
    | BatchPage
    | { kind: 'home' }
    | { kind: 'rooms' | 'active' }
    | { kind: 'report'; title: string; rows: Row[]; columns?: Column[]; stats?: Stat[] }
    | { kind: 'sensors'; metric?: string }
    | { kind: 'lots'; page: number }
    | { kind: 'lot' | 'route' | 'room' | 'plan' | 'incident'; id: number }
    | { kind: 'setpoints'; id: number; before?: number }
    | { kind: 'windows'; sensor: Sensor; until?: number; hours?: number }
    | {
          kind: 'incidents';
          filter: Filter;
          before?: number;
          scope?: Scope;
          criteria?: { fact_status?: string; status?: string; new_evidence_since_closure?: boolean; label: string };
      }
    | { kind: 'evidence'; episode: Episode }
    | { kind: 'text'; title: string; lines: Detail[] };
export type Operation =
    | Search
    | Edit
    | { kind: 'receive' }
    | { kind: 'move'; lot: Lot; portion: Portion }
    | { kind: 'note'; lot: Lot }
    | { kind: 'action'; id: number };
export type Target = Page | Operation;
export type Shortcut = { key: string; label: string; target: Target };
export type Detail = {
    text: string;
    label?: string;
    tone?: Tone;
    warn?: boolean;
    section?: boolean;
    indicator?: { value: string; ratio?: number };
};
export type Tile = {
    id: string;
    text: string;
    color: 'normal' | 'warning' | 'outside' | 'idle' | 'unknown' | 'scheduled';
    target?: Page;
};
export type Row = Detail & {
    id: string;
    cells?: Cell[];
    tiles?: Tile[];
    spark?: (number | null)[];
    detail?: Detail[];
    codes?: string[];
    target?: Target;
    keys?: Shortcut[];
};
export type Sheet = {
    draft?: Draft;
    title: string;
    rows: Row[];
    detail?: Detail[];
    side?: Row[];
    keys?: Shortcut[];
    empty?: string;
    search?: 'code' | 'incident';
    stats?: Stat[];
    charts?: Series[];
    columns?: Column[];
    detailTitle?: string;
    enrich?: (changed: () => void, signal: AbortSignal) => Promise<void>;
};
export const roots: Page[] = [
    { kind: 'home' },
    { kind: 'rooms' },
    { kind: 'active' },
    { kind: 'incidents', filter: 'Activos' },
];
export const tabs = ['Inicio', 'Cámaras', 'Lotes', 'Incidencias'];
export const key = (key: string, label: string, target: Target): Shortcut => ({ key, label, target });
export const line = (id: string, text: string, target?: Target, detail?: Detail[]): Row => ({
    id,
    text,
    target,
    detail,
});
export const section = (text: string): Row => ({ id: 'group:' + text, text, section: true });
export const stat = (label: string, value: string | number | bigint, options: Partial<Stat> = {}): Stat => ({
    label,
    value: String(value),
    ...options,
});
export const col = (title: string, width?: number, optional = false): Column => ({ title, width, optional });
export const cell = (value: string | number | bigint, tone?: Tone, ratio?: number): Cell => ({
    value: String(value),
    tone,
    ratio,
});
export const table = (row: Row, ...cells: Cell[]): Row => ({
    ...row,
    cells,
    text: cells.map((c) => c.value).join('  '),
});
const measure = (text: string, value: string, ratio: number, tone?: Tone): Detail => ({
    text,
    indicator: { value, ratio },
    tone,
});
const modeTone = (s?: State | null): Tone =>
    s?.mode === 'automatic' ? 'accent' : s?.mode === 'manual' ? 'temperature' : 'muted';
const climateCells = (l?: Limits | null) => [
    cell(l ? `${l.temperature_min}–${l.temperature_max}°` : '—', 'temperature'),
    cell(l ? `${l.humidity_min}–${l.humidity_max}%` : '—', 'humidity'),
];
const climateColumns = [col('Temp. °C', 12, true), col('Humedad', 12, true)];
const field = (label: string, value: string | number | bigint, tone?: Detail['tone']): Detail => ({
    label,
    text: String(value),
    tone,
});
const fields = (details: Detail[]): Row[] => details.map((d, i) => ({ ...d, id: `field:${i}` }));
const record = (id: string, text: string, title: string, detail: Detail[]) =>
    line(id, text, { kind: 'text', title, lines: detail }, detail);
const ranges = (l?: Limits | null) => [
    field('Temperatura', l ? `${l.temperature_min}–${l.temperature_max} °C` : '—', 'temperature'),
    field('Humedad', l ? `${l.humidity_min}–${l.humidity_max} %` : '—', 'humidity'),
];
const lotPage = (id: number): Page => ({ kind: 'lot', id });
const roomPage = (id: number): Page => ({ kind: 'room', id });
const cases = (scope: Scope): Page => ({ kind: 'incidents', filter: 'Todas', scope });
export const lotKeys = (id: number, code: string) => [
    key('h', 'Recorrido', { kind: 'route', id }),
    key('i', 'Incidencias', cases({ lot: id, label: code })),
    key('e', 'Editar lote', editLot(id)),
];
const roomKeys = (id: number, name: string) => [
    key('y', 'Historial y evaluaciones', chamberHistory(id)),
    key('p', 'Plan', { kind: 'plan', id }),
    key('s', 'Consignas', { kind: 'setpoints', id }),
    key('i', 'Incidencias', cases({ chamber: id, label: name })),
    key('e', 'Renombrar cámara', rename('chambers', id)),
];
const lotCodes = (i: Incident) => i.lots.map((l) => l.code).join(', ');
const lotLink = (l: Occupant, room: Room): Row => ({
    ...line(`lot${l.id}`, `${room.state?.reference_lot_id === l.id ? '◆ ' : ''}${l.code}`, lotPage(l.id)),
    indicator: { value: `${l.quantity} ud · Día ${l.age_days}`, ratio: Number(l.quantity) / Number(room.quantity) },
    codes: [l.code],
    keys: [key('h', 'Recorrido', { kind: 'route', id: l.id })],
});
export const occupancy = (api: Api) => api.get<Occupancy>('/occupancy');

function reading(sensor: Room['sensors'][number], asOf: string) {
    const r = sensor.reading;
    if (!r) return 'Sin ventanas';
    const stale = Date.parse(r.ends_at) < Math.floor(Date.parse(asOf) / interval) * interval;
    const value = r.mean == null ? 'Sin valor' : `${val(r.mean)} ${r.unit}`;
    return `${value} · ${stale ? 'Antigua ' + stamp(r.ends_at) : time(r.ends_at)}${r.numeric_count < r.sample_count ? ' · Parcial' : ''}`;
}

function sensorDetail(sensor: Room['sensors'][number], asOf: string, room: string): Detail[] {
    const r = sensor.reading;
    return [
        section('Sensor'),
        field('Nombre', sensor.name),
        field('Cámara', room),
        section('Última ventana'),
        field(
            metric(sensor.metric),
            reading(sensor, asOf),
            sensor.metric === 'temperature' ? 'temperature' : 'humidity',
        ),
        ...(r
            ? [
                  field('Intervalo', `${stamp(r.starts_at)} – ${time(r.ends_at)}`),
                  measure(
                      'Válidas',
                      `${r.numeric_count} / ${r.sample_count}`,
                      r.numeric_count / Math.max(1, r.sample_count),
                  ),
              ]
            : []),
    ];
}

function roomRow(room: Room, asOf: string, max: number): Row {
    const { id, name, state, lots, sensors } = room;
    const detail: Detail[] = [
        section('Ocupación'),
        field('Cámara', name, 'accent'),
        field('Piezas', room.quantity),
        section('Consigna registrada'),
        field('Modo', state ? modes[state.mode] : 'Sin registro', modeTone(state)),
        ...ranges(state?.applied),
        ...(state?.next_stage_on ? [field('Próxima etapa', day(state.next_stage_on))] : []),
        section(`Sensores · ${sensors.length}`),
        ...sensors.map((s) => field(s.name, reading(s, asOf), s.metric === 'temperature' ? 'temperature' : 'humidity')),
        section(`Lotes · ${lots.length}`),
        ...lots.map((l) =>
            measure(
                l.code,
                `${l.quantity} ud · Día ${l.age_days}${state?.reference_lot_id === l.id ? ' · Referencia' : ''}`,
                Number(l.quantity) / Number(room.quantity),
                state?.reference_lot_id === l.id ? 'accent' : undefined,
            ),
        ),
    ];
    const values = (kind: string) =>
        sensors
            .filter((s) => s.metric === kind)
            .map((s) => {
                const r = s.reading;
                if (!r || r.mean == null || Date.parse(r.ends_at) < Math.floor(Date.parse(asOf) / interval) * interval)
                    return '—';
                return val(r.mean) + r.unit;
            })
            .join(' ') || '—';
    return table(
        { ...line(`room${id}`, name, roomPage(id), detail), keys: roomKeys(id, name) },
        cell(name, lots.length ? 'accent' : 'muted'),
        cell(room.quantity, 'accent', Number(room.quantity) / max),
        cell(values('temperature'), 'temperature'),
        cell(values('humidity'), 'humidity'),
        cell(room.kind === 'storage' ? 'Almacén' : state ? modes[state.mode] : '—', modeTone(state)),
        ...climateCells(state?.applied),
    );
}

export function activeLots(snapshot: Occupancy) {
    type Location = { name: string; quantity: string };
    const byLot = new Map<number, { lot: Occupant; rooms: Location[]; total: bigint }>();
    for (const c of snapshot.chambers)
        for (const lot of c.lots) {
            const entry = byLot.get(lot.id) ?? { lot, rooms: [] as Location[], total: 0n };
            entry.total += BigInt(lot.quantity.replace(/\.0+$/, ''));
            entry.rooms.push({ name: c.name, quantity: lot.quantity });
            byLot.set(lot.id, entry);
        }
    return [...byLot.values()];
}

export function distribution(snapshot: Occupancy): Row[] {
    const lots = activeLots(snapshot).sort((a, b) => Number(b.total - a.total));
    const rows = [section('Piezas por lote')];
    if (!lots.length) return [...rows, line('empty-lots', 'Sin piezas en curso')];
    const share = (count: bigint) => {
        const ratio = Number(snapshot.quantity) > 0 ? Number(count) / Number(snapshot.quantity) : 0;
        const percent = ratio > 0 && ratio < 0.01 ? '<1' : Math.round(ratio * 100);
        return { ratio, value: `${count.toLocaleString('es-ES').padStart(6)}  ${String(percent).padStart(3)} %` };
    };
    for (const { lot, total } of lots.slice(0, 5))
        rows.push({
            ...line(`lot${lot.id}`, lot.code, lotPage(lot.id)),
            codes: [lot.code],
            indicator: share(total),
            keys: lotKeys(lot.id, lot.code),
        });
    if (lots.length > 5)
        rows.push({
            ...line('other-lots', `Otros (${lots.length - 5})`, { kind: 'active' }),
            indicator: share(lots.slice(5).reduce((sum, l) => sum + l.total, 0n)),
        });
    return rows;
}

export function agenda(api: Api, snapshot: Occupancy) {
    const today = calendar.format(new Date(snapshot.as_of));
    const when = (date: string) => (date === today ? 'HOY' : day(date));
    const changes: { date: string; row: Row }[] = [];
    for (const room of snapshot.chambers) {
        const date = room.state?.next_stage_on;
        if (date)
            changes.push({
                date,
                row: {
                    ...line(`next${room.id}`, `Etapa · ${room.name}`, roomPage(room.id)),
                    label: when(date),
                    tone: 'humidity',
                    keys: roomKeys(room.id, room.name),
                },
            });
        for (const lot of room.lots)
            if (lot.intake) {
                const { due_on, destination_id } = lot.intake;
                changes.push({
                    date: due_on,
                    row: {
                        ...line(
                            `due${lot.id}:${room.id}`,
                            `${lot.code} → ${api.chamber(destination_id)}`,
                            lotPage(lot.id),
                        ),
                        label: when(due_on),
                        tone: 'accent',
                        codes: [lot.code],
                        keys: lotKeys(lot.id, lot.code),
                    },
                });
            }
    }
    return changes.sort((a, b) => a.date.localeCompare(b.date));
}

async function incidentGroups(api: Api, scope?: Scope) {
    const groups: Filter[] = ['Activos', 'Abiertas', 'Seguimiento', 'Evidencia nueva'];
    return Promise.all(
        groups.map(async (filter) => {
            const { data, next_before } = await api.get<{ data: Incident[]; next_before: number | null }>(
                '/incidents',
                { ...filters[filter], lot_id: scope?.lot, chamber_id: scope?.chamber, limit: 10 },
            );
            const label =
                filter === 'Activos' ? 'Hechos activos' : filter === 'Seguimiento' ? 'En seguimiento' : filter;
            const row: Row = {
                ...line(filter, label, { kind: 'incidents', filter, scope }),
                indicator: { value: `${data.length}${next_before ? '+' : ''}` },
                warn: data.length > 0 && (filter === 'Activos' || filter === 'Evidencia nueva'),
            };
            return { filter, data, row };
        }),
    );
}
export async function dashboardIncidents(api: Api): Promise<Row[]> {
    const summaries = await incidentGroups(api);
    const rows = [section('Incidencias'), line('alerts', 'Avisos y errores', alerts()), ...summaries.map((s) => s.row)];
    const active = summaries.find((s) => s.filter === 'Activos')!.data;
    if (active.length)
        rows.push(
            section('Hechos activos'),
            ...active.slice(0, 3).map((i) => ({
                ...line(
                    `case${i.id}`,
                    `${i.chamber_id ? api.chamber(i.chamber_id).split(' ')[0] : '#' + i.id}  ${i.title}`,
                    { kind: 'incident', id: i.id },
                ),
                indicator: { value: management[i.status] },
            })),
        );
    return rows;
}

export function dashboardSensors(snapshot: Occupancy) {
    const end = Math.floor(Date.parse(snapshot.as_of) / interval) * interval;
    const sensors = snapshot.chambers.flatMap((c) =>
        c.sensors.map((sensor) => {
            const r = sensor.reading;
            const status = !r
                ? 'Sin lectura'
                : Date.parse(r.ends_at) < end
                  ? 'Antigua'
                  : r.mean == null
                    ? 'Sin valor'
                    : r.numeric_count < r.sample_count
                      ? 'Parcial'
                      : '';
            return { sensor, room: c.name.split(' ')[0], status };
        }),
    );
    const coverage = (items: typeof sensors) => {
        const complete = items.filter((s) => !s.status).length;
        return { value: `${complete} / ${items.length}`, ratio: items.length ? complete / items.length : 0 };
    };
    const rows = [section('Sensores · 5 min')];
    for (const kind of ['temperature', 'humidity'] as const) {
        const group = sensors.filter((s) => s.sensor.metric === kind);
        if (!group.length) continue;
        rows.push({
            ...line(kind, metric(kind), { kind: 'sensors', metric: kind }),
            tone: kind,
            indicator: coverage(group),
        });
    }
    if (!sensors.length) rows.push(line('empty-sensors', 'Sin sensores vinculados'));
    for (const { sensor, room, status } of sensors)
        if (status)
            rows.push({
                ...line(`sensor${sensor.id}`, `${room}  ${sensor.name}`, { kind: 'windows', sensor }),
                warn: true,
                indicator: { value: status },
            });
    return { rows, value: coverage(sensors).value };
}

async function lots(api: Api, page?: number): Promise<Sheet> {
    const rows: Row[] = [];
    if (page) {
        const result = await api.get<{ data: Lot[]; next_page_url: string | null }>('/lots', { page, per_page: 50 });
        for (const l of result.data)
            rows.push(
                table(
                    {
                        ...line(`lot${l.id}`, l.code, lotPage(l.id), [
                            section('Lote'),
                            field('Código', l.code, 'accent'),
                            field('Fecha', day(l.created_on)),
                            field('Piezas iniciales', l.initial_quantity),
                        ]),
                        codes: [l.code],
                        keys: lotKeys(l.id, l.code),
                    },
                    cell(l.code, 'accent'),
                    cell(day(l.created_on), 'humidity'),
                    cell(l.initial_quantity, 'lilac'),
                ),
            );
        if (result.next_page_url) rows.push(line('more', 'Más lotes →', { kind: 'lots', page: page + 1 }));
        return {
            title: `◆ Histórico de lotes · Página ${page}`,
            stats: [
                stat('Página', page),
                stat('Lotes en página', result.data.length, { jump: rows[0]?.id }),
                stat(
                    'Piezas iniciales',
                    result.data.reduce((n, l) => n + BigInt(String(l.initial_quantity).replace(/\.0+$/, '')), 0n),
                ),
            ],
            detailTitle: 'Ficha del lote',
            columns: [col('Lote'), col('Recepción', 12), col('Piezas iniciales', 16)],
            rows,
            search: 'code',
            keys: [key('f', 'En curso', { kind: 'active' }), key('b', 'Altas tardías', { kind: 'registrations' })],
        };
    }
    const snapshot = await occupancy(api);
    const active = activeLots(snapshot);
    const largest = Math.max(1, ...active.map((l) => Number(l.total)));
    const oldest = active.reduce<(typeof active)[number] | undefined>(
        (a, b) => (!a || a.lot.age_days < b.lot.age_days ? b : a),
        undefined,
    );
    const split = active.filter((l) => l.rooms.length > 1);
    for (const { lot, rooms, total } of active)
        rows.push(
            table(
                {
                    ...line(`lot${lot.id}`, lot.code, lotPage(lot.id), [
                        section('Lote'),
                        field('Código', lot.code, 'accent'),
                        field('Días', lot.age_days),
                        field('Piezas', total),
                        section('Distribución'),
                        ...rooms.map((r) =>
                            measure(r.name, `${r.quantity} ud`, Number(r.quantity) / Number(total), 'humidity'),
                        ),
                    ]),
                    codes: [lot.code],
                    keys: lotKeys(lot.id, lot.code),
                },
                cell(lot.code, 'accent'),
                cell(`${lot.age_days} d`, 'lilac'),
                cell(total, 'accent', Number(total) / largest),
                cell(rooms.map((r) => r.name.split(' ')[0]).join(' · '), 'humidity'),
            ),
        );
    return {
        title: '◆ Lotes en curso',
        detailTitle: 'Distribución del lote',
        stats: [
            stat('Piezas en curso', snapshot.quantity, { short: 'Piezas', jump: rows[0]?.id }),
            stat('Lotes activos', snapshot.lot_count, { target: { kind: 'lots', page: 1 } }),
            stat('Repartidos', split.length, { jump: split[0] && `lot${split[0].lot.id}` }),
            stat('Mayor antigüedad', oldest ? `${oldest.lot.age_days} días` : '—', {
                short: 'Más antiguo',
                jump: oldest && `lot${oldest.lot.id}`,
            }),
        ],
        columns: [col('Lote', 17), col('Edad', 7), col('Piezas'), col('Cámaras', 15, true)],
        rows,
        search: 'code',
        keys: [
            key('f', 'Todos los lotes', { kind: 'lots', page: 1 }),
            key('b', 'Altas tardías', { kind: 'registrations' }),
        ],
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
    const summary = [
        section('Lote'),
        field('Código', data.code, 'accent'),
        field('Fecha', day(data.created_on)),
        measure(
            'En curso',
            `${unfinished_quantity} / ${data.initial_quantity}`,
            Number(unfinished_quantity) / Number(data.initial_quantity),
        ),
        ...(history_knowledge.gaps.length ? [{ text: 'Historia incompleta', warn: true }] : []),
    ];
    const rows: Row[] = portions.map((p) => {
        const origin = p.parent_id ? `de #${p.parent_id}` : 'Recepción';
        const detail = [
            ...summary,
            section(`Porción #${p.id}`),
            field('Destino', api.chamber(p.chamber_id)),
            field('Piezas', p.quantity, 'accent'),
            field('Estado', p.finished ? 'Finalizada' : 'En curso', p.finished ? 'muted' : 'accent'),
            section('Procedencia'),
            field('Origen', p.parent_id ? `Porción #${p.parent_id}` : 'Recepción'),
            field('Fecha', day(p.occurred_on)),
            field(
                'Registro',
                !p.parent_id
                    ? 'Recepción'
                    : p.fact_basis === 'position_confirmation'
                      ? 'Posición confirmada'
                      : 'Movimiento declarado',
            ),
        ];
        const target: Operation | undefined =
            !p.finished && intake?.status !== 'pending' ? { kind: 'move', lot: data, portion: p } : undefined;
        return {
            ...record(`portion${p.id}`, `#${p.id} · ${api.chamber(p.chamber_id)}`, data.code, detail),
            indicator: {
                value: `${p.quantity} ud · ${origin}`,
                ratio: Number(p.quantity) / Number(data.initial_quantity),
            },
            tone: p.finished ? 'muted' : 'accent',
            keys: target ? [key('m', 'Mover o finalizar', target)] : [],
        };
    });
    const current = rows.filter((_, i) => !portions[i]!.finished),
        finished = rows.filter((_, i) => portions[i]!.finished);
    rows.length = 0;
    if (current.length) rows.push(section('Porciones en curso'), ...current);
    if (finished.length) rows.push(section('Finalizadas'), ...finished);
    if (intake?.status === 'pending')
        rows.push(
            line(
                'intake',
                `${day(intake.due_on)}   Salida automática → ${api.chamber(intake.destination_id)}`,
                roomPage(intake.destination_id),
            ),
        );
    rows.push(
        section('Trazabilidad'),
        line('route', `Recorrido${history_knowledge.gaps.length ? ' · Historia incompleta' : ''}`, {
            kind: 'route',
            id,
        }),
        line('cases', 'Incidencias', cases({ lot: id, label: data.code })),
    );
    return {
        title: `◆ ${data.code} · ${day(data.created_on)}`,
        detailTitle: 'Porción y procedencia',
        stats: [
            stat('Iniciales', data.initial_quantity, { jump: 'route' }),
            stat('En curso', unfinished_quantity, { jump: current[0]?.id }),
            stat(
                'Finalizadas',
                BigInt(String(data.initial_quantity).replace(/\.0+$/, '')) -
                    BigInt(unfinished_quantity.replace(/\.0+$/, '')),
                { jump: finished[0]?.id },
            ),
            stat('Porciones', portions.length, { jump: rows.find((r) => r.target)?.id }),
        ],
        detail: summary,
        rows,
        keys: [
            ...lotKeys(id, data.code),
            key('y', 'Trazabilidad e historial', lotHistory(id, !!intake)),
            ...(intake
                ? [
                      key('c', 'Corregir recepción', editLot(id, true)),
                      key('t', 'Corregir cantidad inicial', editLot(id, 'quantity')),
                  ]
                : []),
            key('a', 'Anotar incidencia', { kind: 'note', lot: data }),
        ],
    };
}

async function route(api: Api, id: number): Promise<Sheet> {
    const [journey, lot] = await Promise.all([
        api.get<{ movements: Movement[]; history_knowledge: { revision: number; gaps: Gap[] } }>(`/lots/${id}/route`),
        api.get<{
            data: Lot;
            intake: { chamber_id: number; received_on: string; due_on: string; movement_id: number | null } | null;
        }>(`/lots/${id}`),
    ]);
    const rows: Row[] = [section('Recepción')];
    const knowledge = { ...journey.history_knowledge, due: lot.intake?.due_on };
    if (lot.intake)
        rows.push(
            record('receive', `● ${day(lot.intake.received_on)}  ${api.chamber(lot.intake.chamber_id)}`, 'Recepción', [
                section(lot.data.code),
                field('Fecha', day(lot.intake.received_on)),
                field('Cámara', api.chamber(lot.intake.chamber_id)),
                field('Piezas', lot.data.initial_quantity, 'accent'),
            ]),
        );
    else rows.push(line('missing', 'Sin recepción registrada'));
    if (lot.intake)
        rows.at(-1)!.keys = [
            key('e', 'Corregir recepción', editLot(id, true)),
            key('v', 'Revisiones de recepción', history('Recepción', `/lots/${id}/intake/revisions`, {}, true)),
        ];
    if (knowledge.gaps.length) rows.push(section('Historial incompleto'));
    for (const [index, gap] of knowledge.gaps.entries())
        rows.push({
            ...record(gap.from, `${day(gap.from)} – ${day(gap.to)}  Sin historial confirmado`, lot.data.code, [
                section('Historial incompleto'),
                field('Desde', day(gap.from)),
                field('Hasta', day(gap.to)),
            ]),
            warn: true,
            keys: [
                key('e', 'Editar laguna', editGaps(id, knowledge, index)),
                key('x', 'Retirar laguna', editGaps(id, knowledge, index, true)),
            ],
        });
    if (journey.movements.length) rows.push(section('Recorrido · movimientos'));
    for (const m of journey.movements) {
        const automatic = m.movement_id === lot.intake?.movement_id;
        const what =
            m.status === 'cancelled'
                ? 'Anulado'
                : automatic
                  ? 'Traslado automático'
                  : m.fact_basis === 'position_confirmation'
                    ? 'Posición confirmada'
                    : m.outputs.some(
                            (o) =>
                                o.branch === 'moved' &&
                                api.chambers.some((c) => c.id === o.chamber_id && c.kind === 'terminal'),
                        )
                      ? 'Finalización'
                      : 'Traslado';
        const outputs = [
            section(`${what} #${m.movement_id}`),
            field('Fecha', day(m.occurred_on)),
            field('Revisión', m.revision),
            field('Origen', `Porción #${m.input_portion_id}`),
            section('Destinos'),
            ...m.outputs.map((o) =>
                field(
                    `#${o.id}${o.branch === 'remainder' ? ' · Resto' : ''}`,
                    `${api.chamber(o.chamber_id)} · ${o.quantity} ud`,
                ),
            ),
        ];
        const title = `${day(m.occurred_on)}  ${what} #${m.movement_id} · r${m.revision} · origen #${m.input_portion_id}`;
        rows.push({
            ...record(String(m.movement_id), `● ${day(m.occurred_on)}   ${what}`, title, outputs),
            indicator: { value: `#${m.movement_id} · r${m.revision}` },
            warn: m.status === 'cancelled',
            keys: [
                key(
                    'v',
                    'Revisiones del movimiento',
                    history(`Movimiento #${m.movement_id}`, `/movements/${m.movement_id}/revisions`),
                ),
                key(
                    'b',
                    'Ficha y comprobante',
                    documentPage(`Movimiento #${m.movement_id}`, `/movements/${m.movement_id}`),
                ),
                ...(automatic
                    ? [key('e', 'Corregir recepción', editLot(id, true))]
                    : [
                          key(
                              'e',
                              m.status === 'cancelled' ? 'Reactivar movimiento' : 'Corregir movimiento',
                              editMovement(m.movement_id),
                          ),
                          ...(m.outputs.some((o) => journey.movements.some((child) => child.input_portion_id === o.id))
                              ? [key('d', 'Corregir un descendiente', editMovement(m.movement_id, 'direct'))]
                              : []),
                          m.status === 'cancelled'
                              ? key('x', 'Corregir fecha de anulación', editMovement(m.movement_id, 'redate'))
                              : key('x', 'Anular movimiento', editMovement(m.movement_id, 'cancel')),
                      ]),
            ],
        });
        for (const o of m.outputs)
            rows.push({
                ...line(
                    `out${o.id}`,
                    `╰─ #${o.id}  ${api.chamber(o.chamber_id)}${o.branch === 'remainder' ? ' · Resto' : ''}`,
                ),
                indicator: { value: `${o.quantity} ud` },
                tone: o.branch === 'remainder' ? 'lilac' : 'accent',
            });
    }
    const gaps = knowledge.gaps;
    return {
        title: `↳ ${lot.data.code} · Recorrido`,
        keys: [
            key('y', 'Trazabilidad e historial', lotHistory(id, !!lot.intake)),
            ...(lot.intake ? [key('a', 'Añadir laguna', editGaps(id, knowledge))] : []),
        ],
        rows,
        detailTitle: 'Registro de origen',
        stats: [
            stat('Recepción', lot.intake ? day(lot.intake.received_on) : '—', {
                jump: lot.intake ? 'receive' : undefined,
            }),
            stat('Movimientos', journey.movements.length, { jump: journey.movements[0]?.movement_id.toString() }),
            stat('Revisados', journey.movements.filter((m) => m.revision > 0).length, {
                jump: journey.movements.find((m) => m.revision > 0)?.movement_id.toString(),
            }),
            stat('Lagunas', gaps.length, { jump: gaps[0]?.from, tone: gaps.length ? 'temperature' : 'accent' }),
        ],
    };
}

function alerts(scope?: Scope, active = true, before?: number): Page {
    return explore(async (api) => {
        type Alert = {
            id: number;
            title: string;
            severity: string;
            chamber_id: number;
            threshold_at: string;
            incident_id: number | null;
        };
        const page = await api.get<{ data: Alert[]; next_before: number | null }>('/alerts', {
            chamber_id: scope?.chamber,
            lot_id: scope?.lot,
            active,
            before,
        });
        const rows: Row[] = page.data.map((a) => ({
            ...line(
                `alert:${a.id}`,
                `${api.chamber(a.chamber_id)} · ${a.title} · ${stamp(a.threshold_at)}`,
                documentPage(`Alerta #${a.id}`, `/alerts/${a.id}`),
            ),
            warn: a.severity === 'error',
            indicator: { value: a.severity === 'error' ? 'Error' : 'Aviso' },
            keys: [
                key('m', 'Mediciones actuales', history('Mediciones actuales', `/alerts/${a.id}/measurements`)),
                ...(a.incident_id ? [key('i', 'Incidencia', { kind: 'incident', id: a.incident_id })] : []),
            ],
        }));
        if (page.next_before) rows.push(line('more', 'Más alertas →', alerts(scope, active, page.next_before)));
        return {
            title: active ? 'Alertas activas' : 'Alertas finalizadas',
            rows,
            empty: 'Sin alertas',
            keys: [key('f', active ? 'Ver finalizadas' : 'Ver activas', alerts(scope, !active))],
        };
    });
}

async function processing(api: Api, id: number) {
    const { processing: p } = await api.get<{
        processing: {
            last_error: string | null;
            evaluated_through: string | null;
            pending_input_changes: boolean;
        } | null;
    }>(`/chambers/${id}/conditions`);
    const status = p?.last_error
        ? 'Error de evaluación'
        : !p?.evaluated_through || p.pending_input_changes
          ? 'Evaluación pendiente'
          : 'Evaluación';
    return {
        ...line(
            'evaluation',
            status,
            documentPage('Condiciones', `/chambers/${id}/conditions`),
            p ? details(api, p) : undefined,
        ),
        indicator: { value: p?.evaluated_through ? stamp(p.evaluated_through) : 'Sin fecha' },
        warn: status !== 'Evaluación',
    };
}

async function room(api: Api, id: number): Promise<Sheet> {
    const [snapshot, evaluation] = await Promise.all([occupancy(api), processing(api, id)]);
    const c = snapshot.chambers.find((c) => c.id === id);
    if (!c) throw Error('Cámara fuera de la ocupación actual.');
    const s = c.state;
    const controls = [
        section('Control climático'),
        { ...line('state', limits(s?.applied), { kind: 'setpoints', id }), label: 'Registrada' },
        { ...line('plan', limits(s?.nominal), { kind: 'plan', id }), label: 'Plan' },
        ...fields([
            field('Modo', s ? modes[s.mode] : 'Sin registro'),
            ...(s?.next_stage_on ? [field('Próxima etapa', day(s.next_stage_on))] : []),
        ]),
        evaluation,
        line('alerts', 'Avisos y errores', alerts({ chamber: id, label: c.name })),
        line('rules', 'Reglas de cámara', chamberRules(id)),
        line('archive', 'Archivo de evaluaciones v1', runs(id)),
        line('cases', 'Incidencias', cases({ chamber: id, label: c.name })),
        section(`Lotes · ${c.lots.length}`),
        ...(!c.lots.length ? [line('no-lots', 'Sin piezas en curso')] : []),
        ...c.lots.map((l) => lotLink(l, c)),
    ];
    const rows = [section('Sensores · últimas lecturas')];
    const to = Math.floor(Date.parse(snapshot.as_of) / interval) * interval;
    const charts = await Promise.allSettled(c.sensors.map((sensor) => series(api, sensor, to, 6)));
    for (const sensor of c.sensors) {
        rows.push({
            ...line(
                `sensor${sensor.id}`,
                `${reading(sensor, snapshot.as_of)}   ${sensor.name}`,
                { kind: 'windows', sensor },
                sensorDetail(sensor, snapshot.as_of, c.name),
            ),
            label: metric(sensor.metric),
            tone: sensor.metric === 'temperature' ? 'temperature' : 'humidity',
            keys: [key('h', 'Histórico', { kind: 'windows', sensor }), key('v', 'Asignación fija', assign(sensor.id))],
        });
    }
    if (!c.sensors.length) rows.push(line('empty', 'Sin sensores vinculados'));
    if (charts.some((chart) => chart.status === 'rejected'))
        rows.push({ ...line('chart-error', 'No se pudo cargar algún gráfico · r Reintentar'), warn: true });
    return {
        title: `▦ ${c.name}`,
        stats: [
            stat('Piezas', c.quantity, { jump: c.lots[0] && `lot${c.lots[0].id}` }),
            stat('Lotes', c.lots.length, {
                target: c.lots.length
                    ? { kind: 'report', title: c.name, rows: c.lots.map((l) => lotLink(l, c)) }
                    : undefined,
            }),
            stat('Consigna', s ? modes[s.mode] : '—', { tone: modeTone(s), target: { kind: 'setpoints', id } }),
            stat('Próxima etapa', s?.next_stage_on ? day(s.next_stage_on) : '—', { target: { kind: 'plan', id } }),
        ],
        rows: [...rows, ...controls],
        keys: [...roomKeys(id, c.name), ...manualKeys(id, s)],
        charts: charts.flatMap((chart) => (chart.status === 'fulfilled' ? [chart.value] : [])),
    };
}

async function plan(api: Api, id: number, definition = false): Promise<Sheet> {
    type Owner = { id: number; name: string; chamber_id: number | null; archived_at: string | null };
    const {
        current_version: v,
        plan: owned,
        data,
    } = await api.get<{ current_version: Version | null; plan?: Owner; data?: Owner }>(
        definition ? `/plans/${id}` : `/chambers/${id}/plan`,
    );
    const chamber = definition ? (data?.chamber_id ?? undefined) : id;
    const keys = planKeys(api, chamber, owned?.id ?? data?.id, v ?? undefined).filter(
        (k) => !(owned ?? data)?.archived_at || !['e', 't'].includes(k.key),
    );
    const name = chamber ? api.chamber(chamber) : data!.name;
    if (!v) return { title: `▤ Plan · ${name}`, keys, rows: [], empty: 'Sin versión publicada' };
    const state =
        chamber && !api.chambers.find((c) => c.id === chamber)?.archived_at
            ? (await api.get<{ state: State | null }>(`/chambers/${chamber}/setpoint`)).state
            : null;
    return planSheet(v, name, keys, state);
}
function planSheet(v: Version, name: string, keys: Shortcut[], state: State | null): Sheet {
    const current = v.steps.findIndex((step) => step.id === state?.step_id);
    const rows = v.steps.map((step, i) => {
        const duration = step.duration_days ? `${step.duration_days} días` : 'Hasta finalizar';
        const title = `${i === current ? 'Actual · ' : ''}${step.name} · ${duration}`;
        const detail = [
            section(i === current ? 'Etapa actual' : 'Etapa'),
            field('Nombre', step.name, 'accent'),
            field('Duración', duration),
            section('Consigna nominal'),
            ...ranges(step),
            ...(step.rules ?? []).flatMap((r) => [
                section(`Desviación · ${metric(r.metric)}`),
                field('Tolerancia', `−${r.permitted_below} / +${r.permitted_above}`),
                field(
                    'Duración',
                    `${r.duration_hours} h${r.window_hours ? ' en ' + r.window_hours + ' h' : ' continuas'}`,
                ),
            ]),
        ];
        return table(
            record(String(step.id), title, title, detail),
            cell(`${i === current ? '◆' : '○'} ${i + 1}  ${step.name}`, i === current ? 'accent' : 'lilac'),
            cell(duration, i === current ? 'accent' : undefined),
            ...climateCells(step),
            cell(step.rules?.length ?? 0, 'humidity'),
        );
    });
    return {
        title: `▤ ${v.title} · ${name}`,
        keys,
        rows,
        detailTitle: 'Etapa y reglas',
        columns: [col('Etapa'), col('Duración', 15), ...climateColumns, col('Reglas', 6, true)],
        stats: [
            stat('Versión', `v${v.revision}`),
            stat('Etapas', rows.length, { jump: rows[0]?.id }),
            stat('Actual', current < 0 ? '—' : `${current + 1} / ${rows.length}`, {
                jump: rows[current]?.id,
                tone: 'accent',
            }),
            stat('Próximo cambio', state?.next_stage_on ? day(state.next_stage_on) : '—', {
                jump: current < 0 ? undefined : rows[current + 1]?.id,
            }),
        ],
    };
}

async function setpoints(api: Api, id: number, before?: number): Promise<Sheet> {
    type Entry = { revision: number; effective_on: string; recorded_at: string; snapshot: State };
    const { data, next_before } = await api.get<{ data: Entry[]; next_before: number | null }>(
        `/chambers/${id}/setpoint-history`,
        { before },
    );
    const rows = data.map(({ revision, effective_on, recorded_at, snapshot: s }) => {
        const title = `${day(effective_on)} · r${revision} · ${modes[s.mode]}`;
        const detail = [
            section(`Revisión ${revision}`),
            field('Modo', modes[s.mode], 'accent'),
            field('Vigencia', day(effective_on)),
            field('Registro', stamp(recorded_at)),
            field('Referencia', s.reference_lot_id ? '#' + s.reference_lot_id : '—'),
            section('Registrada'),
            ...ranges(s.applied),
            section('Nominal'),
            ...ranges(s.nominal),
        ];
        return table(
            record(String(revision), title, title, detail),
            cell(`r${revision}`, 'lilac'),
            cell(day(effective_on), 'humidity'),
            cell(modes[s.mode], modeTone(s)),
            ...climateCells(s.applied),
        );
    });
    if (next_before) rows.push(line('more', 'Anteriores →', { kind: 'setpoints', id, before: next_before }));
    const latest = data[0];
    return {
        title: `◷ Consignas · ${api.chamber(id)}`,
        keys: [
            key(
                'h',
                'Historial de ajustes manuales',
                history('Intervenciones manuales', `/chambers/${id}/manual-setpoints`),
            ),
            ...(before ? [] : manualKeys(id, latest?.snapshot)),
        ],
        rows,
        detailTitle: 'Registrada y nominal',
        columns: [col('Rev.', 7), col('Vigencia', 11), col('Modo'), ...climateColumns],
        stats: latest
            ? [
                  stat(before ? 'Primera visible' : 'Última revisión', `r${latest.revision}`, {
                      jump: String(latest.revision),
                  }),
                  stat('Vigencia', day(latest.effective_on)),
                  stat('Modo', modes[latest.snapshot.mode], { tone: modeTone(latest.snapshot) }),
                  stat('En página', data.length, { jump: rows.at(-1)?.id }),
              ]
            : undefined,
    };
}

export async function series(api: Api, sensor: Sensor, to: number, hours: number): Promise<Series> {
    const from = to - Math.round(hours * 3600000);
    const { data } = await api.get<{ data: Window[] }>(`/sensors/${sensor.id}/reading-windows`, {
        from: new Date(from).toISOString(),
        to: new Date(to).toISOString(),
    });
    const map = new Map(data.map((r) => [Date.parse(r.starts_at), r]));
    const first = Math.floor(from / interval) * interval;
    return {
        sensor,
        from: first,
        to: Math.ceil(to / interval) * interval,
        points: Array.from(
            { length: Math.ceil((to - first) / interval) },
            (_, i) => map.get(first + i * interval) ?? null,
        ),
    };
}

async function windows(api: Api, page: Extract<Page, { kind: 'windows' }>): Promise<Sheet> {
    const { sensor, until, hours = 24 } = page;
    const now = Math.floor(Date.now() / interval) * interval;
    const chart = await series(api, sensor, until ?? now, hours);
    const { from, points } = chart;
    const end = until ?? now,
        startTime = end - Math.round(hours * 3600000);
    const rows: Row[] = [];
    for (let i = points.length - 1; i >= 0; i--) {
        const r = points[i];
        const start = from + i * interval;
        if (!r) {
            while (i > 0 && !points[i - 1]) i--;
            rows.push({
                ...line(`gap${start}`, `${stamp(from + i * interval)} – ${stamp(start + interval)}   Sin ventanas`),
                warn: true,
            });
            continue;
        }
        const label = `${stamp(start)}–${time(start + interval)}`;
        const mean = r.mean == null ? 'Sin valor' : `${val(r.mean)} ${r.unit}`;
        const range = r.minimum == null || r.maximum == null ? '—' : `${val(r.minimum)} – ${val(r.maximum)}`;
        const native = r.lane === 'ha_statistics';
        const count = native ? 'Est. HA' : `${r.numeric_count}/${r.sample_count}`;
        const partial = r.mean == null || (!native && r.numeric_count < r.sample_count);
        rows.push(
            table(
                record(String(start), label, sensor.name, [
                    section(metric(sensor.metric)),
                    field('Media', mean, sensor.metric === 'temperature' ? 'temperature' : 'humidity'),
                    field('Mínimo', r.minimum == null ? '—' : `${val(r.minimum)} ${r.unit}`),
                    field('Máximo', r.maximum == null ? '—' : `${val(r.maximum)} ${r.unit}`),
                    section('Ventana · 5 min'),
                    field('Intervalo', label),
                    field('Inicio UTC', new Date(start).toISOString()),
                    native
                        ? field('Origen', 'Home Assistant · Media ponderada por tiempo', 'lilac')
                        : measure('Válidas', count, r.numeric_count / Math.max(1, r.sample_count)),
                    section('Registro original'),
                    ...details(api, r),
                ]),
                cell(label),
                cell(mean, sensor.metric === 'temperature' ? 'temperature' : 'humidity'),
                cell(range, 'lilac'),
                cell(count, partial ? 'danger' : native ? 'lilac' : 'accent'),
            ),
        );
    }
    const valid = points.filter((p): p is Window => p?.mean != null);
    const extreme = (kind: 'minimum' | 'maximum') => {
        const p = valid.reduce<Window | undefined>(
            (best, p) =>
                p[kind] != null &&
                (!best ||
                    (kind === 'minimum' ? Number(p[kind]) < Number(best[kind]) : Number(p[kind]) > Number(best[kind])))
                    ? p
                    : best,
            undefined,
        );
        return stat(kind === 'minimum' ? 'Mínimo' : 'Máximo', p ? `${val(p[kind]!)} ${p.unit}` : '—', {
            jump: p && String(Date.parse(p.starts_at)),
        });
    };
    const last = points.at(-1);
    const zoom = hours === 24 ? 6 : hours === 6 ? 72 : 24;
    const next = end + Math.round(hours * 3600000);
    const span = `${val(String(hours))} h`;
    return {
        title: `∿ ${sensor.name} · ${span}`,
        stats: [
            stat('Última media', last?.mean != null ? `${val(last.mean)} ${last.unit}` : '—', {
                jump: last ? String(Date.parse(last.starts_at)) : undefined,
            }),
            extreme('minimum'),
            extreme('maximum'),
            stat('Con valor', `${valid.length} / ${points.length}`, {
                tone: valid.length === points.length ? 'accent' : 'temperature',
            }),
        ],
        columns: [col('Intervalo', 22), col('Media'), col('Mín. – máx.', 18, true), col('Válidas', 9, true)],
        charts: [chart],
        rows,
        keys: [
            ...analysisKeys(sensor, startTime, end),
            key('b', `← ${span}`, { ...page, until: startTime }),
            ...(until ? [key('d', `${span} →`, { ...page, until: next >= now ? undefined : next })] : []),
            key('z', `Ver ${zoom} h`, { ...page, hours: zoom }),
            key('v', 'Ahora', { kind: 'windows', sensor, hours }),
            key('e', 'Renombrar sensor', rename('sensors', sensor.id)),
        ],
    };
}

function caseDetail(i: Incident): Detail[] {
    return [
        section(`Expediente #${i.id} · r${i.revision}`),
        field('Título', i.title, 'accent'),
        field('Categoría', i.category_name),
        field('Fecha', day(i.occurred_on)),
        section('Estado'),
        { ...field('Hecho', facts[i.fact_status]), warn: i.fact_status === 'active' },
        field('Gestión', management[i.status]),
        ...(i.new_evidence_since_closure ? [{ text: 'Evidencia nueva', warn: true }] : []),
    ];
}

function combined(page: Extract<Page, { kind: 'incidents' }>) {
    return query('Combinar filtros', (api) => {
        const c = page.criteria,
            scope = page.scope;
        const fact = select('Hecho', { any: 'Todos', ...facts }, c?.fact_status ?? 'any'),
            status = select('Gestión', { any: 'Todas', ...management }, c?.status ?? 'any'),
            evidence = select(
                'Evidencia nueva tras el cierre',
                { any: 'Indiferente', yes: 'Sí', no: 'No' },
                c?.new_evidence_since_closure === undefined ? 'any' : c.new_evidence_since_closure ? 'yes' : 'no',
            );
        const room = choice(
            'Ubicación',
            [{ id: 0, name: 'Todas' }, ...api.chambers.filter((r) => r.kind !== 'terminal')],
            scope?.chamber ?? 0,
        );
        const code = text('Código de lote · vacío para todos', scope?.lot ? `#${scope.lot}` : '', 255);
        code.optional = true;
        return {
            fields: [fact, status, evidence, room, code],
            page: async () => {
                const lot =
                    code.value === `#${scope?.lot}`
                        ? scope?.lot
                        : code.value
                          ? (await api.lookup(code.value)).id
                          : undefined;
                const chamber = Number(room.value) || undefined;
                return {
                    kind: 'incidents',
                    filter: 'Todas',
                    scope: {
                        lot,
                        chamber,
                        label:
                            [chamber && api.chamber(chamber), code.value].filter(Boolean).join(' · ') ||
                            'Todos los lotes',
                    },
                    criteria: {
                        fact_status: fact.value === 'any' ? undefined : fact.value,
                        status: status.value === 'any' ? undefined : status.value,
                        new_evidence_since_closure: evidence.value === 'any' ? undefined : evidence.value === 'yes',
                        label:
                            [fact, status, evidence]
                                .filter((f) => f.value !== 'any')
                                .map((f) => `${f.label}: ${f.options!.find((o) => o.id === f.value)!.name}`)
                                .join(' · ') || 'Todas',
                    },
                };
            },
        };
    });
}
async function incidents(api: Api, page: Extract<Page, { kind: 'incidents' }>): Promise<Sheet> {
    const { filter, scope, before, criteria } = page;
    const [{ data, next_before }, groups] = await Promise.all([
        api.get<{ data: Incident[]; next_before: number | null }>('/incidents', {
            ...(criteria
                ? {
                      fact_status: criteria.fact_status,
                      status: criteria.status,
                      new_evidence_since_closure: criteria.new_evidence_since_closure,
                  }
                : filters[filter]),
            before,
            lot_id: scope?.lot,
            chamber_id: scope?.chamber,
        }),
        incidentGroups(api, scope),
    ]);
    const rows = data.map((i) => {
        const chamber = i.chamber_id ? api.chamber(i.chamber_id).split(' ')[0]! : '—';
        const detail = [
            ...caseDetail(i),
            section('Afectados'),
            field('Cámara', i.chamber_id ? api.chamber(i.chamber_id) : '—'),
            field('Lotes', lotCodes(i) || '—'),
            ...(i.description ? [section('Descripción'), { text: i.description }] : []),
        ];
        return table(
            {
                ...line(String(i.id), i.title, { kind: 'incident', id: i.id }, detail),
                codes: i.lots.map((l) => l.code),
            },
            cell(chamber, 'humidity'),
            cell(facts[i.fact_status], i.fact_status === 'active' ? 'danger' : 'muted'),
            cell(
                management[i.status],
                i.status === 'closed' ? 'accent' : i.status === 'following' ? 'lilac' : 'temperature',
            ),
            cell(
                `${i.new_evidence_since_closure ? '◆ ' : ''}#${i.id} ${i.title}`,
                i.new_evidence_since_closure ? 'temperature' : undefined,
            ),
            cell(lotCodes(i), 'muted'),
        );
    });
    if (next_before) rows.push(line('more', 'Más incidencias →', { ...page, before: next_before }));
    const names = Object.keys(filters) as Filter[];
    const next = names[(names.indexOf(filter) + 1) % names.length]!;
    return {
        title: `! ${criteria?.label ?? filter} · ${scope?.label ?? 'Todos los lotes'}`,
        detailTitle: 'Expediente',
        stats: groups.map((g) =>
            stat(g.row.text, g.row.indicator!.value, {
                short: g.filter,
                target: { kind: 'incidents', filter: g.filter, scope },
                tone: g.row.warn ? 'danger' : undefined,
            }),
        ),
        columns: [
            col('Cámara', 6, true),
            col('Hecho', 11, true),
            col('Gestión', 11, true),
            col('Incidencia'),
            col('Lotes', 14, true),
        ],
        rows,
        search: 'incident',
        empty: 'Sin incidencias en este filtro',
        keys: [
            key('g', 'Combinar filtros', combined(page)),
            key('v', 'Avisos y errores', alerts(scope)),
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
        origin: string;
        deviation: Episode | null;
        findings: Finding[];
        ended_on: string | null;
    };
    type Action = {
        id: number;
        action_id: string;
        revision: number;
        recorded_at: string;
        description: string;
    };
    const [{ data: i }, actions] = await Promise.all([
        api.get<{ data: Case }>(`/incidents/${id}`),
        api.cursor<Action>(`/incidents/${id}/actions`, { view: 'current' }, 'before'),
    ]);
    const summary = [
        ...caseDetail(i),
        ...(i.ended_on ? [field('Fin', day(i.ended_on))] : []),
        ...(i.description ? [section('Descripción'), { text: i.description }] : []),
    ];
    const rows = fields(summary);
    if (i.lots.length || i.chamber_id) rows.push(section('Lotes y cámara'));
    for (const l of i.lots) rows.push(line(`lot${l.id}`, `Lote ${l.code}`, lotPage(l.id)));
    if (i.chamber_id)
        rows.push(
            line('room', `Cámara ahora · ${api.chamber(i.chamber_id)}`, roomPage(i.chamber_id)),
            await processing(api, i.chamber_id),
        );
    if (i.findings.length) rows.push(section('Consignas históricas'));
    for (const f of i.findings) {
        const title = `#${f.portion_id} · ${f.quantity} piezas · Consigna histórica`;
        const detail = [
            section(`Porción #${f.portion_id}`),
            field('Piezas', f.quantity),
            section('Esperada'),
            ...ranges(f.expected_limits),
            section('Registrada'),
            ...ranges(f.applied_limits),
        ];
        rows.push({
            ...record(`finding${f.portion_id}`, `Porción #${f.portion_id}`, title, detail),
            indicator: { value: `${f.quantity} ud` },
        });
    }
    if (i.deviation) {
        const d = i.deviation;
        const unknown = d.details.unknown_microseconds ?? d.details.assumed_microseconds ?? 0;
        const total = Math.max(1, d.details.measured_microseconds + unknown);
        const mins = (n: number) => `${(n / 60000000).toLocaleString('es-ES', { maximumFractionDigits: 2 })} min`;
        rows.push(
            section('Alerta'),
            line(
                'evidence',
                `${d.run_id ? 'Evaluación v1' : 'Evidencia'} #${d.run_id ?? d.id} · ${metric(d.details.metric)}`,
                d.id
                    ? inspect('Evidencia de la alerta', d)
                    : {
                          kind: 'evidence',
                          episode: d,
                      },
            ),
            ...fields([
                field('Intervalo', `${stamp(d.starts_at)} – ${stamp(d.ends_at)}`),
                field('Umbral', stamp(d.threshold_at)),
                measure(
                    d.condition === 'missing' ? 'Sin cobertura' : d.condition === 'invalid' ? 'Con errores' : 'Medido',
                    mins(d.details.measured_microseconds),
                    d.details.measured_microseconds / total,
                    'danger',
                ),
                measure(
                    d.details.assumed_microseconds === undefined ? 'Desconocido' : 'Supuesto v1',
                    mins(unknown),
                    unknown / total,
                    'temperature',
                ),
            ]),
        );
    }
    rows.push(section(`Actuaciones · ${actions.length}`));
    if (api.operator?.can_write_production) rows.push(line('actions', 'Nueva actuación', { kind: 'action', id }));
    for (const a of actions)
        rows.push({
            ...record(`a${a.id}`, a.description, 'Actuación', [
                section('Actuación'),
                field('Registro', stamp(a.recorded_at)),
                section('Descripción'),
                { text: a.description },
            ]),
            label: stamp(a.recorded_at),
            keys: [
                key('c', 'Corregir actuación', editAction(id, a)),
                key(
                    'v',
                    'Revisiones de esta actuación',
                    history('Actuación', `/incidents/${id}/actions`, { view: 'history', action_id: a.action_id }),
                ),
            ],
        });
    return {
        title: `! #${id} · r${i.revision} · ${i.title}`,
        detailTitle: 'Evidencia y afectados',
        stats: [
            stat('Hecho', facts[i.fact_status], {
                tone: i.fact_status === 'active' ? 'danger' : 'accent',
                jump: i.deviation ? 'evidence' : undefined,
            }),
            stat('Gestión', management[i.status]),
            stat('Lotes', i.lots.length, { jump: i.lots[0] && `lot${i.lots[0].id}` }),
            stat('Actuaciones', actions.length, { jump: actions[0] && `a${actions[0].id}` }),
        ],
        rows,
        detail: [
            section('Afectados'),
            field('Cámara', i.chamber_id ? api.chamber(i.chamber_id) : '—'),
            field('Lotes', lotCodes(i) || '—', 'accent'),
            ...i.findings.map((f) => field(`#${f.portion_id}`, `${f.quantity} piezas`)),
            ...(i.deviation
                ? [
                      section('Cálculo histórico'),
                      field(
                          i.deviation.run_id ? 'Evaluación v1' : 'Alerta',
                          `#${i.deviation.run_id ?? i.deviation.id}`,
                      ),
                      field('Magnitud', metric(i.deviation.details.metric)),
                      field('Umbral', stamp(i.deviation.threshold_at)),
                  ]
                : []),
            ...(actions.length
                ? [
                      section('Última actuación'),
                      field('Registro', stamp(actions[0]!.recorded_at)),
                      { text: actions[0]!.description },
                  ]
                : []),
        ],
        keys: [
            key('a', 'Nueva actuación', { kind: 'action', id }),
            ...incidentKeys(i),
            key('h', 'Revisiones de incidencia', history(`Incidencia #${id}`, `/incidents/${id}/revisions`)),
            key(
                'b',
                'Historial de actuaciones',
                history('Actuaciones', `/incidents/${id}/actions`, { view: 'history' }),
            ),
            key('y', 'Ficha y vínculos de recálculo', inspect(`Incidencia #${id}`, i)),
            ...(i.deviation?.run_id ? [key('d', 'Evaluación completa', runPage(i.deviation.run_id))] : []),
            ...(i.deviation?.id
                ? [
                      key(
                          'd',
                          'Mediciones actuales',
                          history('Mediciones actuales', `/alerts/${i.deviation.id}/measurements`),
                      ),
                  ]
                : []),
        ],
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
    const intervals = stream.intervals.slice(d.details.first_interval, d.details.last_interval + 1);
    const rows = intervals.map((v) => {
        const label =
            v.state === 'measured_outside'
                ? 'Fuera de rango'
                : v.state === 'within_range'
                  ? 'En rango'
                  : 'Sin cobertura';
        const samples = v.samples.map((s) =>
            field(
                `#${s.sensor_id}`,
                s.numeric_value == null ? 'Sin medición' : val(s.numeric_value) + ' ' + (s.observation.unit ?? ''),
            ),
        );
        const title = `${stamp(v.from)}–${time(v.to)} · ${label}`;
        return table(
            line(v.from, title, inspect(title, v), [
                section('Intervalo'),
                field('Desde', stamp(v.from)),
                field('Hasta', stamp(v.to)),
                field('Estado', label),
                section('Sensores'),
                ...samples,
            ]),
            cell(`${stamp(v.from)}–${time(v.to)}`),
            cell(
                label,
                v.state === 'measured_outside' ? 'danger' : v.state === 'within_range' ? 'accent' : 'temperature',
            ),
            cell(samples.map((s) => `${s.label} ${s.text}`).join(' · '), 'humidity'),
        );
    });
    const byState = (label: string, test: (v: Interval) => boolean, tone: Tone) =>
        stat(label, intervals.filter(test).length, { tone, jump: intervals.find(test)?.from });
    return {
        title: `▤ Evidencia #${d.run_id} · ${metric(d.details.metric)} ${stream.rule.minimum}–${stream.rule.maximum}`,
        detailTitle: 'Intervalo histórico',
        columns: [col('Intervalo', 22), col('Estado', 15), col('Mediciones')],
        stats: [
            stat('Intervalos', intervals.length, { jump: rows[0]?.id }),
            byState('En rango', (v) => v.state === 'within_range', 'accent'),
            byState('Fuera de rango', (v) => v.state === 'measured_outside', 'danger'),
            byState('Sin cobertura', (v) => !['within_range', 'measured_outside'].includes(v.state), 'temperature'),
        ],
        rows,
    };
}

export async function load(api: Api, page: Exclude<Page, { kind: 'home' }>): Promise<Sheet> {
    switch (page.kind) {
        case 'explore':
        case 'snapshot':
            return page.load(api);
        case 'catalogue':
            return catalogue(api, page.resource);
        case 'mapping':
            return mapping(api, page);
        case 'plans':
            return plans(api, page.copyTo, page.archived);
        case 'definition':
            return plan(api, page.id, true);
        case 'versions':
            return versions(api, page.id);
        case 'version': {
            const [version, { data, current_revision }] = await Promise.all([
                api.get<Version>(`/plans/${page.id}/versions/${page.revision}`),
                api.get<{
                    data: { name: string; chamber_id: number | null; archived_at: string | null };
                    current_revision: number;
                }>(`/plans/${page.id}`),
            ]);
            return planSheet(
                version,
                data.name,
                [
                    ...planKeys(api, data.chamber_id ?? undefined, page.id, version, current_revision).filter(
                        (k) => k.key === 'e' && !data.archived_at,
                    ),
                    key('b', 'Versión vigente', { kind: 'definition', id: page.id }),
                ],
                null,
            );
        }
        case 'draft':
            return editor(api, page);
        case 'registrations':
            return registrations(api);
        case 'registration':
            return registration(api, page.id);
        case 'registrationBatch':
            return registration(api, page.id, page);
        case 'report':
            return {
                title: `▥ ${page.title} · ${page.rows.length}`,
                rows: page.rows,
                columns: page.columns,
                stats: page.stats,
            };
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
            const rooms = snap.chambers;
            const peak = Math.max(1, ...rooms.map((c) => Number(c.quantity)));
            const occupied = rooms.filter((c) => c.lots.length);
            const manual = rooms.filter((c) => c.state?.mode === 'manual');
            return {
                title: '▦ Cámaras',
                detailTitle: 'Ocupación y clima',
                stats: [
                    stat('Ocupadas', `${occupied.length} / ${rooms.length}`, {
                        jump: occupied[0] && `room${occupied[0].id}`,
                    }),
                    stat('Piezas', snap.quantity, { tab: 2 }),
                    stat(
                        'Sensores',
                        rooms.reduce((n, r) => n + r.sensors.length, 0),
                        { target: { kind: 'sensors' } },
                    ),
                    stat('Modo manual', manual.length, { jump: manual[0] && `room${manual[0].id}` }),
                ],
                columns: [
                    col('Cámara'),
                    col('Piezas', 13),
                    col('Temp.', 9),
                    col('Humedad', 9),
                    col('Modo', 10, true),
                    col('Consig. °C', 12, true),
                    col('Consig. %', 12, true),
                ],
                rows: rooms.map((c) => roomRow(c, snap.as_of, peak)),
                keys: [
                    key('g', 'Sensores', { kind: 'sensors' }),
                    key('b', 'Planes', { kind: 'plans' }),
                    key('c', 'Catálogo', { kind: 'catalogue', resource: 'chambers' }),
                    key('a', 'Nueva ubicación', createResource('chambers')),
                ],
            };
        }
        case 'sensors': {
            const [snap, catalogue] = await Promise.all([occupancy(api), api.pages<Sensor>('/sensors')]);
            const assigned = new Map(
                snap.chambers.flatMap((room) => room.sensors.map((sensor) => [sensor.id, { sensor, room }] as const)),
            );
            const sensors = catalogue.filter((s) => !page.metric || s.metric === page.metric);
            const favorites = api.favorites();
            const starred = sensors.filter((s) => favorites.has(s.id));
            const count = (kind: string) => sensors.filter((s) => s.metric === kind).length;
            return {
                title: page.metric ? `∿ Sensores · ${metric(page.metric)}` : '∿ Sensores',
                detailTitle: 'Lectura del sensor',
                keys: [
                    key('c', 'Catálogo', { kind: 'catalogue', resource: 'sensors' }),
                    key('o', 'Fuentes y procesamiento', sources()),
                    key('a', 'Nuevo sensor', createResource('sensors')),
                ],
                stats: [
                    stat('Sensores', sensors.length, { target: page.metric ? { kind: 'sensors' } : undefined }),
                    ...(page.metric
                        ? []
                        : [
                              stat('Temperatura', count('temperature'), {
                                  tone: 'temperature',
                                  target: { kind: 'sensors', metric: 'temperature' },
                              }),
                              stat('Humedad', count('humidity'), {
                                  tone: 'humidity',
                                  target: { kind: 'sensors', metric: 'humidity' },
                              }),
                          ]),
                    stat('★ Favoritos', starred.length, { jump: starred[0]?.id.toString(), tone: 'lilac' }),
                ],
                columns: [
                    col('Cámara', 8, true),
                    col('Magnitud', 12, true),
                    col('Media', 11),
                    col('Sensor'),
                    col('Estado', 13, true),
                ],
                rows: sensors.map((sensor) => {
                    const { room, sensor: current } = assigned.get(sensor.id) ?? {};
                    const r = current?.reading;
                    const status = !current
                        ? 'Sin vincular'
                        : !r
                          ? 'Sin lectura'
                          : Date.parse(r.ends_at) < Math.floor(Date.parse(snap.as_of) / interval) * interval
                            ? 'Antigua'
                            : r.mean == null
                              ? 'Sin valor'
                              : r.numeric_count < r.sample_count
                                ? 'Parcial'
                                : 'Al día';
                    const tone = sensor.metric === 'temperature' ? 'temperature' : 'humidity';
                    return table(
                        {
                            ...line(
                                String(sensor.id),
                                sensor.name,
                                {
                                    kind: 'windows',
                                    sensor,
                                },
                                current && room
                                    ? sensorDetail(current, snap.as_of, room.name)
                                    : [
                                          section('Sensor'),
                                          field('Nombre', sensor.name),
                                          field('Magnitud', metric(sensor.metric)),
                                          field('Cámara', 'Sin vincular'),
                                      ],
                            ),
                            keys: [
                                key('e', 'Renombrar', rename('sensors', sensor.id)),
                                key('y', 'Historial y diagnóstico', sensorHistory(sensor)),
                                key('v', 'Asignación fija', assign(sensor.id)),
                                key('t', 'Asignación avanzada', { kind: 'mapping', id: sensor.id }),
                            ],
                        },
                        cell(`${favorites.has(sensor.id) ? '★' : ' '} ${room?.name.split(' ')[0] ?? '—'}`, 'lilac'),
                        cell(metric(sensor.metric), tone),
                        cell(r?.mean == null ? '—' : `${val(r.mean)} ${r.unit}`, status === 'Al día' ? tone : 'danger'),
                        cell(sensor.name),
                        cell(status, status === 'Al día' ? 'accent' : 'temperature'),
                    );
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
            return windows(api, page);
        case 'incidents':
            return incidents(api, page);
        case 'incident':
            return incident(api, page.id);
        case 'evidence':
            return evidence(api, page.episode);
        case 'text':
            return { title: `▤ ${page.title}`, rows: fields(page.lines) };
    }
}
