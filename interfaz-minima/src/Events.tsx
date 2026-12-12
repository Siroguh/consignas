import { Fragment, useState } from 'react';
import { ChevronDown } from 'lucide-react';
import { type LogEvent, type Lot, type Store, dateLabel, route } from './model';
import { Button, Segments } from './ui';
import type { Update } from './App';

const label = (event: LogEvent) =>
    event.incident && event.kind === 'manual'
        ? 'Consigna distinta del plan'
        : event.metric === 'temperature'
          ? 'Temperatura'
          : event.metric === 'humidity'
            ? 'Humedad'
            : event.kind === 'plan'
              ? 'Consigna'
              : event.kind === 'manual'
                ? 'Ajuste manual'
                : event.title;
const status = (event: LogEvent) =>
    event.factStatus === 'withdrawn'
        ? 'Retirado'
        : event.factStatus === 'superseded'
          ? 'Sustituido'
          : event.resolved
            ? 'Finalizado'
            : 'Activo';

export const historyRow =
    'flex items-center gap-3 py-3 text-xs sm:text-sm [&_time]:w-14 [&_time]:shrink-0 [&_time]:text-zinc-500';

export function HistoryEvent({ event, showChamber = false }: { event: LogEvent; showChamber?: boolean }) {
    const row = (
        <>
            <time>{dateLabel(event.date)}</time>
            <span>{event.summary ? label(event) : event.title}</span>
            {showChamber && event.chamber && <span>{event.chamber}</span>}
            {event.summary && <span className="ml-auto text-right">{event.summary}</span>}
        </>
    );
    if (!event.detail && !event.revision) return <div className={historyRow}>{row}</div>;
    return (
        <details className="group">
            <summary className={`${historyRow} cursor-pointer list-none`}>
                {row}
                <ChevronDown size={14} className="ml-auto group-open:rotate-180" />
            </summary>
            <div className="pb-3 pl-[4.25rem] text-xs text-zinc-600">
                {event.detail}
                {event.revision && <p>{event.revision}</p>}
            </div>
        </details>
    );
}

export function isNotice(event: LogEvent) {
    return event.incident || event.kind === 'deviation' || event.kind === 'delay';
}

export function historyEvents(events: LogEvent[], subject: Lot | string) {
    const previous = new Map<string, string>();
    return events
        .filter(
            (e) => !isNotice(e) && (typeof subject === 'string' ? e.chamber === subject : e.lots.includes(subject.id)),
        )
        .sort((a, b) => a.date.localeCompare(b.date) || (a.recordedAt ?? '').localeCompare(b.recordedAt ?? ''))
        .filter((event) => {
            if (!event.setpointKey || !event.chamber) return true;
            if (
                typeof subject !== 'string' &&
                !route(subject, event.date).portions.some((p) => p.chamber === event.chamber && p.since <= event.date)
            )
                return false;
            if (previous.get(event.chamber) === event.setpointKey) return false;
            previous.set(event.chamber, event.setpointKey);
            return true;
        })
        .reverse();
}

function reason(events: LogEvent[]) {
    const metrics = new Set(events.filter((e) => e.kind === 'deviation').map((e) => label(e).toLowerCase()));
    const other = events.filter((e) => e.kind !== 'deviation').map(label);
    const text = [...metrics].join(' y ');
    return [...new Set([...(text ? [text[0].toUpperCase() + text.slice(1) + ' fuera de rango'] : []), ...other])];
}

export function Events({
    store,
    update,
    goLot,
    goChamber,
}: {
    store: Store;
    update: Update;
    goLot: (id: string) => void;
    goChamber: (id: string) => void;
}) {
    const [filter, setFilter] = useState('active');
    const [expanded, setExpanded] = useState('');
    const groups = new Map<string, LogEvent[]>();
    const notices = store.events
        .filter(isNotice)
        .filter((e) => (filter === 'active' ? !e.resolved : filter === 'pending' ? !e.read : true))
        .sort((a, b) => b.date.localeCompare(a.date));
    for (const event of notices) {
        const key = JSON.stringify([event.chamber, ...event.lots]);
        const group = groups.get(key) ?? [];
        group.push(event);
        groups.set(key, group);
    }
    return (
        <>
            <Segments
                label="Filtrar avisos"
                value={filter}
                onChange={(value) => {
                    setFilter(value);
                    setExpanded('');
                }}
                options={[
                    { value: 'active', label: 'Activos' },
                    { value: 'pending', label: 'Sin revisar' },
                    { value: 'all', label: 'Todos' },
                ]}
            />
            <table
                className="mt-5 w-full text-left text-xs sm:text-sm [&_th]:pb-2 [&_th]:font-medium [&_th]:text-zinc-500 [&_td]:py-3 [&_tr>*]:pr-2 sm:[&_tr>*]:pr-5"
                aria-label="Avisos por cámara y lote"
            >
                <thead>
                    <tr>
                        <th>Cámara</th>
                        <th>Lote</th>
                        <th>Aviso</th>
                        <th className="max-sm:hidden">Último</th>
                        <th />
                    </tr>
                </thead>
                <tbody>
                    {[...groups].map(([key, events]) => {
                        const first = events[0];
                        const open = expanded === key;
                        return (
                            <Fragment key={key}>
                                <tr
                                    className="cursor-pointer border-t border-zinc-100 hover:bg-zinc-50"
                                    onClick={() => setExpanded(open ? '' : key)}
                                >
                                    <td>
                                        {first.chamber && (
                                            <button
                                                className="font-mono text-blue-600 hover:underline"
                                                onClick={(e) => {
                                                    e.stopPropagation();
                                                    goChamber(first.chamber!);
                                                }}
                                            >
                                                {first.chamber}
                                            </button>
                                        )}
                                    </td>
                                    <td>
                                        {first.lots.map((id) => (
                                            <button
                                                key={id}
                                                className="block font-mono text-blue-600 hover:underline"
                                                onClick={(e) => {
                                                    e.stopPropagation();
                                                    goLot(id);
                                                }}
                                            >
                                                {store.lots.find((l) => l.id === id)?.code}
                                            </button>
                                        ))}
                                    </td>
                                    <td>
                                        <button className="text-left" aria-expanded={open}>
                                            {reason(events).map((text) => (
                                                <span key={text} className="block">
                                                    {text}
                                                </span>
                                            ))}
                                        </button>
                                    </td>
                                    <td className="whitespace-nowrap text-zinc-500 max-sm:hidden">
                                        {dateLabel(first.date)}
                                    </td>
                                    <td className="w-5 pr-0!">
                                        <ChevronDown size={15} className={open ? 'rotate-180' : ''} />
                                    </td>
                                </tr>
                                {open && (
                                    <tr>
                                        <td colSpan={5} className="bg-zinc-50 px-3 py-0!">
                                            {events.map((event) => (
                                                <div
                                                    key={event.id}
                                                    className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2 text-xs"
                                                >
                                                    <time>{dateLabel(event.date)}</time>
                                                    <strong className="font-medium">
                                                        {event.kind === 'manual' ? 'Consigna' : label(event)}
                                                    </strong>
                                                    {filter !== 'active' && <span>{status(event)}</span>}
                                                    <span className="text-zinc-600">
                                                        {event.summary ?? event.detail}
                                                    </span>
                                                    <Button
                                                        className="ml-auto"
                                                        variant={event.read ? 'text' : 'secondary'}
                                                        onClick={() =>
                                                            update(
                                                                (s) => ({
                                                                    ...s,
                                                                    events: s.events.map((e) =>
                                                                        e.id === event.id ? { ...e, read: !e.read } : e,
                                                                    ),
                                                                }),
                                                                event.read ? 'Pendiente' : 'Revisado',
                                                            )
                                                        }
                                                    >
                                                        {event.read ? 'Reabrir' : 'Marcar revisado'}
                                                    </Button>
                                                </div>
                                            ))}
                                        </td>
                                    </tr>
                                )}
                            </Fragment>
                        );
                    })}
                </tbody>
            </table>
            {!groups.size && <p className="py-10 text-center text-zinc-500">Sin avisos</p>}
        </>
    );
}
