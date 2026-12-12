import { useEffect, useMemo, useState } from 'react';
import { Area, CartesianGrid, ComposedChart, Line, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { Droplets, LoaderCircle, Thermometer } from 'lucide-react';
import {
    type Chamber,
    type Lot,
    type Sensor,
    type Store,
    TODAY,
    addDays,
    daysBetween,
    dateLabel,
    madridDate,
    madridMidnight,
    number,
    route,
    stageFor,
    timeLabel,
} from './model';
import { Segments, Select, control } from './ui';

export type Sample = {
    id: number;
    from: string;
    to: string;
    observedAt: string | null;
    value: number | null;
    minimum: number | null;
    maximum: number | null;
};

function attribution(lot: Lot, sensor: Sensor, chamber: string) {
    const { portions, stays } = route(lot);
    const locations = [...stays, ...portions.map((p) => ({ ...p, until: addDays(TODAY, 1) }))]
        .filter((p) => p.chamber === chamber)
        .map((p) => [Date.parse(madridMidnight(p.since)), Date.parse(madridMidnight(p.until))]);

    const gaps =
        lot.facts?.gaps.map((g) => [Date.parse(madridMidnight(g.from)), Date.parse(madridMidnight(g.to))]) ?? [];
    return (start: number, end: number) =>
        locations.some(([a, b]) => a <= start && b >= end) &&
        sensor.chamber === chamber &&
        !gaps.some(([a, b]) => a < end && b > start);
}

export function attributed(lot: Lot, sensor: Sensor, chamber: string, from: string, to: string) {
    return attribution(lot, sensor, chamber)(Date.parse(from), Date.parse(to));
}

const windowMs = 5 * 60_000;

export function chartWindows(
    samples: Sample[],
    lot: Lot | undefined,
    sensor: Sensor,
    chamber: Chamber,
    from: string,
    to: string,
) {
    const accepts = lot ? attribution(lot, sensor, chamber.id) : () => sensor.chamber === chamber.id;
    const start = Date.parse(from),
        end = Date.parse(to);
    const planStart = chamber.planSince ? Date.parse(chamber.planSince) : Infinity;
    const windows = new Map<number, Sample>();
    for (const sample of samples) {
        const time = Date.parse(sample.from);
        if (Date.parse(sample.to) === time + windowMs) windows.set(time, sample);
    }
    const data = [];
    let latest: Sample | undefined;
    for (let time = Math.ceil(start / windowMs) * windowMs; time + windowMs <= end; time += windowMs) {
        const known = accepts(time, time + windowMs);
        const sample = known ? windows.get(time) : undefined;
        if (sample?.value != null) latest = sample;
        const stage =
            lot && known && time >= planStart
                ? stageFor(chamber, daysBetween(lot.date, madridDate(new Date(time))) + 1)
                : null;
        const range =
            stage && stage.index >= 0
                ? sensor.metric === 'temperature'
                    ? [stage.tMin, stage.tMax]
                    : [stage.hMin, stage.hMax]
                : null;
        data.push({
            time,
            value: sample?.value ?? null,
            range,
            target: range && range[0] === range[1] ? range[0] : null,
        });
    }
    return { data, latest };
}

export function RealHistoryChart({ lot, store }: { lot: Lot; store: Store }) {
    const known = route(lot);
    const cameraIds = [...new Set([...known.portions, ...known.stays].map((p) => p.chamber))].filter(
        (id) => id !== 'finished',
    );
    const [chamberChoice, setChamber] = useState(cameraIds[0] ?? '102');
    const chamberId = cameraIds.includes(chamberChoice) ? chamberChoice : cameraIds[0];
    const [period, setPeriod] = useState('week');
    const chamber = store.chambers.find((c) => c.id === chamberId);
    if (!chamber) return <p className="text-xs text-zinc-500">Sin estancias</p>;
    const visits = [...known.stays, ...known.portions.map((p) => ({ ...p, until: addDays(TODAY, 1) }))].filter(
        (p) => p.chamber === chamber.id,
    );
    const end = Math.min(
        Date.parse(store.source!.fetchedAt),
        Math.max(...visits.map((p) => Date.parse(madridMidnight(p.until)))),
    );
    const start = Math.min(...visits.map((p) => Date.parse(madridMidnight(p.since))));
    const from = new Date(period === 'week' ? Math.max(start, end - 7 * 86400000) : start).toISOString();
    return (
        <div>
            <div className="flex flex-wrap items-center justify-between gap-2">
                <Select
                    label="Cámara de lecturas"
                    value={chamberId}
                    onChange={setChamber}
                    options={cameraIds.map((id) => ({
                        value: id,
                        label: `${id} ${store.chambers.find((c) => c.id === id)?.name}`,
                    }))}
                />
                <Segments
                    label="Periodo del gráfico"
                    value={period}
                    onChange={setPeriod}
                    options={[
                        { value: 'week', label: '7 días' },
                        { value: 'all', label: 'Todo' },
                    ]}
                />
            </div>
            <MetricPair chamber={chamber} lot={lot} from={from} to={new Date(end).toISOString()} />
        </div>
    );
}

export function ChamberHistory({ chamber, fetchedAt }: { chamber: Chamber; fetchedAt: string }) {
    const today = madridDate(fetchedAt);
    const [day, setDay] = useState(today);
    const [days, setDays] = useState('7');
    const end = day || today;
    return (
        <div>
            <div className="flex flex-wrap items-center justify-between gap-2">
                <Segments
                    label="Periodo del gráfico"
                    value={days}
                    onChange={setDays}
                    options={[
                        { value: '1', label: '1 día' },
                        { value: '7', label: '7 días' },
                        { value: '30', label: '30 días' },
                    ]}
                />
                <label className="flex items-center gap-2 text-xs text-zinc-500">
                    Hasta
                    <input
                        className={control}
                        type="date"
                        value={day}
                        max={today}
                        onChange={(e) => {
                            if (e.target.value <= today) setDay(e.target.value);
                        }}
                    />
                </label>
            </div>
            <MetricPair
                chamber={chamber}
                from={madridMidnight(addDays(end, 1 - Number(days)))}
                to={end === today ? fetchedAt : madridMidnight(addDays(end, 1))}
            />
        </div>
    );
}

type ChartProps = { lot?: Lot; chamber: Chamber; from: string; to: string };
function MetricPair(props: ChartProps) {
    return (
        <div className="mt-4 grid gap-5 sm:grid-cols-2">
            {(['temperature', 'humidity'] as const).map((metric) => (
                <RealMetricChart
                    key={`${props.chamber.id}-${metric}`}
                    {...props}
                    metric={metric}
                    sensors={(props.chamber.sensors ?? []).filter((s) => s.metric === metric)}
                />
            ))}
        </div>
    );
}

function RealMetricChart({
    lot,
    chamber,
    metric,
    from,
    to,
    sensors,
}: ChartProps & { metric: Sensor['metric']; sensors: Sensor[] }) {
    const [sensorId, setSensor] = useState(sensors[0]?.id ?? '');
    const sensor = sensors.find((s) => s.id === sensorId);
    const [samples, setSamples] = useState<Sample[] | null>(null);
    const [error, setError] = useState('');
    const temp = metric === 'temperature';
    useEffect(() => {
        setSamples(null);
        setError('');
        if (!sensor || from >= to) {
            setSamples([]);
            return;
        }
        const controller = new AbortController();
        fetch(`/prototype-api/readings?${new URLSearchParams({ sensor: sensor.id, from, to })}`, {
            signal: controller.signal,
        })
            .then(async (response) => {
                const body = await response.json();
                if (!response.ok) throw new Error(body.error ?? 'No se pudieron leer las mediciones.');
                return body.data as Sample[];
            })
            .then((data) => {
                if (!controller.signal.aborted) setSamples(data);
            })
            .catch((error) => {
                if (!controller.signal.aborted) {
                    setError(error.message);
                    setSamples([]);
                }
            });
        return () => controller.abort();
    }, [sensor?.id, from, to]);
    const { data, latest } = useMemo(
        () =>
            samples && sensor ? chartWindows(samples, lot, sensor, chamber, from, to) : { data: [], latest: undefined },
        [samples, sensor, lot, chamber, from, to],
    );
    return (
        <div className="min-w-0 [&_p]:text-[11px]">
            <div className="mb-2 flex items-center justify-between text-xs text-zinc-600 [&>span]:flex [&>span]:items-center [&>span]:gap-1.5 [&_strong]:text-lg [&_strong]:font-semibold [&_strong]:text-zinc-950">
                <span>
                    {temp ? <Thermometer size={14} /> : <Droplets size={14} />}
                    {temp ? 'Temperatura' : 'Humedad'}
                </span>
                <strong>
                    {number(latest?.value)}
                    <span>{temp ? ' °C' : ' %'}</span>
                </strong>
            </div>
            {sensors.length > 1 && (
                <Select
                    label={`Sensor de ${temp ? 'temperatura' : 'humedad'}`}
                    value={sensorId}
                    onChange={setSensor}
                    options={sensors.map((s) => ({ value: s.id, label: s.name }))}
                />
            )}
            {!samples ? (
                <div className="flex h-40 items-center justify-center gap-2 rounded-md bg-zinc-50 text-xs text-zinc-500">
                    <LoaderCircle size={18} className="animate-spin" />
                    Cargando…
                </div>
            ) : error ? (
                <div
                    className="flex h-40 items-center justify-center gap-2 rounded-md bg-zinc-50 text-xs text-zinc-500"
                    role="alert"
                >
                    {error}
                </div>
            ) : !latest ? (
                <div className="flex h-40 items-center justify-center gap-2 rounded-md bg-zinc-50 text-xs text-zinc-500">
                    {!sensor ? 'Sin sensor' : 'Sin lecturas'}
                </div>
            ) : (
                <div
                    className="h-40 min-w-0"
                    role="img"
                    aria-label={`${temp ? 'Temperatura' : 'Humedad'} ${lot ? `del lote ${lot.code}` : ''} en cámara ${chamber.id}. Última lectura: ${number(latest.value)} ${temp ? 'grados' : 'por ciento'}.`}
                >
                    <ResponsiveContainer width="100%" height="100%" minWidth={0}>
                        <ComposedChart
                            data={data}
                            margin={{ top: 8, right: 12, bottom: 0, left: -26 }}
                            accessibilityLayer
                        >
                            <CartesianGrid stroke="#e4e4e7" strokeDasharray="3 4" vertical={false} />
                            <XAxis
                                dataKey="time"
                                type="number"
                                domain={[Date.parse(from), Date.parse(to)]}
                                tickFormatter={(value) =>
                                    Date.parse(to) - Date.parse(from) <= 86400000
                                        ? timeLabel(new Date(value).toISOString())
                                        : dateLabel(madridDate(new Date(value)))
                                }
                                minTickGap={45}
                                axisLine={false}
                                tickLine={false}
                                tick={{ fontSize: 10, fill: '#71717a' }}
                                height={24}
                            />
                            <YAxis
                                axisLine={false}
                                tickLine={false}
                                tick={{ fontSize: 10, fill: '#71717a' }}
                                domain={['auto', 'auto']}
                                tickFormatter={number}
                                tickCount={4}
                            />
                            <Tooltip
                                labelFormatter={(value) =>
                                    new Date(Number(value)).toLocaleString('es-ES', {
                                        timeZone: 'Europe/Madrid',
                                        day: 'numeric',
                                        month: 'short',
                                        hour: '2-digit',
                                        minute: '2-digit',
                                    })
                                }
                                formatter={(value, name) => [
                                    Array.isArray(value) ? [...new Set(value)].join('–') : number(Number(value)),
                                    name === 'value' ? `5 min ${temp ? '°C' : '% HR'}` : 'Rango del plan',
                                ]}
                            />
                            <Area
                                dataKey="range"
                                type="stepAfter"
                                fill={temp ? '#2563eb' : '#0891b2'}
                                fillOpacity={0.11}
                                stroke="none"
                                isAnimationActive={false}
                                connectNulls={false}
                            />
                            <Line
                                dataKey="target"
                                type="stepAfter"
                                tooltipType="none"
                                stroke="#71717a"
                                strokeDasharray="4 3"
                                strokeWidth={1}
                                dot={false}
                                isAnimationActive={false}
                                connectNulls={false}
                            />
                            <Line
                                dataKey="value"
                                type="linear"
                                stroke={temp ? '#2563eb' : '#0891b2'}
                                strokeWidth={1.6}
                                dot={false}
                                isAnimationActive={false}
                                connectNulls={false}
                            />
                        </ComposedChart>
                    </ResponsiveContainer>
                </div>
            )}
            {latest && (
                <p className="text-xs text-zinc-500 text-right">
                    {new Date(latest.to).toLocaleString('es-ES', {
                        timeZone: 'Europe/Madrid',
                        day: 'numeric',
                        month: 'short',
                        hour: '2-digit',
                        minute: '2-digit',
                    })}
                </p>
            )}
        </div>
    );
}
