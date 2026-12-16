import type { Api, Query } from './api';
import { positive, query, select, text, type Field } from './operations';
import { key, line, section, stamp, stat, type Detail, type Page, type Row, type Sheet, type Target } from './views';

type Entry = Record<string, unknown>;
export const explore = (load: (api: Api) => Sheet | Promise<Sheet>): Page => ({ kind: 'explore', load });
export function menu(title: string, items: [string, Target][]): Page {
    return explore(() => ({ title, rows: items.map(([name, target], i) => line(String(i), name, target)) }));
}
const labels: Record<string, string> = {
    id: 'ID',
    reason: 'Motivo',
    recorded_at: 'Registrado',
    revision: 'Revisión',
    previous_id: 'Anterior',
    command_id: 'Operación',
    occurred_on: 'Fecha física',
    received_on: 'Recepción',
    due_on: 'Traslado previsto',
    created_on: 'Alta',
    chamber_id: 'Ubicación',
    destination_id: 'Destino',
    lot_id: 'Lote',
    lot_ids: 'Lotes',
    code: 'Código',
    quantity: 'Piezas',
    initial_quantity: 'Piezas iniciales',
    parent_id: 'Porción de origen',
    consumed_by: 'Consumida por',
    status: 'Estado',
    fact_status: 'Hecho',
    title: 'Título',
    description: 'Descripción',
    content: 'Contenido',
    context: 'Contexto',
    receipt: 'Comprobante',
    payload: 'Datos enviados',
    snapshot: 'Estado registrado',
    before_content: 'Contenido previo',
    before: 'Antes',
    after: 'Después',
    name: 'Nombre',
    operation: 'Operación',
    action_id: 'Actuación',
    ended_on: 'Fin',
    ending: 'Finalización',
    effective_on: 'Vigencia',
    reference_lot_id: 'Referencia',
    applied: 'Aplicada',
    nominal: 'Nominal',
    limits: 'Límites',
    gaps: 'Lagunas',
    movements: 'Movimientos',
    pending: 'Pendiente',
    findings: 'Hallazgos',
    sensor_id: 'Sensor',
    entity_key: 'Entidad',
    metric: 'Magnitud',
    source_id: 'Fuente',
    archived_at: 'Archivado',
    position: 'Posición',
    certainty: 'Certeza',
    evidence_note: 'Evidencia',
    intervals: 'Intervalos',
    from: 'Desde',
    to: 'Hasta',
    starts_at: 'Inicio',
    ends_at: 'Fin',
    state: 'Estado',
    time_basis: 'Base temporal',
    lane: 'Origen',
    observed_at: 'Observación',
    first_observed_at: 'Primera observación',
    last_observed_at: 'Última observación',
    generated_at: 'Generación',
    sample_count: 'Muestras',
    numeric_count: 'Numéricas',
    invalid_count: 'Inválidas',
    mean: 'Media',
    minimum: 'Mínimo',
    maximum: 'Máximo',
    unit: 'Unidad',
    policy_version: 'Política',
    evaluated_through: 'Evaluado hasta',
    reference_count: 'Referencias',
    result_count: 'Resultados',
    last_error: 'Último error',
    pending_input_changes: 'Cambios pendientes',
    streams: 'Series por lote y regla',
    episodes: 'Episodios',
    evidence_references: 'Referencias de evidencia',
    rule: 'Regla',
    rules: 'Reglas',
    samples: 'Sensores',
    portions: 'Porciones',
    measured_outside_microseconds: 'Fuera medido',
    assumed_outside_microseconds: 'Fuera supuesto',
    threshold_reached_at: 'Umbral alcanzado',
    duration_microseconds: 'Duración',
    assignment: 'Asignación',
    current_version: 'Versión aplicada',
    steps: 'Etapas',
    duration_days: 'Días',
    last_capture_event: 'Último evento de captura',
    five_minute_windows: 'Ventanas de 5 min',
    native_statistics: 'Estadísticas nativas',
    first_window: 'Primera ventana',
    last_window: 'Última ventana',
    last_received_summary: 'Último resumen',
    window_count: 'Ventanas',
    last_evaluated_at: 'Última evaluación',
    next_due_at: 'Próxima evaluación',
    attempts: 'Intentos',
    available_at: 'Disponible',
    generation: 'Generación',
    evaluated_generation: 'Generación evaluada',
    references: 'Referencias',
    authority: 'Revisiones utilizadas',
    unassigned: 'Sin asignar',
    ongoing: 'En curso',
    active: 'Activo',
    numeric_value: 'Valor',
    observation: 'Observación',
    missing_reason: 'Motivo sin cobertura',
    measured_microseconds: 'Medido',
    assumed_microseconds: 'Supuesto',
    threshold_at: 'Umbral alcanzado',
    window_microseconds: 'Ventana',
    threshold_microseconds: 'Umbral',
    classification: 'Clasificación',
    plan_revision_id: 'Revisión de plan',
    mapping_revision_ids: 'Revisiones de asignación',
    movement_revision_ids: 'Revisiones de movimiento',
    lot_revision_ids: 'Revisiones de lote',
    mode: 'Modo',
    step_id: 'Etapa',
    plan_id: 'Plan',
    plan_version_id: 'Versión del plan',
    input: 'Origen',
    outputs: 'Salidas',
    position_confirmation: 'Posición confirmada',
    current_confirmed: 'Distribución confirmada',
    sensor_policy: 'Política de sensores',
    production_time_basis: 'Base temporal de producción',
    sealed_at: 'Sellado',
    latest_movement_revision: 'Última revisión del movimiento',
    quantity_present: 'Piezas presentes',
};
const terms: Record<string, string> = {
    open: 'Abierta',
    closed: 'Cerrada',
    following: 'Seguimiento',
    recorded: 'Registrado',
    active: 'Activo',
    ended: 'Terminado',
    unknown: 'Desconocido',
    superseded: 'Sustituido',
    cancelled: 'Anulado',
    corrected: 'Traslado',
    measured_outside: 'Fuera medido',
    missing_assumed_outside: 'Sin cobertura · fuera supuesto',
    within_range: 'En rango',
    covered: 'Cubierto',
    missing: 'Sin cobertura',
    temperature: 'Temperatura',
    humidity: 'Humedad',
    uncertain: 'Incierta',
    confirmed: 'Confirmada',
    withdrawn: 'Retirada',
    replaced: 'Sustituida',
};
const label = (k: string) => labels[k] ?? k.replaceAll('_', ' ');
export const hours = (us: number) => `${(us / 3600000000).toLocaleString('es-ES', { maximumFractionDigits: 4 })} h`;
const structured = (v: unknown): v is Entry => v !== null && typeof v === 'object';
function value(api: Api, k: string, v: unknown): string {
    if (structured(v)) return `→ ${Array.isArray(v) ? v.length : Object.keys(v).length}`;
    if (v == null) return '—';
    if (typeof v === 'boolean') return v ? 'Sí' : 'No';
    if (typeof v === 'number' && k.endsWith('_microseconds')) return `${hours(v)} · ${v} µs`;
    if (typeof v === 'number' && ['destination_id', 'chamber_id'].includes(k)) return `${api.chamber(v)} (#${v})`;
    if (['status', 'state', 'fact_status', 'metric', 'certainty', 'classification'].includes(k))
        return terms[String(v)] ?? String(v);
    return String(v);
}
const entries = (data: object) =>
    Object.entries(data).filter(
        ([k]) => !['actor_id', 'actor_name', 'updated_by', 'responsible_actor_id', 'change_responsible'].includes(k),
    );
export function details(api: Api, data: object): Detail[] {
    return entries(data).map(([k, v]) => ({ label: label(k), text: value(api, k, v) }));
}
function summary(api: Api, r: Entry) {
    const date = r.recorded_at ?? r.from ?? r.starts_at ?? r.occurred_on;
    return [
        r.revision != null ? `r${r.revision}` : r.id != null ? `#${r.id}` : null,
        typeof date === 'string' && date.includes('T') && Number.isFinite(Date.parse(date)) ? stamp(date) : date,
        r.kind ?? r.operation ?? r.name ?? r.code ?? r.title,
        r.lot_id ? `Lote #${r.lot_id}` : null,
        r.sensor_id ? `Sensor #${r.sensor_id}` : null,
        ...['metric', 'chamber_id', 'destination_id', 'fact_status', 'status', 'state']
            .filter((k) => r[k] != null)
            .map((k) => value(api, k, r[k])),
        r.quantity ? `${r.quantity} ud` : null,
        r.consumed_by ? `Consumida #${r.consumed_by}` : null,
        r.window_count != null ? `${r.window_count} ventanas · ${r.native_statistics} estadísticas` : null,
        r.result_count != null ? `${r.result_count} resultados` : null,
        r.description ?? r.reason,
    ]
        .filter(Boolean)
        .join(' · ');
}

// Only expand the selected level: a sealed evaluation can contain thousands of sample intervals.
export function inspect(title: string, data: unknown): Page {
    return { kind: 'snapshot', load: (api) => documentSheet(api, title, data) };
}
export function documentSheet(api: Api, title: string, data: unknown): Sheet {
    if (!structured(data)) return { title, rows: [line('value', value(api, '', data))] };
    const rows = entries(data).map(([k, v]) => {
        const name = Array.isArray(data) ? `#${Number(k) + 1}` : label(k);
        const info = structured(v) && !Array.isArray(v) ? details(api, v) : [{ label: name, text: value(api, k, v) }];
        const preview = structured(v) ? summary(api, v) || value(api, k, v) : value(api, k, v);
        return line(
            k,
            `${name} · ${preview}`,
            structured(v) ? inspect(`${title} · ${name}`, v) : { kind: 'text', title: name, lines: info },
            info,
        );
    });
    return { title, rows, empty: 'Sin datos' };
}
export function documentPage(title: string, path: string, params: Query = {}): Page {
    return explore(async (api) => documentSheet(api, title, await api.get(path, params)));
}
export function records(api: Api, title: string, data: Entry[], snapshotPath?: string): Row[] {
    return data.map((r, i) => {
        const name = summary(api, r) || `${title} · ${i + 1}`;
        return line(
            String(r.id ?? `r${r.revision ?? i}`),
            name,
            snapshotPath
                ? documentPage(`${title} · r${r.revision}`, `${snapshotPath}/${r.revision}`)
                : inspect(name, r),
            details(api, r),
        );
    });
}
export function history(title: string, path: string, params: Query = {}, snapshot = false, before?: number): Page {
    return explore(async (api) => {
        const { data, next_before } = await api.get<{ data: Entry[]; next_before: number | null }>(path, {
            ...params,
            before,
        });
        const rows = records(api, title, data, snapshot ? path : undefined);
        if (next_before) rows.push(line('more', 'Anteriores →', history(title, path, params, snapshot, next_before)));
        return { title, rows, empty: 'Sin registros' };
    });
}
function trace(id: number, command?: number, setpoint?: number): Page {
    return explore(async (api) => {
        const result = await api.get<{
            operations: Entry[];
            setpoints: Entry[];
            next_before_command: number | null;
            next_before_setpoint: number | null;
        }>(`/lots/${id}/trace`, { before_command: command, before_setpoint: setpoint });
        const rows: Row[] = [];
        for (const [name, data] of [
            ['Operaciones · fecha física por día', result.operations],
            ['Consignas registradas', result.setpoints],
        ] as const) {
            rows.push(section(name), ...records(api, name, data).map((r) => ({ ...r, id: name + r.id })));
        }
        const { next_before_command: c, next_before_setpoint: s } = result;
        // IDs start at 1. An exhausted stream must not restart while the other still has pages.
        if (c && s) rows.push(line('more', 'Anteriores · operaciones y consignas →', trace(id, c, s)));
        if (c) rows.push(line('commands', 'Operaciones anteriores →', trace(id, c, 1)));
        if (s) rows.push(line('setpoints', 'Consignas anteriores →', trace(id, 1, s)));
        return {
            title: `Trazabilidad · lote #${id}`,
            rows,
            stats: [stat('Operaciones', result.operations.length), stat('Consignas', result.setpoints.length)],
        };
    });
}
export function lotHistory(id: number, intake: boolean): Page {
    const path = `/lots/${id}`;
    const items: [string, Target][] = [
        ['Trazabilidad · operaciones y consignas', trace(id)],
        ['Revisiones del lote', history('Lote', `${path}/revisions`, {}, true)],
        [
            'Porciones actuales y consumidas',
            explore(async (api) => ({
                title: 'Todas las porciones',
                rows: records(api, 'Porción', await api.cursor(`${path}/portions`, { include_consumed: true })),
            })),
        ],
        [
            'Lagunas · historial de correcciones',
            explore(async (api) => {
                const { revisions } = await api.get<{ revisions: Entry[] }>(`${path}/history-knowledge`);
                return { title: 'Historial de lagunas', rows: records(api, 'Lagunas', revisions) };
            }),
        ],
        ['Recorrido y revisiones de movimientos', { kind: 'route', id }],
    ];
    if (intake)
        items.push(
            ['Recepción vigente', documentPage('Recepción', `${path}/intake`)],
            ['Revisiones de recepción', history('Recepción', `${path}/intake/revisions`, {}, true)],
        );
    return menu(`Historial del lote #${id}`, items);
}

export function instant(label: string, initial = '', optional = false, allowDay = false): Field {
    const f = text(`${label} · AAAA-MM-DD HH:MM UTC${optional ? ' (opcional)' : ''}`, initial, 40);
    f.optional = optional;
    f.validate = (v) => {
        const day = v.slice(0, 10);
        if (
            !/^\d{4}-\d\d-\d\d$/.test(day) ||
            !Number.isFinite(Date.parse(day)) ||
            new Date(day).toISOString().slice(0, 10) !== day
        )
            throw Error('Fecha no válida.');
        if (allowDay && v === day) return;
        const iso = v.replace(' ', 'T').replace(/^(.*T\d\d:\d\d)(?=Z|[+-]|$)/, '$1:00');
        if (!/^\d{4}-\d\d-\d\dT(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d{1,6})?(?:Z|[+-]\d\d:\d\d)?$/.test(iso))
            throw Error('Usa AAAA-MM-DD HH:MM en UTC o ISO con zona.');
        f.value = /(Z|[+-]\d\d:\d\d)$/.test(iso) ? iso : iso + 'Z';
        if (!Number.isFinite(Date.parse(f.value))) throw Error('Hora o zona no válida.');
    };
    return f;
}
export function runPage(id: number): Page {
    return explore(async (api) => {
        type Stream = {
            lot_id: number;
            metric: string;
            rule: { minimum: string; maximum: string; duration_microseconds: number };
            intervals: Entry[];
        };
        const { content, ...run } = await api.get<
            Entry & {
                content: { context: { streams: Record<string, Stream>; references: unknown[] }; episodes: Entry[] };
            }
        >(`/deviation-runs/${id}`);
        const { streams, ...context } = content.context;
        const rows = [
            line('run', `Evaluación #${id} · ${run.policy_version}`, inspect('Evaluación', run), details(api, run)),
            line('context', 'Contexto y referencias', inspect('Contexto', context), details(api, context)),
            section(`Episodios · ${content.episodes.length}`),
            ...records(api, 'Episodio', content.episodes),
            section('Series por lote y regla'),
        ];
        for (const [scope, stream] of Object.entries(streams)) {
            const { rule } = stream;
            const label = `Lote #${stream.lot_id} · ${value(api, 'metric', stream.metric)} · ${rule.minimum}–${rule.maximum} · ${hours(rule.duration_microseconds)}`;
            rows.push(
                line(`stream:${scope}`, label, inspect(label, stream), [
                    { label: 'Serie', text: scope },
                    ...details(api, rule),
                    { label: 'Intervalos', text: String(stream.intervals.length) },
                ]),
            );
        }
        return {
            title: `Evaluación #${id} · ${api.chamber(Number(run.chamber_id))}`,
            rows,
            stats: [
                stat('Series', Object.keys(streams).length),
                stat('Referencias', context.references.length),
                stat('Episodios', content.episodes.length),
            ],
        };
    });
}
export function runs(id: number, before?: number): Page {
    return explore(async (api) => {
        const { data, processing, next_before } = await api.get<{
            data: (Entry & { id: number })[];
            processing: Entry | null;
            next_before: number | null;
        }>(`/chambers/${id}/deviation-runs`, { before });
        const status = processing?.last_error
            ? 'Error de procesamiento'
            : processing?.pending_input_changes
              ? 'Cambios pendientes'
              : processing
                ? 'Procesamiento'
                : 'Sin estado de procesamiento';
        const rows = [
            {
                ...line('processing', status, inspect('Procesamiento', processing), details(api, processing ?? {})),
                warn: !!processing?.last_error,
            },
            ...data.map((r) => line(String(r.id), summary(api, r), runPage(r.id), details(api, r))),
        ];
        if (next_before) rows.push(line('more', 'Anteriores →', runs(id, next_before)));
        return {
            title: `Archivo de evaluaciones v1 · ${api.chamber(id)}`,
            rows,
            keys: [
                key(
                    'i',
                    'Abrir por ID',
                    query('Evaluación', () => {
                        const run = positive('ID de evaluación');
                        return { fields: [run], page: () => runPage(Number(run.value)) };
                    }),
                ),
            ],
        };
    });
}
export function chamberHistory(id: number): Page {
    const path = `/chambers/${id}`;
    return menu(`Historial · ubicación #${id}`, [
        ['Ficha de la ubicación', documentPage(`Ubicación #${id}`, path)],
        ['Consignas manuales y finalizaciones', history('Intervenciones manuales', `${path}/manual-setpoints`)],
        ['Archivo de evaluaciones v1', runs(id)],
        [
            'Plan por fecha o instante',
            query('Plan histórico', () => {
                const at = instant('Día de Madrid o instante', '', false, true);
                return {
                    fields: [at],
                    page: () =>
                        documentPage(
                            `Plan · ${at.value}`,
                            `${path}/plan`,
                            at.value.length === 10 ? { on: at.value } : { at: at.value },
                        ),
                };
            }),
        ],
        [
            'Sensores en un instante',
            query('Asignaciones históricas', () => {
                const at = instant('Instante'),
                    archived = select('Incluir archivados', { yes: 'Sí', no: 'No' }, 'yes');
                return {
                    fields: [at, archived],
                    page: () =>
                        explore(async (api) => ({
                            title: `Sensores · ${at.value}`,
                            rows: records(
                                api,
                                'Asignación',
                                await api.cursor(`${path}/sensors`, {
                                    at: at.value,
                                    include_archived: archived.value === 'yes',
                                }),
                            ),
                        })),
                };
            }),
        ],
        ['Cambios de catálogo', history('Cambios de ubicación', `${path}/changes`)],
    ]);
}
