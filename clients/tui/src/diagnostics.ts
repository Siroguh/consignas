import type { Api } from './api';
import { details, documentPage, explore, history, hours, inspect, instant, menu, records } from './history';
import { decimal, query } from './operations';
import { key, line, section, stamp, stat, type Page, type Sensor, type Sheet } from './views';

type Source = { id: number; name: string; archived_at: string | null };
export function sources(): Page {
    return explore(async (api) => {
        const data = await api.pages<Source>('/sources', { include_archived: true });
        return {
            title: 'Fuentes de captura',
            rows: data.map((s) => {
                const path = `/sources/${s.id}`;
                return line(
                    String(s.id),
                    `${s.name}${s.archived_at ? ' · Archivada' : ''}`,
                    menu(s.name, [
                        ['Ficha de la fuente', documentPage(s.name, path)],
                        [
                            'Ventanas por sensor y último evento',
                            explore(async (api) => {
                                const { status } = await api.get<{
                                    status: {
                                        five_minute_sensors: Record<string, unknown>[];
                                        last_capture_event: unknown;
                                    };
                                }>(`${path}/processing`);
                                return {
                                    title: `Procesamiento · ${s.name}`,
                                    rows: [
                                        line(
                                            'event',
                                            status.last_capture_event
                                                ? 'Último evento de captura'
                                                : 'Sin eventos de captura',
                                            inspect('Evento', status.last_capture_event),
                                        ),
                                        section('Ventanas de cinco minutos'),
                                        ...records(api, 'Sensor', status.five_minute_sensors),
                                    ],
                                };
                            }),
                        ],
                        [
                            'Sensores de esta fuente',
                            explore(async (api) => {
                                const sensors = await api.pages<Sensor & { archived_at: string | null }>('/sensors', {
                                    source_id: s.id,
                                    include_archived: true,
                                });
                                return {
                                    title: s.name,
                                    rows: sensors.map((sensor) =>
                                        line(
                                            String(sensor.id),
                                            sensor.name + (sensor.archived_at ? ' · Archivado' : ''),
                                            sensorHistory(sensor),
                                            details(api, sensor),
                                        ),
                                    ),
                                };
                            }),
                        ],
                    ]),
                    details(api, s),
                );
            }),
        };
    });
}
export function sensorHistory(sensor: Sensor): Page {
    const path = `/sensors/${sensor.id}`;
    return menu(sensor.name, [
        ['Histórico de mediciones', { kind: 'windows', sensor }],
        ['Ficha del sensor', documentPage(sensor.name, path)],
        [
            'Procesamiento · ventanas y estadísticas',
            explore(async (api) => {
                const { status } = await api.get<{ status: Record<string, unknown> }>(`${path}/processing`);
                return {
                    title: `Procesamiento · ${sensor.name}`,
                    rows: details(api, status).map((d, i) => ({ ...d, id: String(i) })),
                };
            }),
        ],
        ['Revisiones de asignación', history('Asignaciones', `${path}/mappings`, {}, true)],
        ['Cambios de catálogo', history('Cambios del sensor', `${path}/changes`)],
        ['Fuentes de captura', sources()],
    ]);
}
type Interval = {
    from: string;
    to: string;
    state: string;
    reason: string | null;
    numeric_value: string | null;
    unit: string | null;
};
type Coverage = { covered_microseconds: number; missing_microseconds: number; intervals: Interval[] };
type Evaluation = {
    coverage: Coverage;
    intervals: { coverage_interval: number; state: string }[];
    episodes: { from: string; to: string; threshold_at: string; measured_microseconds: number }[];
    uncertain: { from: string; to: string; unknown_microseconds: number }[];
    measured_outside_microseconds: number;
    unknown_microseconds: number;
    within_range_microseconds: number;
};
const states: Record<string, string> = {
    covered: 'Cubierto',
    missing: 'Sin cobertura',
    unknown: 'Sin datos suficientes',
    measured_outside: 'Fuera medido',
    within_range: 'En rango',
};
function report(api: Api, sensor: Sensor, coverage: Coverage, evaluation?: Evaluation): Sheet {
    const title = `${evaluation ? 'Desviaciones' : 'Cobertura física'} · ${sensor.name}`;
    const rows = [line('policy', 'Periodo, política y resultado completo', inspect(title, evaluation ?? coverage))];
    if (evaluation) {
        rows.push(section(`Episodios · ${evaluation.episodes.length}`));
        for (const [i, e] of evaluation.episodes.entries())
            rows.push({
                ...line(
                    `episode:${i}`,
                    `${stamp(e.from)} – ${stamp(e.to)} · ${hours(e.measured_microseconds)} fuera · Umbral ${stamp(e.threshold_at)}`,
                    inspect('Episodio', e),
                    details(api, e),
                ),
                warn: true,
            });
        for (const [i, e] of evaluation.uncertain.entries())
            rows.push(
                line(
                    `uncertain:${i}`,
                    `Posible · ${stamp(e.from)} – ${stamp(e.to)} · ${hours(e.unknown_microseconds)} sin datos`,
                    inspect('Exposición incierta', e),
                ),
            );
    }
    rows.push(section('Intervalos · evidencia física'));
    const classes = new Map(evaluation?.intervals.map((i) => [i.coverage_interval, i.state]));
    for (const [i, v] of coverage.intervals.entries()) {
        const state = classes.get(i) ?? v.state;
        const data = { ...v, classification: state };
        const reading = v.numeric_value == null ? '—' : `${v.numeric_value} ${v.unit ?? ''}`;
        rows.push({
            ...line(
                `interval:${i}`,
                `${stamp(v.from)} – ${stamp(v.to)} · ${states[state] ?? state} · ${reading}`,
                inspect('Intervalo', data),
                details(api, data),
            ),
            warn: state !== 'covered' && state !== 'within_range',
        });
    }
    return {
        title,
        rows,
        stats: evaluation
            ? [
                  stat('En rango', hours(evaluation.within_range_microseconds)),
                  stat('Fuera medido', hours(evaluation.measured_outside_microseconds), { tone: 'danger' }),
                  stat('Desconocido', hours(evaluation.unknown_microseconds), { tone: 'temperature' }),
                  stat('Con umbral', evaluation.episodes.length),
              ]
            : [
                  stat('Cubierto', hours(coverage.covered_microseconds)),
                  stat('Sin cobertura', hours(coverage.missing_microseconds), { tone: 'temperature' }),
              ],
    };
}
export function analysisKeys(sensor: Sensor, start: number, end: number) {
    const range = (mode: 'windows' | 'coverage' | 'deviations') =>
        query(`Periodo · ${sensor.name}`, () => {
            const from = instant('Desde', new Date(start).toISOString()),
                to = instant('Hasta', new Date(end).toISOString());
            const humidity = sensor.metric === 'humidity';
            const bound = (name: string) =>
                decimal(`${name} ${humidity ? '%' : '°C'}`, '', humidity ? 0 : undefined, humidity ? 100 : undefined);
            const min = bound('Mínimo'),
                max = bound('Máximo'),
                duration = decimal('Duración en horas · vacío: predeterminada', '', Number.MIN_VALUE);
            duration.optional = true;
            return {
                fields: mode === 'deviations' ? [from, to, min, max, duration] : [from, to],
                page: () => {
                    const a = Date.parse(from.value),
                        b = Date.parse(to.value);
                    if (b <= a || b > Date.now() || b - a > 31 * 86400000)
                        throw Error('Elige un periodo pasado de hasta 31 días.');
                    if (mode === 'windows') return { kind: 'windows', sensor, until: b, hours: (b - a) / 3600000 };
                    if (mode === 'deviations' && Number(min.value) > Number(max.value))
                        throw Error('Revisa los límites y la duración positiva.');
                    const params = { from: from.value, to: to.value };
                    return explore(async (api) => {
                        if (mode === 'coverage')
                            return report(api, sensor, await api.get(`/sensors/${sensor.id}/coverage`, params));
                        const result = await api.get<Evaluation>(`/sensors/${sensor.id}/deviations`, {
                            ...params,
                            minimum: min.value,
                            maximum: max.value,
                            duration_hours: duration.value || undefined,
                        });
                        return report(api, sensor, result.coverage, result);
                    });
                },
            };
        });
    return [
        key('t', 'Elegir periodo', range('windows')),
        key('c', 'Cobertura física', range('coverage')),
        key(
            'g',
            'Huecos y muestras inválidas · 24 h',
            documentPage('Calidad de captura', `/sensors/${sensor.id}/quality`),
        ),
        key('a', 'Analizar desviaciones', range('deviations')),
        key('y', 'Diagnóstico e historial', sensorHistory(sensor)),
    ];
}
