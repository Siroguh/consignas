import { useState, type FormEvent } from 'react';
import { ArrowRight, ArrowUpRight, Check, Clock3, MoveRight, Pencil, Plus, X } from 'lucide-react';
import {
    type Lot,
    type Store,
    type Movement,
    type Destination,
    type Portion,
    type LogEvent,
    TODAY,
    NOW,
    addDays,
    daysBetween,
    age,
    dateLabel,
    number,
    uid,
    route,
    stageFor,
    stayDays,
} from './model';
import { control, Segments, Button, Field, Select, SectionTitle, ErrorMessage } from './ui';
import { RealHistoryChart as HistoryChart } from './real-charts';
import { HistoryEvent, historyRow, historyEvents } from './Events';
import type { Update } from './App';

export function LotForm({
    store,
    lot,
    onSave,
    onCancel,
}: {
    store: Store;
    lot?: Lot;
    onSave: (lot: Lot, reason?: string) => void;
    onCancel: () => void;
}) {
    const [code, setCode] = useState(lot?.code ?? '');
    const [quantity, setQuantity] = useState(String(lot?.quantity ?? ''));
    const [date, setDate] = useState(lot?.date ?? TODAY);
    const [next, setNext] = useState(lot?.next ?? '103');
    const [reason, setReason] = useState('');
    const [error, setError] = useState('');
    function submit(e: FormEvent) {
        e.preventDefault();
        setError('');
        try {
            if (!code.trim()) throw new Error('Introduce un código para el lote.');
            if (store.lots.some((l) => l.code.toLowerCase() === code.trim().toLowerCase() && l.id !== lot?.id))
                throw new Error('Ya existe un lote con este código.');
            const value: Lot = {
                ...(lot ?? { id: uid(), movements: [] }),
                code: code.trim(),
                quantity: Number(quantity),
                date,
                next,
            };
            if (value.facts) {
                value.facts = { ...value.facts, receivedOn: date };
                value.movements = value.movements.map((move) =>
                    move.initialTransfer
                        ? {
                              ...move,
                              date: addDays(date, 15),
                              destinations: [{ ...move.destinations[0], chamber: next, quantity: Number(quantity) }],
                          }
                        : move,
                );
            }
            route(value);
            onSave(value, reason);
        } catch (error) {
            setError((error as Error).message);
        }
    }
    return (
        <form onSubmit={submit} className="space-y-3">
            <SectionTitle title={lot ? 'Recepción' : 'Nuevo lote'}>
                <button
                    type="button"
                    className="inline-grid size-8 shrink-0 place-items-center rounded-md text-zinc-500 hover:bg-zinc-100 hover:text-zinc-950"
                    onClick={onCancel}
                    aria-label="Cerrar formulario"
                >
                    <X size={18} />
                </button>
            </SectionTitle>
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <Field label="Lote">
                    <input
                        className={control}
                        autoFocus
                        required
                        value={code}
                        onChange={(e) => setCode(e.target.value)}
                        maxLength={40}
                    />
                </Field>
                <Field label="Piezas">
                    <input
                        className={control}
                        type="number"
                        required
                        min="1"
                        step="1"
                        value={quantity}
                        onChange={(e) => setQuantity(e.target.value)}
                    />
                </Field>
                <Field label="Entrada en 102">
                    <input
                        className={control}
                        type="date"
                        required
                        max={TODAY}
                        value={date}
                        onChange={(e) => setDate(e.target.value)}
                    />
                </Field>
                <Field label="Cámara siguiente">
                    <select className={control} value={next} onChange={(e) => setNext(e.target.value)}>
                        {store.chambers
                            .filter((c) => c.id !== '102')
                            .map((c) => (
                                <option value={c.id} key={c.id}>
                                    {c.id} {c.name}
                                </option>
                            ))}
                    </select>
                </Field>
            </div>
            <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-600">
                <span className="rounded border border-zinc-200 bg-white px-1.5 font-mono text-[11px] leading-5 text-zinc-700">
                    102
                </span>
                <span>15 días</span>
                <ArrowRight size={15} />
                <span className="rounded border border-zinc-200 bg-white px-1.5 font-mono text-[11px] leading-5 text-zinc-700">
                    {next}
                </span>
                <span>{date ? dateLabel(addDays(date, 15), true) : '—'}</span>
            </div>
            {lot && (
                <Field label="Motivo">
                    <input className={control} required value={reason} onChange={(e) => setReason(e.target.value)} />
                </Field>
            )}
            <ErrorMessage>{error}</ErrorMessage>
            <div className="mt-3 flex flex-wrap items-center justify-end gap-2 [&>p]:mr-auto">
                <Button variant="secondary" onClick={onCancel}>
                    Cancelar
                </Button>
                <Button type="submit">
                    <Check size={15} />
                    Guardar
                </Button>
            </div>
        </form>
    );
}

function MovementForm({
    lot,
    store,
    update,
    correction,
    onDone,
}: {
    lot: Lot;
    store: Store;
    update: Update;
    correction?: Movement;
    onDone?: () => void;
}) {
    const orderedMoves = [...lot.movements].sort((a, b) => a.date.localeCompare(b.date));
    const available = route(
        correction
            ? {
                  ...lot,
                  movements: orderedMoves.slice(
                      0,
                      orderedMoves.findIndex((m) => m.id === correction.id),
                  ),
              }
            : lot,
    ).portions.filter((p) => p.chamber !== '102' && p.chamber !== 'finished');
    const [sourceId, setSource] = useState(correction?.source ?? available[0]?.id ?? '');
    const [date, setDate] = useState(correction?.date ?? TODAY);
    const [amounts, setAmounts] = useState<Record<string, string>>(
        Object.fromEntries((correction?.destinations ?? []).map((d) => [d.chamber, String(d.quantity)])),
    );
    const [reason, setReason] = useState('');
    const [expected, setExpected] = useState(correction?.expected ?? '');
    const [showExpected, setShowExpected] = useState(Boolean(correction?.expected));
    const [error, setError] = useState('');
    const source = available.find((p) => p.id === sourceId) ?? available[0];
    const total = Object.values(amounts).reduce((n, q) => n + (Number(q) || 0), 0);
    function submit(e: FormEvent) {
        e.preventDefault();
        setError('');
        try {
            const destinations: Destination[] = Object.entries(amounts)
                .filter(([, q]) => Number(q) !== 0)
                .map(([chamber, q]) => ({
                    chamber,
                    quantity: Number(q),
                    portionId: correction?.destinations.find((d) => d.chamber === chamber)?.portionId,
                }));
            const movement: Movement = {
                ...correction,
                id: correction?.id ?? uid(),
                source: source.id,
                from: source.chamber,
                date,
                destinations,
                recordedAt: NOW,
                expected: expected || undefined,
            };
            const candidate = {
                ...lot,
                movements: correction
                    ? lot.movements.map((m) => (m.id === correction.id ? movement : m))
                    : [...lot.movements, movement],
            };
            route(candidate);
            const events: LogEvent[] = [];
            if (correction)
                events.push({
                    id: uid(),
                    kind: 'correction',
                    date: NOW,
                    lots: [lot.id],
                    title: 'Movimiento corregido',
                    detail: reason,
                    revision: `${dateLabel(correction.date)} · ${correction.destinations.map((d) => `${d.quantity} p → ${d.chamber}`).join(', ')} → ${dateLabel(date)} · ${destinations.map((d) => `${d.quantity} p → ${d.chamber}`).join(', ')}`,
                });
            if (expected && date > expected)
                events.push({
                    id: uid(),
                    kind: 'delay',
                    date: NOW,
                    lots: [lot.id],
                    chamber: source.chamber,
                    title: 'Movimiento realizado con retraso',
                    detail: `Previsto para el ${dateLabel(expected)}; realizado el ${dateLabel(date)} (${daysBetween(expected, date)} días después). ${total} piezas.`,
                    read: false,
                    resolved: true,
                });
            update(
                (s) => ({
                    ...s,
                    lots: s.lots.map((l) => (l.id === lot.id ? candidate : l)),
                    events: [...events, ...s.events],
                }),
                correction
                    ? 'Movimiento corregido. El original permanece en el histórico.'
                    : `${number(total)} piezas trasladadas. Reparto actualizado.`,
            );
            setAmounts({});
            setExpected('');
            setShowExpected(false);
            onDone?.();
        } catch (error) {
            setError((error as Error).message);
        }
    }
    if (!available.length)
        return (
            <div className="flex items-center gap-2 text-zinc-500">
                <Clock3 size={17} />
                <span>
                    {route(lot).portions.some((p) => p.chamber === '102')
                        ? `102 → ${lot.next} · ${dateLabel(addDays(lot.date, 15))} · programado`
                        : 'Lote finalizado'}
                </span>
            </div>
        );
    const targets = [
        ...store.chambers.filter((c) => c.id !== '102' && c.id !== source.chamber),
        { id: 'finished', name: 'Finalizado' },
    ];
    return (
        <form onSubmit={submit} id="movement" className="space-y-3">
            <SectionTitle title={correction ? 'Corregir movimiento' : 'Movimiento'} />
            <div className="grid gap-3 sm:grid-cols-2">
                <Field label="Origen">
                    <select
                        className={control}
                        value={source.id}
                        onChange={(e) => {
                            setSource(e.target.value);
                            setAmounts({});
                        }}
                    >
                        {available.map((p) => (
                            <option key={p.id} value={p.id}>
                                {p.chamber} · {p.quantity} piezas · {dateLabel(p.since)}
                                {available.filter((a) => a.chamber === p.chamber).length > 1
                                    ? ` · ${p.path.join(' → ')}`
                                    : ''}
                            </option>
                        ))}
                    </select>
                </Field>
                <Field label="Fecha">
                    <input
                        className={control}
                        required
                        type="date"
                        value={date}
                        min={source.since}
                        max={TODAY}
                        onChange={(e) => setDate(e.target.value)}
                    />
                </Field>
            </div>
            {targets.length > 6 ? (
                <DestinationRows targets={targets} amounts={amounts} onChange={setAmounts} maximum={source.quantity} />
            ) : (
                <div className="grid grid-cols-2 gap-2 md:grid-cols-3">
                    {targets.map((c) => (
                        <Field label={c.id === 'finished' ? 'Finalizar' : `A cámara ${c.id}`} key={c.id}>
                            <div className="flex items-center gap-1 text-xs text-zinc-500">
                                <input
                                    className={control}
                                    aria-label={`Piezas a ${c.id === 'finished' ? 'finalizar' : `cámara ${c.id}`}`}
                                    type="number"
                                    min="0"
                                    max={source.quantity}
                                    step="1"
                                    value={amounts[c.id] ?? ''}
                                    placeholder="0"
                                    onChange={(e) => setAmounts({ ...amounts, [c.id]: e.target.value })}
                                />
                                <span>piezas</span>
                            </div>
                        </Field>
                    ))}
                </div>
            )}
            {correction && (
                <Field label="Motivo">
                    <input className={control} required value={reason} onChange={(e) => setReason(e.target.value)} />
                </Field>
            )}
            {showExpected && (
                <Field label="Fecha prevista">
                    <input
                        className={control}
                        type="date"
                        required
                        value={expected}
                        max={TODAY}
                        onChange={(e) => setExpected(e.target.value)}
                    />
                </Field>
            )}
            <ErrorMessage>{error}</ErrorMessage>
            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-zinc-100 pt-3 text-xs [&>div:first-child]:flex [&>div:first-child]:flex-wrap [&>div:first-child]:gap-3">
                <div>
                    <p className={total > source.quantity ? 'text-amber-700' : 'text-zinc-500'}>
                        {source.chamber}: <strong>{number(Math.max(0, source.quantity - total))}</strong> restantes
                    </p>
                    {!showExpected && (
                        <button
                            className="inline-flex items-center gap-1 text-xs font-medium text-blue-600 hover:underline"
                            type="button"
                            onClick={() => setShowExpected(true)}
                        >
                            + Fecha prevista
                        </button>
                    )}
                </div>
                <div className="flex gap-2">
                    <Button variant="secondary" onClick={onDone}>
                        Cancelar
                    </Button>
                    <Button type="submit" disabled={total < 1 || total > source.quantity}>
                        <MoveRight size={16} />
                        {correction ? 'Guardar' : 'Mover'}
                    </Button>
                </div>
            </div>
        </form>
    );
}

function DestinationRows({
    targets,
    amounts,
    onChange,
    maximum,
}: {
    targets: { id: string; name: string }[];
    amounts: Record<string, string>;
    onChange: (value: Record<string, string>) => void;
    maximum: number;
}) {
    const [rows, setRows] = useState(
        Object.keys(amounts).length
            ? Object.keys(amounts)
            : [targets.find((c) => c.id === '408' || c.id === '407')?.id ?? targets[0].id],
    );
    return (
        <div className="space-y-2">
            {rows.map((target, index) => (
                <div
                    className="flex items-end gap-3 [&>label:first-child]:flex-1 [&>label:nth-child(2)]:w-24 sm:[&>label:nth-child(2)]:w-32"
                    key={index}
                >
                    <Field label={`Destino ${index + 1}`}>
                        <select
                            className={control}
                            value={target}
                            onChange={(e) => {
                                const replacement = e.target.value;
                                const updated = { ...amounts, [replacement]: amounts[target] ?? '' };
                                delete updated[target];
                                onChange(updated);
                                setRows(rows.map((r, i) => (i === index ? replacement : r)));
                            }}
                        >
                            {targets
                                .filter((c) => c.id === target || !rows.includes(c.id))
                                .map((c) => (
                                    <option value={c.id} key={c.id}>
                                        {c.id === 'finished' ? c.name : `${c.id} ${c.name}`}
                                    </option>
                                ))}
                        </select>
                    </Field>
                    <Field label="Piezas">
                        <input
                            className={control}
                            type="number"
                            aria-label={`Piezas al destino ${index + 1}`}
                            min="0"
                            max={maximum}
                            step="1"
                            value={amounts[target] ?? ''}
                            placeholder="0"
                            onChange={(e) => onChange({ ...amounts, [target]: e.target.value })}
                        />
                    </Field>
                    {rows.length > 1 && (
                        <button
                            className="inline-grid size-8 shrink-0 place-items-center rounded-md text-zinc-500 hover:bg-zinc-100 hover:text-zinc-950"
                            type="button"
                            aria-label={`Quitar destino ${index + 1}`}
                            onClick={() => {
                                const updated = { ...amounts };
                                delete updated[target];
                                onChange(updated);
                                setRows(rows.filter((_, i) => i !== index));
                            }}
                        >
                            <X size={15} />
                        </button>
                    )}
                </div>
            ))}
            {rows.length < targets.length && (
                <button
                    className="inline-flex items-center gap-1 text-xs font-medium text-blue-600 hover:underline"
                    type="button"
                    onClick={() => setRows([...rows, targets.find((c) => !rows.includes(c.id))!.id])}
                >
                    <Plus size={14} />
                    Otro destino
                </button>
            )}
        </div>
    );
}

export function LotView({
    lot,
    store,
    update,
    goChamber,
}: {
    lot: Lot;
    store: Store;
    update: Update;
    goChamber: (id: string) => void;
}) {
    const [panel, setPanel] = useState('readings');
    const [correction, setCorrection] = useState<Movement>();
    const [historyFilter, setHistoryFilter] = useState('all');
    const { portions, stays } = route(lot);

    const chamberIds = [...new Set(portions.map((p) => p.chamber))];
    const history: { id: string; date: string; content: React.ReactNode }[] = [];
    for (const event of panel === 'history' ? historyEvents(store.events, lot) : []) {
        if (
            historyFilter === 'all' ||
            (historyFilter === 'correction' && event.kind === 'correction') ||
            (historyFilter === 'conditions' && ['manual', 'plan'].includes(event.kind))
        ) {
            history.push({
                id: event.id,
                date: event.date,
                content: <HistoryEvent event={event} showChamber />,
            });
        }
    }
    if (panel === 'history' && (historyFilter === 'all' || historyFilter === 'movement')) {
        for (const move of lot.movements)
            history.push({
                id: move.id,
                date: move.date,
                content: (
                    <div className={historyRow}>
                        <time>{dateLabel(move.date)}</time>
                        <div className="flex-1">
                            {move.destinations.map((d) => (
                                <div key={d.chamber} className="flex justify-between gap-2">
                                    <span>
                                        {move.from && `${move.from} → `}
                                        {d.chamber === 'finished' ? 'Fin' : d.chamber}
                                    </span>
                                    <span>{number(d.quantity)} piezas</span>
                                </div>
                            ))}
                        </div>
                        <button
                            aria-label={`Corregir movimiento del ${dateLabel(move.date)}`}
                            className="inline-flex items-center gap-1 text-xs font-medium text-blue-600 hover:underline"
                            onClick={() => {
                                setCorrection(move.initialTransfer ? undefined : move);
                                setPanel(move.initialTransfer ? 'edit' : 'move');
                            }}
                        >
                            <Pencil size={13} />
                        </button>
                    </div>
                ),
            });
        if (!lot.facts && addDays(lot.date, 15) <= TODAY)
            history.push({
                id: 'transition',
                date: addDays(lot.date, 15),
                content: (
                    <div className={historyRow}>
                        <time>{dateLabel(addDays(lot.date, 15))}</time>102 → {lot.next}
                        <span className="ml-auto pr-6">{number(lot.quantity)} piezas</span>
                    </div>
                ),
            });
        history.push({
            id: 'admission',
            date: lot.facts?.receivedOn ?? lot.date,
            content: (
                <div className={historyRow}>
                    <time>{dateLabel(lot.facts?.receivedOn ?? lot.date)}</time>Entrada{' '}
                    {lot.facts?.initialChamber ?? '102'}
                    <span className="ml-auto pr-6">{number(lot.quantity)} piezas</span>
                </div>
            ),
        });
    }
    const onCorrect = (value: Lot, reason?: string) => {
        const revision = `${lot.code} · ${lot.quantity} piezas · ${dateLabel(lot.date)} · destino ${lot.next} → ${value.code} · ${value.quantity} piezas · ${dateLabel(value.date)} · destino ${value.next}`;
        update(
            (s) => ({
                ...s,
                lots: s.lots.map((l) => (l.id === lot.id ? value : l)),
                events: [
                    {
                        id: uid(),
                        kind: 'correction',
                        date: NOW,
                        title: 'Recepción corregida',
                        detail: reason ?? '',
                        revision,
                        lots: [lot.id],
                    },
                    ...s.events,
                ],
            }),
            'Recepción corregida. Fechas vinculadas recalculadas.',
        );
        setPanel('readings');
    };
    return (
        <article className="min-w-0 space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                    <h2 className="font-mono text-lg font-semibold">{lot.code}</h2>
                    <p className="mt-1 flex gap-4 text-xs text-zinc-500">
                        <span>Entrada {dateLabel(lot.date, true)}</span>
                        <span>Día {age(lot)}</span>
                    </p>
                </div>
                <div className="flex gap-2">
                    <Button
                        variant="text"
                        onClick={() => setPanel(panel === 'edit' ? 'readings' : 'edit')}
                        aria-label="Corregir recepción"
                    >
                        <Pencil size={14} />
                        Corregir
                    </Button>
                    <Button
                        onClick={() => {
                            setCorrection(undefined);
                            setPanel(panel === 'move' ? 'readings' : 'move');
                        }}
                    >
                        Mover
                    </Button>
                </div>
            </div>
            <section className="rounded-lg bg-zinc-50 px-3 py-3">
                <div className="overflow-x-auto">
                    <table className="w-full text-right text-xs whitespace-nowrap sm:text-sm [&_th]:pb-1 [&_th]:text-[11px] [&_th]:font-medium [&_th]:text-zinc-500 sm:[&_th]:text-xs [&_td]:font-mono [&_td]:font-medium [&_tr>*:first-child]:text-left [&_tr>*+*]:pl-2">
                        <caption className="sr-only">Ubicación actual del lote</caption>
                        <thead>
                            <tr>
                                <th>Cámara</th>
                                <th>Piezas</th>
                                <th>Desde</th>
                                <th>Días</th>
                                <th>°C</th>
                                <th>% HR</th>
                            </tr>
                        </thead>
                        <tbody>
                            {chamberIds.map((id) => {
                                const c = store.chambers.find((c) => c.id === id);
                                const parts = portions.filter((p) => p.chamber === id);
                                const quantity = parts.reduce((n, p) => n + p.quantity, 0);
                                const range = c ? stageFor(c, age(lot)) : undefined;
                                const earliest = [...parts].sort((a, b) => a.since.localeCompare(b.since))[0].since;
                                return (
                                    <tr key={id}>
                                        <td>
                                            {c ? (
                                                <button
                                                    className="inline-flex items-center gap-1 font-mono font-semibold text-blue-600 hover:underline"
                                                    onClick={() => goChamber(id)}
                                                    aria-label={`Ver cámara ${id}`}
                                                >
                                                    {id}
                                                    <ArrowUpRight size={13} />
                                                </button>
                                            ) : (
                                                'Finalizado'
                                            )}
                                        </td>
                                        <td>{number(quantity)}</td>
                                        <td>{dateLabel(earliest)}</td>
                                        <td>
                                            {parts.length > 1
                                                ? `${Math.min(...parts.map((p) => daysBetween(p.since)))}–${daysBetween(earliest)}`
                                                : daysBetween(earliest)}
                                        </td>
                                        <td
                                            className={
                                                c && range && (c.temperature < range.tMin || c.temperature > range.tMax)
                                                    ? 'text-amber-700'
                                                    : ''
                                            }
                                        >
                                            {number(c?.temperature)}
                                        </td>
                                        <td
                                            className={
                                                c && range && (c.humidity < range.hMin || c.humidity > range.hMax)
                                                    ? 'text-amber-700'
                                                    : ''
                                            }
                                        >
                                            {number(c?.humidity)}
                                        </td>
                                    </tr>
                                );
                            })}
                        </tbody>
                    </table>
                </div>
            </section>
            {panel === 'edit' ? (
                <LotForm store={store} lot={lot} onSave={onCorrect} onCancel={() => setPanel('readings')} />
            ) : panel === 'move' ? (
                <MovementForm
                    key={correction?.id}
                    lot={lot}
                    store={store}
                    update={update}
                    correction={correction}
                    onDone={() => {
                        setCorrection(undefined);
                        setPanel('readings');
                    }}
                />
            ) : (
                <>
                    <Segments
                        label="Detalle del lote"
                        value={panel}
                        onChange={setPanel}
                        options={[
                            { value: 'readings', label: 'Lecturas' },
                            { value: 'route', label: 'Recorrido' },
                            { value: 'history', label: 'Histórico' },
                        ]}
                    />
                    {panel === 'readings' && <HistoryChart lot={lot} store={store} />}
                    {panel === 'route' && <RouteTimeline lot={lot} portions={portions} stays={stays} />}
                    {panel === 'history' && (
                        <section className="space-y-3">
                            <Select
                                label="Filtrar histórico"
                                value={historyFilter}
                                onChange={setHistoryFilter}
                                options={[
                                    { value: 'all', label: 'Todo' },
                                    { value: 'movement', label: 'Movimientos' },
                                    { value: 'conditions', label: 'Consignas' },
                                    { value: 'correction', label: 'Correcciones' },
                                ]}
                            />
                            <div className="divide-y divide-zinc-100">
                                {history
                                    .sort((a, b) => b.date.localeCompare(a.date))
                                    .map((item) => (
                                        <div key={item.id}>{item.content}</div>
                                    ))}
                                {!history.length && <p className="text-xs text-zinc-500">Sin registros</p>}
                            </div>
                        </section>
                    )}
                </>
            )}
        </article>
    );
}

function RouteTimeline({
    lot,
    portions,
    stays,
}: {
    lot: Lot;
    portions: Portion[];
    stays: (Portion & { until: string })[];
}) {
    const allStays = [...stays, ...portions.map((p) => ({ ...p, until: TODAY }))];
    const cameras = [...new Set(allStays.map((p) => p.chamber))];
    return (
        <div>
            <div className="mb-2 flex justify-between pl-12 pr-16 text-[11px] text-zinc-500">
                <span>{dateLabel(lot.date)}</span>
                <span>Hoy · {dateLabel(TODAY)}</span>
            </div>
            {cameras.map((id) => {
                const segments = allStays.filter((p) => p.chamber === id);
                const duration = Math.max(1, age(lot) - 1);
                return (
                    <div className="grid grid-cols-[2.5rem_1fr_3.5rem] items-center gap-2 py-1 text-xs" key={id}>
                        <span className="font-mono font-medium">{id === 'finished' ? 'Fin' : id}</span>
                        <svg
                            className="h-2 w-full overflow-hidden rounded-sm bg-zinc-100"
                            viewBox={`0 0 ${duration} 1`}
                            preserveAspectRatio="none"
                        >
                            {segments.map((p, index) => (
                                <rect
                                    key={`${p.id}-${index}`}
                                    x={daysBetween(lot.date, p.since)}
                                    width={daysBetween(p.since, p.until)}
                                    height="1"
                                    className={
                                        portions.some((part) => part.id === p.id) ? 'fill-blue-500' : 'fill-zinc-400'
                                    }
                                >
                                    <title>
                                        {number(p.quantity)} piezas · {dateLabel(p.since)} – {dateLabel(p.until)}
                                    </title>
                                </rect>
                            ))}
                        </svg>
                        <span className="text-right text-zinc-500">{stayDays(segments)} días</span>
                    </div>
                );
            })}
        </div>
    );
}
