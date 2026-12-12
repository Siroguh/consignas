import { useEffect, useState } from 'react';
import { Plus, RefreshCw, LoaderCircle } from 'lucide-react';
import { type Store, number, route, occupants } from './model';
import { fetchRealStore } from './real-data';
import { Button, Select, Segments, Toast } from './ui';
import { LotView, LotForm } from './Lots';
import { ChamberView } from './Chambers';
import { Events, isNotice } from './Events';

export type Update = (updater: (store: Store) => Store, message: string) => void;

export default function App() {
    const [initial, setInitial] = useState<Store | null>(null);
    const [error, setError] = useState('');
    const [reload, setReload] = useState(0);
    useEffect(() => {
        const controller = new AbortController();
        setError('');
        setInitial(null);
        fetchRealStore(controller.signal)
            .then((data) => {
                if (!controller.signal.aborted) setInitial(data);
            })
            .catch((error) => {
                if (!controller.signal.aborted) setError(error.message);
            });
        return () => controller.abort();
    }, [reload]);
    if (!initial)
        return (
            <main className="mx-auto max-w-7xl px-4 pb-14 sm:px-7">
                <div className="mt-16 flex flex-col items-center gap-4 p-10 text-zinc-600 min-w-0 rounded-xl border border-zinc-200 bg-white shadow-xs">
                    <h1>{error ? 'Error de conexión' : 'Cargando…'}</h1>
                    {error && <p>{error}</p>}
                    {error ? (
                        <Button onClick={() => setReload((n) => n + 1)}>Reintentar</Button>
                    ) : (
                        <LoaderCircle className="animate-spin" size={22} />
                    )}
                </div>
            </main>
        );
    return <Workspace key={initial.source!.fetchedAt} initial={initial} refresh={() => setReload((n) => n + 1)} />;
}

function Workspace({ initial, refresh }: { initial: Store; refresh: () => void }) {
    const [store, setStore] = useState(initial);
    const [page, setPage] = useState('lots');
    const [selected, setSelected] = useState('');
    const [filter, setFilter] = useState('all');

    const [toast, setToast] = useState('');

    const update: Update = (updater, message) => {
        setStore(updater);

        setToast(`${message.split('.')[0]} (local)`);
    };
    useEffect(() => {
        if (!toast) return;
        const timer = setTimeout(() => setToast(''), 2500);
        return () => clearTimeout(timer);
    }, [toast]);
    const unread = store.events.filter((e) => isNotice(e) && !e.resolved && !e.read).length;
    function open(view: string, id = '') {
        setPage(view);
        setSelected(id);
        window.scrollTo(0, 0);
    }
    const goLot = (id: string) => {
        setFilter('all');
        open('lots', id);
    };
    const goChamber = (id: string) => open('chambers', id);

    const lots = store.lots.map((lot) => ({
        lot,
        places: [...new Set(route(lot).portions.map((p) => p.chamber))],
    }));
    const rows = lots.filter(({ places }) => filter === 'all' || places.includes(filter));
    const chambers = store.chambers.map((c) => ({
        ...c,
        pieces: occupants(store, c.id).reduce((n, p) => n + p.quantity, 0),
    }));
    const lot = rows.find((row) => row.lot.id === selected)?.lot ?? rows[0]?.lot;
    const chamber = chambers.find((c) => c.id === selected) ?? chambers.find((c) => c.pieces) ?? chambers[0];
    const visible = chambers.filter((c) => c.pieces || c.id === chamber.id);
    return (
        <>
            <header className="border-b border-zinc-200">
                <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-8 px-4 sm:px-7">
                    <a
                        href="#main"
                        onClick={() => open('lots')}
                        className="flex h-12 items-center gap-2 text-base font-semibold tracking-tight"
                    >
                        Consignas
                    </a>
                    <nav className="max-sm:order-last max-sm:w-full" aria-label="Navegación principal">
                        <Segments
                            label="Vista de trabajo"
                            value={page}
                            onChange={open}
                            navigation
                            options={[
                                { value: 'lots', label: 'Lotes' },
                                { value: 'chambers', label: 'Cámaras' },
                                {
                                    value: 'events',
                                    label: (
                                        <>
                                            Avisos{' '}
                                            {unread > 0 && (
                                                <span className="rounded bg-zinc-100 px-1.5 text-xs">{unread}</span>
                                            )}
                                        </>
                                    ),
                                },
                            ]}
                        />
                    </nav>
                    <button
                        onClick={refresh}
                        className="ml-auto flex items-center gap-2 py-2 text-xs text-zinc-500 hover:text-black"
                        title="Recargar datos reales y descartar cambios locales"
                        aria-label="Recargar datos reales y descartar cambios locales"
                    >
                        <RefreshCw size={15} />
                    </button>
                </div>
            </header>
            <main id="main" className="mx-auto max-w-6xl px-4 py-4 sm:px-7 lg:py-7">
                <h1 className="sr-only">{page === 'lots' ? 'Lotes' : page === 'chambers' ? 'Cámaras' : 'Avisos'}</h1>
                {page === 'lots' && (
                    <div className={workspace}>
                        <aside className="min-w-0">
                            <div className="mb-3 flex items-center justify-between gap-2">
                                <Select
                                    label="Filtrar por cámara"
                                    value={filter}
                                    onChange={setFilter}
                                    options={[
                                        { value: 'all', label: 'Todas las cámaras' },
                                        ...[
                                            ...new Set(
                                                lots.flatMap((l) => l.places).concat(filter === 'all' ? [] : [filter]),
                                            ),
                                        ]
                                            .sort()
                                            .map((id) => ({
                                                value: id,
                                                label: id === 'finished' ? 'Finalizados' : `Cámara ${id}`,
                                            })),
                                    ]}
                                />
                                <Button onClick={() => setSelected('new')}>
                                    <Plus size={14} />
                                    Nuevo lote
                                </Button>
                            </div>
                            <div className="max-h-72 overflow-y-auto lg:max-h-[72vh]">
                                <table className={table} aria-label="Lotes">
                                    <thead>
                                        <tr>
                                            <th>Lote</th>
                                            <th>Cámara</th>
                                            <th>Piezas</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {rows.map((row) => (
                                            <tr
                                                key={row.lot.id}
                                                aria-selected={selected !== 'new' && row.lot.id === lot?.id}
                                                onClick={() => setSelected(row.lot.id)}
                                            >
                                                <td>
                                                    <button className="font-mono font-medium">{row.lot.code}</button>
                                                </td>
                                                <td>
                                                    {row.places
                                                        .map((id) => (id === 'finished' ? 'Fin' : id))
                                                        .join(', ') || '—'}
                                                </td>
                                                <td>{number(row.lot.quantity)}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                    {rows.length > 0 && (
                                        <tfoot>
                                            <tr>
                                                <td>
                                                    {rows.length} {rows.length === 1 ? 'lote' : 'lotes'}
                                                </td>
                                                <td />
                                                <td>{number(rows.reduce((n, r) => n + r.lot.quantity, 0))}</td>
                                            </tr>
                                        </tfoot>
                                    )}
                                </table>
                            </div>
                        </aside>
                        {selected === 'new' ? (
                            <LotForm
                                store={store}
                                onCancel={() => setSelected('')}
                                onSave={(value) => {
                                    update((s) => ({ ...s, lots: [value, ...s.lots] }), 'Lote registrado');
                                    goLot(value.id);
                                }}
                            />
                        ) : lot ? (
                            <LotView key={lot.id} lot={lot} store={store} update={update} goChamber={goChamber} />
                        ) : (
                            <p className="p-6 text-zinc-500">Sin lotes</p>
                        )}
                    </div>
                )}
                {page === 'chambers' && chamber && (
                    <div className={workspace}>
                        <aside>
                            <Select
                                className="mb-3"
                                label="Elegir cámara"
                                value={chamber.id}
                                onChange={setSelected}
                                options={chambers.map((c) => ({ value: c.id, label: `${c.id} ${c.name}` }))}
                            />
                            <table className={table} aria-label="Cámaras">
                                <thead>
                                    <tr>
                                        <th>Cámara</th>
                                        <th>Piezas</th>
                                        <th>°C</th>
                                        <th>% HR</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {visible.map((c) => (
                                        <tr
                                            key={c.id}
                                            aria-selected={c.id === chamber.id}
                                            onClick={() => setSelected(c.id)}
                                        >
                                            <td>
                                                <button className="font-mono font-medium">{c.id}</button>
                                            </td>
                                            <td>{number(c.pieces)}</td>
                                            <td>{number(c.temperature)}</td>
                                            <td>{number(c.humidity)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </aside>
                        <ChamberView
                            key={chamber.id}
                            store={store}
                            chamberId={chamber.id}
                            goLot={goLot}
                            update={update}
                        />
                    </div>
                )}
                {page === 'events' && <Events store={store} update={update} goLot={goLot} goChamber={goChamber} />}
            </main>
            {toast && <Toast message={toast} onClose={() => setToast('')} />}
        </>
    );
}

const workspace = 'grid items-start gap-6 lg:grid-cols-[320px_minmax(0,1fr)] lg:gap-10';
const table =
    'w-full text-right text-[13px] [&_tr>*:first-child]:text-left [&_tr>*]:px-2.5 [&_th]:py-2 [&_th]:font-medium [&_th]:text-zinc-500 [&_td]:py-2 lg:[&_td]:py-3 [&_tbody_tr]:cursor-pointer [&_tbody_tr:hover]:bg-zinc-50 [&_tbody_tr[aria-selected=true]]:bg-blue-50! [&_tbody_tr[aria-selected=true]]:text-blue-700 [&_tfoot]:border-t [&_tfoot]:border-zinc-200 [&_tfoot]:font-medium [&_tfoot]:text-zinc-600';
