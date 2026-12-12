import { useState, type FormEvent } from 'react';
import { ArrowRight, Check, Plus, SlidersHorizontal, X } from 'lucide-react';
import {
    type Chamber,
    type Store,
    type Stage,
    type LogEvent,
    NOW,
    uid,
    occupants,
    stageFor,
    age,
    dateLabel,
    number,
    rangeLabel,
    timeLabel,
} from './model';
import { control, Button, ErrorMessage, Field, Segments } from './ui';
import { ChamberHistory } from './real-charts';
import { HistoryEvent, historyEvents } from './Events';
import type { Update } from './App';

export function ChamberView({
    store,
    chamberId,

    update,
    goLot,
}: {
    store: Store;
    chamberId: string;

    update: Update;
    goLot: (id: string) => void;
}) {
    const chamber = store.chambers.find((c) => c.id === chamberId)!;
    const present = occupants(store, chamberId);
    const reference = present.find((p) => p.lot.id === chamber.referenceLot)?.lot ?? present[0]?.lot;
    const stage = stageFor(chamber, reference ? age(reference) : 1);
    const applied = chamber.manual ?? stage;
    const [panel, setPanel] = useState('lots');
    const events = historyEvents(store.events, chamber.id);
    return (
        <article className="min-w-0 space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-lg font-semibold">
                    {chamber.id} {chamber.name}
                </h2>
                <div className="flex gap-2">
                    {chamber.stages.length > 0 && (
                        <Button variant="secondary" onClick={() => setPanel(panel === 'manual' ? 'lots' : 'manual')}>
                            Consigna
                        </Button>
                    )}
                    <Button onClick={() => setPanel(panel === 'reading' ? 'lots' : 'reading')}>Nueva lectura</Button>
                </div>
            </div>
            <table className="w-full text-right text-xs sm:text-sm [&_th]:font-medium [&_th]:text-zinc-500 [&_tr>*]:py-2 [&_tr>*:first-child]:text-left">
                <thead>
                    <tr>
                        <th />
                        <th>Medido</th>
                        <th>Plan</th>
                        {chamber.manual && <th>Manual</th>}
                        <th>Lectura</th>
                    </tr>
                </thead>
                <tbody>
                    {(['temperature', 'humidity'] as const).map((metric) => {
                        const temp = metric === 'temperature';
                        const value = chamber[metric];
                        const min = temp ? stage.tMin : stage.hMin,
                            max = temp ? stage.tMax : stage.hMax;
                        const at = temp ? chamber.temperatureAt : chamber.humidityAt;
                        return (
                            <tr key={metric}>
                                <td>{temp ? 'Temperatura' : 'Humedad'}</td>
                                <td
                                    className={
                                        reference && (value < min || value > max)
                                            ? 'font-semibold text-amber-700'
                                            : 'font-semibold'
                                    }
                                >
                                    {number(value)} {temp ? '°C' : '%'}
                                </td>
                                <td>{reference && stage.index >= 0 ? rangeLabel(min, max) : '—'}</td>
                                {chamber.manual && (
                                    <td>
                                        {temp
                                            ? rangeLabel(applied.tMin, applied.tMax)
                                            : rangeLabel(applied.hMin, applied.hMax)}
                                    </td>
                                )}
                                <td className="text-xs text-zinc-500">
                                    {at ? `${dateLabel(at)} ${timeLabel(at)}` : '—'}
                                </td>
                            </tr>
                        );
                    })}
                </tbody>
            </table>
            <Segments
                label="Detalle de cámara"
                value={['manual', 'reading'].includes(panel) ? '' : panel}
                onChange={setPanel}
                options={[
                    { value: 'lots', label: 'Lotes' },
                    { value: 'plan', label: 'Plan' },
                    { value: 'history', label: 'Histórico' },
                    { value: 'events', label: 'Registro' },
                ]}
            />
            {panel === 'lots' && (
                <div className="divide-y divide-zinc-100">
                    {present.map(({ lot, quantity }) => {
                        const natural = stageFor(chamber, age(lot));
                        return (
                            <button
                                key={lot.id}
                                onClick={() => goLot(lot.id)}
                                className="flex w-full flex-wrap items-center gap-x-5 gap-y-1 py-3 text-left hover:bg-zinc-50"
                            >
                                <span className="font-mono font-medium text-blue-600">{lot.code}</span>
                                <span>{number(quantity)} piezas</span>
                                <span>Día {age(lot)}</span>
                                {natural.index >= 0 && (
                                    <span className="text-zinc-500">
                                        {rangeLabel(natural.tMin, natural.tMax)} °C &nbsp;{' '}
                                        {rangeLabel(natural.hMin, natural.hMax)} %
                                    </span>
                                )}
                                {lot === reference && <span className="ml-auto text-xs text-zinc-500">Referencia</span>}
                            </button>
                        );
                    })}
                    {!present.length && <p>Sin lotes</p>}
                </div>
            )}
            {panel === 'reading' && (
                <>
                    <ReadingForm store={store} chamber={chamber} update={update} />
                    {chamber.sensors?.map((sensor) => (
                        <p key={sensor.id} className="text-xs text-zinc-500">
                            {sensor.name} {number(sensor.value)} {sensor.metric === 'temperature' ? '°C' : '%'}
                        </p>
                    ))}
                </>
            )}
            {panel === 'manual' && <ManualForm store={store} chamber={chamber} update={update} />}
            {panel === 'plan' &&
                (chamber.stages.length ? (
                    <PlanForm
                        store={store}
                        chamber={chamber}
                        update={update}
                        activeStage={reference ? stage.index : -1}
                    />
                ) : (
                    <p>Sin plan</p>
                ))}
            {panel === 'history' && <ChamberHistory chamber={chamber} fetchedAt={store.source!.fetchedAt} />}
            {panel === 'events' && (
                <div className="divide-y divide-zinc-100">
                    {events.map((event) => (
                        <HistoryEvent key={event.id} event={event} />
                    ))}
                    {!events.length && <p>Sin registros</p>}
                </div>
            )}
        </article>
    );
}

function ReadingForm({ store, chamber, update }: { store: Store; chamber: Chamber; update: Update }) {
    const [temperature, setTemperature] = useState('');
    const [humidity, setHumidity] = useState('');
    const [date, setDate] = useState(NOW);
    const [error, setError] = useState('');
    const affected = date ? occupants(store, chamber.id, date.slice(0, 10)) : [];
    function submit(e: FormEvent) {
        e.preventDefault();
        setError('');
        if (date > NOW) {
            setError('Fecha futura.');
            return;
        }
        const temp = Number(temperature),
            hum = Number(humidity);
        const lots = affected.map((p) => p.lot.id);
        const event: LogEvent = {
            id: uid(),
            kind: 'reading',
            date,
            chamber: chamber.id,
            lots,
            title: 'Lectura registrada',
            detail: `${number(temp)} °C · ${number(hum)} % HR. Atribuida a ${lots.length} lotes presentes. Registrada el ${dateLabel(NOW)} a las ${NOW.slice(11)}.`,
        };
        update(
            (s) => ({
                ...s,
                chambers: s.chambers.map((c) =>
                    c.id === chamber.id && date === NOW ? { ...c, temperature: temp, humidity: hum } : c,
                ),
                readings: [
                    ...s.readings,
                    { id: uid(), chamber: chamber.id, date, temperature: temp, humidity: hum, lots },
                ],
                events: [event, ...s.events],
            }),
            'Lectura registrada y vinculada a los lotes presentes.',
        );
        setTemperature('');
        setHumidity('');
    }
    return (
        <form className="border-t border-zinc-200 pt-4 [&_h3]:mb-3 [&_h3]:font-semibold" onSubmit={submit}>
            <h3>Nueva lectura</h3>
            <div className="grid gap-3 grid-cols-2 max-sm:[&>label:last-child]:col-span-2 sm:grid-cols-[1fr_1fr_1.6fr]">
                <Field label="Temperatura · °C">
                    <input
                        className={control}
                        type="number"
                        step="0.1"
                        min="-40"
                        max="80"
                        value={temperature}
                        required
                        onChange={(e) => setTemperature(e.target.value)}
                    />
                </Field>
                <Field label="Humedad · %">
                    <input
                        className={control}
                        type="number"
                        step="0.1"
                        min="0"
                        max="100"
                        value={humidity}
                        required
                        onChange={(e) => setHumidity(e.target.value)}
                    />
                </Field>
                <Field label="Fecha y hora">
                    <input
                        className={control}
                        type="datetime-local"
                        max={NOW}
                        value={date}
                        required
                        onChange={(e) => setDate(e.target.value)}
                    />
                </Field>
            </div>
            <ErrorMessage>{error}</ErrorMessage>
            <div className="mt-3 flex flex-wrap items-center justify-end gap-2 [&>p]:mr-auto">
                <p className="text-xs text-zinc-500">
                    {affected.length ? affected.map((a) => a.lot.code).join(' · ') : 'Sin lotes'}
                </p>
                <Button variant="secondary" type="submit">
                    <Check size={14} />
                    Registrar
                </Button>
            </div>
        </form>
    );
}

function ManualForm({ store, chamber, update }: { store: Store; chamber: Chamber; update: Update }) {
    const lots = occupants(store, chamber.id);
    const reference = lots.find((p) => p.lot.id === chamber.referenceLot)?.lot ?? lots[0]?.lot;
    const natural = stageFor(chamber, reference ? age(reference) : 1);
    const [values, setValues] = useState({
        tMin: chamber.manual?.tMin ?? natural.tMin,
        tMax: chamber.manual?.tMax ?? natural.tMax,
        hMin: chamber.manual?.hMin ?? natural.hMin,
        hMax: chamber.manual?.hMax ?? natural.hMax,
    });
    const [reason, setReason] = useState('');
    const [error, setError] = useState('');
    function submit(e: FormEvent) {
        e.preventDefault();
        setError('');
        if (values.tMin > values.tMax || values.hMin > values.hMax) {
            setError('El mínimo no puede superar al máximo.');
            return;
        }
        const lots = occupants(store, chamber.id).map((p) => p.lot.id);
        const manual = { ...values, reason, since: NOW };
        const event: LogEvent = {
            id: uid(),
            kind: 'manual',
            date: NOW,
            lots,
            chamber: chamber.id,
            title: 'Consigna manual aplicada',
            detail: `${values.tMin}–${values.tMax} °C · ${values.hMin}–${values.hMax} % HR. Plan natural de referencia: ${natural.tMin}–${natural.tMax} °C · ${natural.hMin}–${natural.hMax} %. Motivo: ${reason}`,
        };
        update(
            (s) => ({
                ...s,
                chambers: s.chambers.map((c) => (c.id === chamber.id ? { ...c, manual } : c)),
                events: [event, ...s.events],
            }),
            'Consigna manual registrada en la cámara y sus lotes.',
        );
        setReason('');
    }
    function restore() {
        update(
            (s) => ({
                ...s,
                chambers: s.chambers.map((c) => (c.id === chamber.id ? { ...c, manual: undefined } : c)),
                events: [
                    {
                        id: uid(),
                        kind: 'manual',
                        date: NOW,
                        lots: occupants(s, chamber.id).map((p) => p.lot.id),
                        chamber: chamber.id,
                        title: 'Consigna manual retirada',
                        detail: `Se retoma el plan: ${natural.tMin}–${natural.tMax} °C · ${natural.hMin}–${natural.hMax} % HR.`,
                        resolved: true,
                    },
                    ...s.events,
                ],
            }),
            'Consignas del plan restablecidas.',
        );
    }
    return (
        <form
            onSubmit={submit}
            className="space-y-3 border-t border-zinc-200 pt-4 [&_h3]:flex [&_h3]:items-center [&_h3]:gap-2 [&_h3]:font-semibold"
        >
            <div className="flex items-center justify-between gap-3">
                <h3>
                    <SlidersHorizontal size={16} />
                    Consigna manual
                </h3>
                {chamber.manual && (
                    <button
                        type="button"
                        className="inline-flex items-center gap-1 text-xs font-medium text-blue-600 hover:underline"
                        onClick={restore}
                    >
                        Volver al plan
                        <ArrowRight size={13} />
                    </button>
                )}
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
                <RangeFields
                    label="Temperatura · °C"
                    min={values.tMin}
                    max={values.tMax}
                    onMin={(v) => setValues({ ...values, tMin: v })}
                    onMax={(v) => setValues({ ...values, tMax: v })}
                />
                <RangeFields
                    label="Humedad · % HR"
                    min={values.hMin}
                    max={values.hMax}
                    onMin={(v) => setValues({ ...values, hMin: v })}
                    onMax={(v) => setValues({ ...values, hMax: v })}
                    humidity
                />
            </div>
            <Field label="Motivo">
                <input className={control} value={reason} onChange={(e) => setReason(e.target.value)} required />
            </Field>
            <ErrorMessage>{error}</ErrorMessage>
            <div className="mt-3 flex flex-wrap items-center justify-end gap-2 [&>p]:mr-auto">
                <Button type="submit" disabled={!reference}>
                    Aplicar
                </Button>
            </div>
        </form>
    );
}

function RangeFields({
    label,
    min,
    max,
    onMin,
    onMax,
    humidity,
}: {
    label: string;
    min: number;
    max: number;
    onMin: (v: number) => void;
    onMax: (v: number) => void;
    humidity?: boolean;
}) {
    return (
        <fieldset className="min-w-0 [&_legend]:mb-1.5 [&_legend]:text-xs [&_legend]:text-zinc-600 [&>div]:flex [&>div]:items-center [&>div]:gap-2 [&_span]:text-zinc-400">
            <legend>{label}</legend>
            <div>
                <input
                    className={control}
                    aria-label={`${label}, mínimo`}
                    type="number"
                    step="0.1"
                    min={humidity ? 0 : -40}
                    max={humidity ? 100 : 80}
                    required
                    value={Number.isFinite(min) ? min : ''}
                    onChange={(e) => onMin(e.target.valueAsNumber)}
                />
                <span>—</span>
                <input
                    className={control}
                    aria-label={`${label}, máximo`}
                    type="number"
                    step="0.1"
                    min={humidity ? 0 : -40}
                    max={humidity ? 100 : 80}
                    required
                    value={Number.isFinite(max) ? max : ''}
                    onChange={(e) => onMax(e.target.valueAsNumber)}
                />
            </div>
        </fieldset>
    );
}

function PlanForm({
    chamber,
    store,
    update,
    activeStage,
}: {
    chamber: Chamber;
    store: Store;
    update: Update;
    activeStage: number;
}) {
    const [stages, setStages] = useState<Stage[]>(structuredClone(chamber.stages));
    const [reason, setReason] = useState('');
    const [name, setName] = useState(chamber.plan);
    const [error, setError] = useState('');
    const changed = JSON.stringify(stages) !== JSON.stringify(chamber.stages) || name !== chamber.plan;
    function edit(index: number, patch: Partial<Stage>) {
        setStages(stages.map((s, i) => (i === index ? { ...s, ...patch } : s)));
    }
    function submit(e: FormEvent) {
        e.preventDefault();
        setError('');
        if (
            stages.some(
                (s) =>
                    Object.values(s).some((v) => v !== null && !Number.isFinite(v)) ||
                    (s.days !== null && (!Number.isInteger(s.days) || s.days < 1)) ||
                    s.tMin > s.tMax ||
                    s.hMin > s.hMax ||
                    s.tHours <= 0 ||
                    s.hHours <= 0,
            )
        ) {
            setError('Revisa los días, los mínimos y máximos y las horas de aviso.');
            return;
        }
        const lots = occupants(store, chamber.id).map((p) => p.lot.id);
        const describe = (items: Stage[]) =>
            items
                .map(
                    (s) =>
                        `${s.days ?? '∞'} d: ${s.tMin}–${s.tMax} °C / ${s.hMin}–${s.hMax} %; avisos T ${s.tHours} h / HR ${s.hHours} h`,
                )
                .join(' · ');
        update(
            (s) => ({
                ...s,
                chambers: s.chambers.map((c) =>
                    c.id === chamber.id ? { ...c, plan: name, stages, version: c.version + 1, manual: undefined } : c,
                ),
                events: [
                    {
                        id: uid(),
                        kind: 'plan',
                        date: NOW,
                        chamber: chamber.id,
                        lots,
                        title: `Plan actualizado · versión ${chamber.version + 1}`,
                        detail: `${reason}. Aplicado desde ahora a los lotes presentes sin reiniciar su edad.`,
                        revision: `${chamber.plan}: ${describe(chamber.stages)} → ${name}: ${describe(stages)}`,
                    },
                    ...s.events,
                ],
            }),
            'Nueva versión del plan aplicada desde ahora.',
        );
        setReason('');
    }
    let start = 1;
    return (
        <form onSubmit={submit}>
            <div className="mb-4 max-w-sm">
                <Field label="Plan">
                    <input className={control} value={name} onChange={(e) => setName(e.target.value)} required />
                </Field>
            </div>
            <div className="overflow-x-auto rounded-lg border border-zinc-200">
                <table className="w-full min-w-3xl text-left text-xs [&_th]:bg-zinc-50 [&_th]:px-3 [&_th]:py-2 [&_th]:font-medium [&_th]:text-zinc-600 [&_td]:border-t [&_td]:border-zinc-100 [&_td]:px-3 [&_td]:py-2 [&_legend]:sr-only [&_input]:w-16! [&_input]:px-2!">
                    <thead>
                        <tr>
                            <th>Etapa · día</th>
                            <th>Duración</th>
                            <th>Temperatura · °C</th>
                            <th>Humedad · % HR</th>
                            <th>
                                Avisar tras
                                <br />
                                <span>T / HR fuera de rango</span>
                            </th>
                            <th>
                                <span className="sr-only">Acciones</span>
                            </th>
                        </tr>
                    </thead>
                    <tbody>
                        {stages.map((stage, index) => {
                            const from = start;
                            start += stage.days ?? 0;
                            return (
                                <tr key={index} className={index === activeStage ? 'bg-blue-50/60' : ''}>
                                    <td>
                                        <div className="flex gap-2 whitespace-nowrap [&_span]:font-mono [&_span]:text-zinc-500">
                                            <span>{String(index + 1).padStart(2, '0')}</span>
                                            <strong>
                                                Día {from}
                                                {stage.days ? `–${from + stage.days - 1}` : '+'}
                                            </strong>
                                        </div>
                                        {index === activeStage && (
                                            <span className="text-[11px] text-blue-600">Actual</span>
                                        )}
                                    </td>
                                    <td>
                                        {stage.days === null ? (
                                            <span className="text-lg text-zinc-500">∞</span>
                                        ) : (
                                            <div className="flex items-center gap-2 text-zinc-500">
                                                <input
                                                    className={control}
                                                    aria-label={`Días de etapa ${index + 1}`}
                                                    type="number"
                                                    required
                                                    min="1"
                                                    step="1"
                                                    value={stage.days}
                                                    onChange={(e) => edit(index, { days: e.target.valueAsNumber })}
                                                />
                                                <span>días</span>
                                            </div>
                                        )}
                                    </td>
                                    <td>
                                        <RangeFields
                                            label={`Etapa ${index + 1}, temperatura`}
                                            min={stage.tMin}
                                            max={stage.tMax}
                                            onMin={(v) => edit(index, { tMin: v })}
                                            onMax={(v) => edit(index, { tMax: v })}
                                        />
                                    </td>
                                    <td>
                                        <RangeFields
                                            label={`Etapa ${index + 1}, humedad`}
                                            min={stage.hMin}
                                            max={stage.hMax}
                                            onMin={(v) => edit(index, { hMin: v })}
                                            onMax={(v) => edit(index, { hMax: v })}
                                            humidity
                                        />
                                    </td>
                                    <td>
                                        <div className="flex items-center gap-2 text-zinc-500">
                                            <input
                                                className={control}
                                                type="number"
                                                min="0.1"
                                                step="0.1"
                                                required
                                                aria-label={`Horas de temperatura fuera de rango, etapa ${index + 1}`}
                                                value={stage.tHours}
                                                onChange={(e) => edit(index, { tHours: e.target.valueAsNumber })}
                                            />
                                            <span>/</span>
                                            <input
                                                className={control}
                                                type="number"
                                                min="0.1"
                                                step="0.1"
                                                required
                                                aria-label={`Horas de humedad fuera de rango, etapa ${index + 1}`}
                                                value={stage.hHours}
                                                onChange={(e) => edit(index, { hHours: e.target.valueAsNumber })}
                                            />
                                            <span>h</span>
                                        </div>
                                    </td>
                                    <td>
                                        {stage.days !== null && (
                                            <button
                                                type="button"
                                                className="inline-grid size-8 shrink-0 place-items-center rounded-md text-zinc-500 hover:bg-zinc-100 hover:text-zinc-950"
                                                aria-label={`Quitar etapa ${index + 1}`}
                                                onClick={() => setStages(stages.filter((_, i) => i !== index))}
                                            >
                                                <X size={14} />
                                            </button>
                                        )}
                                    </td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </div>
            <div className="mt-3">
                <button
                    type="button"
                    className="inline-flex items-center gap-1 text-xs font-medium text-blue-600 hover:underline"
                    onClick={() => setStages([...stages.slice(0, -1), { ...stages.at(-1)!, days: 15 }, stages.at(-1)!])}
                >
                    <Plus size={14} />
                    Añadir etapa
                </button>
            </div>
            {changed && (
                <div className="mt-3 space-y-3">
                    <Field label="Motivo">
                        <input
                            className={control}
                            required
                            value={reason}
                            onChange={(e) => setReason(e.target.value)}
                        />
                    </Field>
                    {chamber.manual && <p className="text-xs text-zinc-500">El nuevo plan retira el ajuste manual.</p>}
                    <ErrorMessage>{error}</ErrorMessage>
                    <div className="mt-3 flex flex-wrap items-center justify-end gap-2 [&>p]:mr-auto">
                        <Button
                            variant="secondary"
                            onClick={() => {
                                setStages(structuredClone(chamber.stages));
                                setName(chamber.plan);
                                setReason('');
                                setError('');
                            }}
                        >
                            Descartar
                        </Button>
                        <Button type="submit">
                            Aplicar plan
                            <ArrowRight size={15} />
                        </Button>
                    </div>
                </div>
            )}
        </form>
    );
}
