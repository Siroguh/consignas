import type { Api, Lot } from './api';
import {
    activeLots,
    agenda,
    calendar,
    cell,
    col,
    dashboardIncidents,
    dashboardSensors,
    day,
    distribution,
    interval,
    key,
    line,
    lotKeys,
    metric,
    occupancy,
    section,
    series,
    stat,
    table,
    val,
    type Occupancy,
    type Column,
    type Stat,
    type Row,
    type Sheet,
    type Tile,
} from './views';

type Room = Occupancy['chambers'][number];
type Sensor = Room['sensors'][number];
type Activity = { date: string; command: number; row: Row };
const pieces = (value: string) => BigInt(String(value).replace(/\.0+$/, ''));
const count = (n: bigint) => n.toLocaleString('es-ES');
const dateAt = (date: string, offset: number) =>
    new Date(Date.parse(date) + offset * 86400000).toISOString().slice(0, 10);
const shortDate = (date: string) => day(date).slice(0, 5);
const shortName = (c: Room) => c.name.match(/^\d+\b/)?.[0] ?? c.code.split('-').at(-1)!;
const report = (title: string, rows: Row[], columns?: Column[], stats?: Stat[]) => ({
    kind: 'report' as const,
    title,
    rows,
    columns,
    stats,
});
const failed = (id: string, text: string): Row => ({ ...line(id, text), warn: true });
const change = (n: bigint) => (n === 0n ? '=' : `${n > 0 ? '▲' : '▼'} ${count(n > 0 ? n : -n)}`);

// Fetch the detail resources progressively, sharing a small pool across panels.
function requests(signal: AbortSignal) {
    let active = 0;
    const waiting: (() => void)[] = [];
    return async function run<T>(get: () => Promise<T>): Promise<T> {
        if (active >= 4) await new Promise<void>((resolve) => waiting.push(resolve));
        else active++;
        try {
            signal.throwIfAborted();
            return await get();
        } finally {
            const next = waiting.shift();
            if (next) next();
            else active--;
        }
    };
}
type Request = ReturnType<typeof requests>;

function week(api: Api, snapshot: Occupancy, today: string): Row[] {
    const events = agenda(api, snapshot);
    const days = Array.from({ length: 7 }, (_, i) => dateAt(today, i));
    const tiles = days.map((date, i): Tile => {
        const rows = events.filter((e) => e.date === date).map((e) => e.row);
        const weekday = 'DLMXJVS'[new Date(date).getUTCDay()];
        return {
            id: `day:${date}`,
            text: `${weekday}${date.slice(-2)}${rows.length ? '·' + rows.length : ''}`,
            color: rows.length ? (i ? 'scheduled' : 'warning') : 'idle',
            target: rows.length ? report(day(date), rows) : undefined,
        };
    });
    const rows: Row[] = [
        section(`Semana · ${shortDate(today)} – ${shortDate(days[6]!)}`),
        { ...line('week', ''), tiles },
        ...events.slice(0, 3).map(({ date, row }) => ({ ...row, warn: date <= today })),
    ];
    if (events.length > 3)
        rows.push(
            line(
                'agenda',
                `Agenda completa · ${events.length}`,
                report(
                    'Agenda',
                    events.map((e) => e.row),
                ),
            ),
        );
    return rows;
}

function ages(snapshot: Occupancy): Row[] {
    const lots = activeLots(snapshot);
    const cuts = [1, 16, 31, 61, 91, 181, 366];
    const bins = cuts.map((start, i) => {
        const end = cuts[i + 1];
        const group = lots.filter(({ lot }) => lot.age_days >= start && (!end || lot.age_days < end));
        const total = group.reduce((n, l) => n + l.total, 0n);
        const label = end ? `${start}–${end - 1} días` : `${start}+ días`;
        return { label, total, group };
    });
    const max = Math.max(1, ...bins.map((b) => Number(b.total)));
    return [
        section('Antigüedad · piezas'),
        ...bins.map(({ label, group, total }) => ({
            ...line(
                `age:${label}`,
                label,
                group.length
                    ? report(
                          label,
                          group.map(({ lot, total: quantity }) =>
                              table(
                                  {
                                      ...line(`lot${lot.id}`, lot.code, { kind: 'lot', id: lot.id }),
                                      codes: [lot.code],
                                      keys: lotKeys(lot.id, lot.code),
                                  },
                                  cell(lot.code, 'accent'),
                                  cell(`${lot.age_days} d`, 'lilac'),
                                  cell(count(quantity), 'humidity', Number(quantity) / Number(total)),
                              ),
                          ),
                          [col('Lote', 18), col('Edad', 8), col('Piezas')],
                      )
                    : undefined,
            ),
            indicator: { value: count(total).padStart(6), ratio: Number(total) / max },
        })),
    ];
}

async function flow(api: Api, snapshot: Occupancy, run: Request): Promise<Row[]> {
    type Plan = { current_version: { steps: { id: number; name: string }[] } | null };
    const occupied = snapshot.chambers.filter((c) => c.lots.length);
    const stages = new Map<number, string>();
    await Promise.all(
        occupied
            .filter((c) => c.state?.participants.some((p) => p.step_id))
            .map(async (c) => {
                const plan = await run(() => api.get<Plan>(`/chambers/${c.id}/plan`, { at: snapshot.as_of }));
                for (const step of plan.current_version?.steps ?? []) stages.set(step.id, step.name);
            }),
    );
    type Entry = { room: Room; lot: Room['lots'][number] };
    const groups = new Map<string, { total: bigint; entries: Entry[] }>();
    for (const c of occupied)
        for (const lot of c.lots) {
            const step = c.state?.participants.find((p) => p.lot_id === lot.id)?.step_id;
            const name =
                c.kind === 'storage'
                    ? `Almacén ${shortName(c)}`
                    : step
                      ? (stages.get(step) ?? `Etapa #${step}`)
                      : 'Sin etapa';
            const group = groups.get(name) ?? { total: 0n, entries: [] as Entry[] };
            group.total += pieces(lot.quantity);
            group.entries.push({ room: c, lot });
            groups.set(name, group);
        }
    if (!groups.size) return [line('flow-empty', 'Sin piezas en curso')];
    return [...groups].map(([name, { total, entries }], i) => {
        const rows = entries.map(({ room, lot }) =>
            table(
                {
                    ...line(`${room.id}:${lot.id}`, lot.code, { kind: 'lot', id: lot.id }),
                    codes: [lot.code],
                    keys: lotKeys(lot.id, lot.code),
                },
                cell(shortName(room), 'humidity'),
                cell(lot.code, 'accent'),
                cell(lot.quantity, 'lilac', Number(lot.quantity) / Number(total)),
            ),
        );
        return {
            ...line(
                `stage:${name}`,
                `${i === groups.size - 1 ? '╰' : '├'}─ ${name}`,
                report(name, rows, [col('Cámara', 8), col('Lote', 18), col('Piezas')]),
            ),
            indicator: { value: count(total).padStart(6), ratio: Number(total) / Number(snapshot.quantity) },
        };
    });
}

type Movement = {
    movement_id: number;
    command_id: number;
    occurred_on: string;
    status: string;
    fact_basis: string;
    destination_id: number;
    quantity: string;
};
type Route = { movements: Movement[]; history_knowledge: { gaps: { from: string; to: string }[] } };

async function production(api: Api, snapshot: Occupancy, today: string, run: Request) {
    const lots = await run(() => api.pages<Lot & { command_id: number }>('/lots'));
    const terminal = new Set(api.chambers.filter((c) => c.kind === 'terminal').map((c) => c.id));
    const days = Array.from({ length: 30 }, (_, i) => ({
        date: dateAt(today, i - 29),
        quantity: 0n,
        lots: 0n,
        known: true,
    }));
    const events: Activity[] = [];
    await Promise.all(
        lots.map(async (lot) => {
            const { movements, history_knowledge } = await run(() => api.get<Route>(`/lots/${lot.id}/route`));
            const route = { kind: 'route' as const, id: lot.id };
            const initial = pieces(lot.initial_quantity);
            events.push({
                date: lot.created_on,
                command: lot.command_id,
                row: line(`in:${lot.id}`, `Recepción · ${lot.code} · ${count(initial)} ud`, route),
            });
            const finished: Movement[] = [];
            for (const m of movements) {
                if (m.status === 'cancelled') continue;
                const final = terminal.has(m.destination_id);
                if (final) finished.push(m);
                const kind =
                    m.fact_basis === 'position_confirmation'
                        ? 'Posición confirmada'
                        : final
                          ? 'Finalización'
                          : 'Traslado';
                const destination = final && kind === 'Finalización' ? '' : ` → ${api.chamber(m.destination_id)}`;
                events.push({
                    date: m.occurred_on,
                    command: m.command_id,
                    row: line(`move:${m.movement_id}`, `${kind} · ${lot.code}${destination} · ${m.quantity} ud`, route),
                });
            }
            for (const d of days) {
                if (d.date < lot.created_on) continue;
                if (history_knowledge.gaps.some((g) => g.from <= d.date && d.date < g.to)) d.known = false;
                let remaining = initial;
                for (const m of finished) if (m.occurred_on <= d.date) remaining -= pieces(m.quantity);
                if (remaining > 0n) {
                    d.lots++;
                    d.quantity += remaining;
                }
            }
        }),
    );
    const now = days.at(-1)!,
        previous = days.at(-2)!;
    if (now.quantity !== pieces(snapshot.quantity) || now.lots !== BigInt(snapshot.lot_count))
        throw Error('Ocupación modificada');
    events.sort((a, b) => b.command - a.command);
    const peak = Math.max(1, ...days.filter((d) => d.known).map((d) => Number(d.quantity)));
    const daily = days
        .map((d, i) => {
            const prev = days[i - 1];
            const delta = d.known && prev?.known ? change(d.quantity - prev.quantity) : '—';
            const moves = events.filter((e) => e.date === d.date).map((e) => e.row);
            return table(
                line(d.date, day(d.date), moves.length ? report(day(d.date), moves) : undefined),
                cell(day(d.date), 'humidity'),
                d.known
                    ? cell(count(d.quantity), 'accent', Number(d.quantity) / peak)
                    : cell('Historial incompleto', 'temperature'),
                cell(d.known ? d.lots : '—', 'lilac'),
                cell(delta, delta.startsWith('▼') ? 'temperature' : delta.startsWith('▲') ? 'accent' : 'muted'),
                cell(moves.length),
            );
        })
        .reverse();
    const delta = now.known && previous.known ? now.quantity - previous.quantity : undefined;
    const trend: Row = {
        ...line(
            'trend',
            `${shortDate(days[0]!.date)} → ${shortDate(today)}`,
            report(
                'Piezas en curso · 30 días',
                daily,
                [
                    col('Fecha', 10),
                    col('Piezas'),
                    col('Lotes', 6),
                    col('Variación', 12, true),
                    col('Registros', 9, true),
                ],
                [
                    stat('Hoy', snapshot.quantity, { delta }),
                    stat('Ayer', previous.known ? count(previous.quantity) : '—'),
                    stat('Días completos', `${days.filter((d) => d.known).length} / 30`),
                    stat('Días con registros', daily.filter((r) => r.target).length, {
                        jump: daily.find((r) => r.target)?.id,
                    }),
                ],
            ),
        ),
        indicator: { value: delta === undefined ? 'Ayer —' : `${change(delta)} vs. ayer` },
        spark: days.map((d) => (d.known ? Number(d.quantity) : null)),
    };
    return { events, trend, delta, lotsDelta: now.known && previous.known ? now.lots - previous.lots : undefined };
}

async function actions(api: Api, run: Request) {
    const incidents = await run(() => api.cursor<{ id: number }>('/incidents', {}, 'before'));
    const events: Activity[] = [];
    await Promise.all(
        incidents.map(async ({ id }) => {
            const { data } = await run(() =>
                api.get<{ data: { id: number; command_id: number; recorded_at: string; description: string }[] }>(
                    `/incidents/${id}/actions`,
                    { view: 'current', limit: 20 },
                ),
            );
            for (const a of data)
                events.push({
                    date: calendar.format(new Date(a.recorded_at)),
                    command: a.command_id,
                    row: line(`action:${a.id}`, `Actuación #${id} · ${a.description}`, { kind: 'incident', id }),
                });
        }),
    );
    return events;
}

function recent(events: Activity[]): Row[] {
    const rows = events
        .sort((a, b) => b.date.localeCompare(a.date) || b.command - a.command)
        .slice(0, 20)
        .map(({ row, date }) => ({
            ...row,
            label: day(date),
            tone: row.target?.kind === 'incident' ? ('temperature' as const) : ('humidity' as const),
        }));
    if (!rows.length) return [line('no-activity', 'Sin actividad')];
    return rows.length <= 5
        ? rows
        : [...rows.slice(0, 5), line('more-activity', 'Más actividad →', report('Actividad reciente', rows))];
}

type Evaluation = {
    coverage: { intervals: { from: string; to: string }[] };
    intervals: { coverage_interval: number; state: string }[];
};
type Climate = { color: Tile['color']; minutes?: number; missing?: boolean };

async function climate(api: Api, room: Room, to: number, run: Request): Promise<Climate> {
    const limits = room.state?.applied;
    if (!limits) return { color: 'idle' };
    if (!room.sensors.length) return { color: 'unknown' };
    const measured = new Set<number>();
    let missing = false,
        currentMissing = false,
        outside = false,
        covered = false;
    await Promise.all(
        room.sensors.map(async (sensor) => {
            const t = sensor.metric === 'temperature';
            const result = await run(() =>
                api.get<Evaluation>(`/sensors/${sensor.id}/deviations`, {
                    from: new Date(to - 86400000).toISOString(),
                    to: new Date(to).toISOString(),
                    minimum: t ? limits.temperature_min : limits.humidity_min,
                    maximum: t ? limits.temperature_max : limits.humidity_max,
                }),
            );
            for (const entry of result.intervals) {
                const window = result.coverage.intervals[entry.coverage_interval]!;
                const latest = Date.parse(window.to) === to;
                if (entry.state === 'measured_outside') {
                    // Simultaneous deviations in the same five-minute window count once per chamber.
                    measured.add(Date.parse(window.from));
                    outside ||= latest;
                } else if (entry.state === 'within_range') covered = true;
                else {
                    missing = true;
                    currentMissing ||= latest;
                }
            }
        }),
    );
    if (!covered && !measured.size) return { color: 'unknown' };
    return { color: outside ? 'outside' : currentMissing ? 'unknown' : 'normal', minutes: measured.size * 5, missing };
}

function heatmap(snapshot: Occupancy, states: Map<number, Climate>): Row[] {
    const tiles = snapshot.chambers.map((room): Tile => {
        const color = states.get(room.id)?.color ?? (room.state?.applied ? 'unknown' : 'idle');
        const symbol = color === 'outside' ? '!' : color === 'unknown' ? '?' : color === 'normal' ? '✓' : '–';
        return {
            id: `room:${room.id}`,
            text: `${shortName(room)}${symbol}`,
            color,
            target: { kind: 'room', id: room.id },
        };
    });
    return [section('Mapa térmico · 5 min'), { ...line('map', ''), tiles }];
}

function ranking(snapshot: Occupancy, states: Map<number, Climate>): Row[] {
    const rows = snapshot.chambers
        .filter((c) => c.state?.applied)
        .map((c) => ({ room: c, ...states.get(c.id) }))
        .sort((a, b) => (b.minutes ?? -1) - (a.minutes ?? -1))
        .map(({ room, minutes, missing }): Row => ({
            ...line(`deviation:${room.id}`, room.name, { kind: 'room', id: room.id }),
            indicator: {
                value:
                    minutes === undefined
                        ? 'Sin datos'
                        : `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, '0')}m${missing ? ' · parcial' : ''}`,
                ratio: minutes === undefined ? undefined : minutes / 1440,
            },
            warn: !!minutes || minutes === undefined,
        }));
    if (!rows.length) return [line('no-limits', 'Sin consignas aplicadas')];
    return rows.length <= 3
        ? rows
        : [
              ...rows.slice(0, 3),
              line('ranking', 'Todas las cámaras →', report('Fuera de rango medido · 24 h · consigna actual', rows)),
          ];
}

async function favorites(api: Api, snapshot: Occupancy, to: number, run: Request): Promise<Row[]> {
    const ids = [...api.favorites()];
    if (!ids.length) return [line('choose', '☆ Elegir sensores', { kind: 'sensors' })];
    const assigned = new Map(
        snapshot.chambers.flatMap((c) =>
            c.sensors.map((sensor) => [sensor.id, { sensor, room: shortName(c) }] as const),
        ),
    );
    return Promise.all(
        ids.map(async (id): Promise<Row> => {
            const current = assigned.get(id);
            try {
                const sensor = current?.sensor ?? (await run(() => api.get<{ data: Sensor }>(`/sensors/${id}`))).data;
                const chart = await run(() => series(api, sensor, to, 6));
                const last = chart.points.at(-1);
                return {
                    ...line(`star:${id}`, `★ ${current ? `${current.room} · ${metric(sensor.metric)}` : sensor.name}`, {
                        kind: 'windows',
                        sensor,
                    }),
                    indicator: { value: last?.mean == null ? '—' : `${val(last.mean)} ${last.unit}` },
                    tone: sensor.metric === 'temperature' ? 'temperature' : 'humidity',
                    spark: chart.points.map((p) => (p?.mean == null ? null : Number(p.mean))),
                };
            } catch {
                return failed(`star:${id}`, `Sensor #${id} · No disponible`);
            }
        }),
    );
}

export async function home(api: Api): Promise<Sheet> {
    const [snapshot, incidents] = await Promise.all([occupancy(api), dashboardIncidents(api)]);
    const sensors = dashboardSensors(snapshot);
    const occupied = snapshot.chambers.filter((c) => c.lots.length).length;
    const today = calendar.format(new Date(snapshot.as_of));
    const to = Math.floor(Date.parse(snapshot.as_of) / interval) * interval;
    const states = new Map<number, Climate>();
    const schedule = week(api, snapshot, today),
        bins = ages(snapshot),
        lots = distribution(snapshot);
    const pending = (id: string) => [line(id, 'Consultando…')];
    let trend = pending('history'),
        stages = pending('flow'),
        stars = pending('stars'),
        deviations = pending('deviations'),
        activity = pending('activity');
    const sheet: Sheet = {
        title: '▥ PRODUCCIÓN',
        rows: [],
        stats: [
            { label: 'Piezas en curso', short: 'Piezas', value: snapshot.quantity, tab: 2 },
            { label: 'Lotes activos', short: 'Lotes', value: String(snapshot.lot_count), tab: 2 },
            {
                label: 'Cámaras ocupadas',
                short: 'Ocupadas',
                value: `${occupied} / ${snapshot.chambers.length}`,
                tab: 1,
            },
            { label: 'Sensores al día', short: 'Sensores', value: sensors.value, target: { kind: 'sensors' } },
        ],
        keys: [key('g', 'Sensores', { kind: 'sensors' })],
        search: 'code',
    };
    function compose() {
        sheet.rows = [
            section('Piezas en curso · 30 días'),
            ...trend,
            ...schedule,
            section('Flujo · piezas por etapa'),
            ...stages,
            ...bins,
            ...lots,
        ];
        sheet.side = [
            ...heatmap(snapshot, states),
            section('Fuera · 24 h · consigna actual'),
            ...deviations,
            section('Favoritos · 6 h'),
            ...stars,
            ...incidents,
            section('Actividad reciente'),
            ...activity,
            ...sensors.rows,
        ];
    }
    compose();
    sheet.enrich = async (changed, signal) => {
        const run = requests(signal);
        const update = () => {
            if (!signal.aborted) {
                compose();
                changed();
            }
        };
        const history = production(api, snapshot, today, run)
            .then((data) => {
                trend = [data.trend];
                sheet.stats![0]!.delta = data.delta;
                sheet.stats![1]!.delta = data.lotsDelta;
                return data.events;
            })
            .catch(() => {
                trend = [failed('history', 'Histórico no disponible')];
                return null;
            })
            .finally(update);
        await Promise.all([
            favorites(api, snapshot, to, run)
                .then((rows) => {
                    stars = rows;
                })
                .finally(update),
            flow(api, snapshot, run)
                .then((rows) => {
                    stages = rows;
                })
                .catch(() => {
                    stages = [failed('flow', 'Etapas no disponibles')];
                })
                .finally(update),
            Promise.all(
                snapshot.chambers.map(async (c) => {
                    const state = await climate(api, c, to, run).catch((): Climate => ({ color: 'unknown' }));
                    states.set(c.id, state);
                }),
            ).then(() => {
                deviations = ranking(snapshot, states);
                update();
            }),
            Promise.all([history, actions(api, run).catch(() => null)]).then(([events, notes]) => {
                activity = recent([...(events ?? []), ...(notes ?? [])]);
                if (!events || !notes) activity.unshift(failed('partial', 'Actividad incompleta'));
                update();
            }),
        ]);
    };
    return sheet;
}
