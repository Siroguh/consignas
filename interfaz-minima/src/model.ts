const dayFormatter = new Intl.DateTimeFormat('sv-SE', {
    timeZone: 'Europe/Madrid',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
});
export const madridDate = (date: Date | string = new Date()) => dayFormatter.format(new Date(date));
export const madridMidnight = (date: string) => {
    const offset = new Intl.DateTimeFormat('en', { timeZone: 'Europe/Madrid', timeZoneName: 'shortOffset' })
        .formatToParts(new Date(`${date}T00:00:00Z`))
        .find((part) => part.type === 'timeZoneName')!.value;
    const hours = Number(offset.replace('GMT', ''));
    return new Date(Date.parse(`${date}T00:00:00Z`) - hours * 3600000).toISOString();
};
export const TODAY = madridDate();
export const NOW = `${TODAY}T${new Intl.DateTimeFormat('es-ES', { timeZone: 'Europe/Madrid', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }).format(new Date())}`;
export const STORAGE_KEY = 'consignas-interfaz-minima-real-v1';

export type Destination = { chamber: string; quantity: number; portionId?: string };
export type Movement = {
    id: string;
    source: string;
    date: string;
    destinations: Destination[];
    expected?: string;
    recordedAt: string;
    remainderId?: string;
    initialTransfer?: boolean;
    imported?: boolean;
    from?: string;
};
export type Lot = {
    id: string;
    code: string;
    date: string;
    quantity: number;
    next: string;
    movements: Movement[];
    facts?: {
        initialPortion: string;
        initialChamber: string;
        receivedOn: string;
        recordedAt: string;
        gaps: { from: string; to: string }[];
        pendingDestination: string | null;
    };
};
export type Stage = {
    days: number | null;
    tMin: number;
    tMax: number;
    hMin: number;
    hMax: number;
    tHours: number;
    hHours: number;
    name?: string;
    tMode?: string;
    hMode?: string;
};
export type Sensor = {
    id: string;
    name: string;
    metric: 'temperature' | 'humidity';
    chamber: string | null;
    value: number | null;
    observedAt: string | null;
};
export type Chamber = {
    id: string;
    name: string;
    color: string;
    temperature: number;
    humidity: number;
    plan: string;
    stages: Stage[];
    version: number;
    manual?: { tMin: number; tMax: number; hMin: number; hMax: number; reason: string; since: string };
    sensors?: Sensor[];
    temperatureAt?: string | null;
    humidityAt?: string | null;
    referenceLot?: string | null;
    planSince?: string | null;
};
export type EventKind = 'deviation' | 'manual' | 'delay' | 'correction' | 'reading' | 'plan' | 'note';
export type LogEvent = {
    id: string;
    kind: EventKind;
    date: string;
    title: string;
    detail: string;
    lots: string[];
    chamber?: string;
    read?: boolean;
    resolved?: boolean;
    revision?: string;
    imported?: boolean;
    factStatus?: string;
    metric?: string;
    recordedAt?: string;
    summary?: string;
    incident?: boolean;
    setpointKey?: string;
};
export type Reading = {
    id: string;
    chamber: string;
    date: string;
    temperature: number;
    humidity: number;
    lots: string[];
};
export type Store = {
    lots: Lot[];
    chambers: Chamber[];
    events: LogEvent[];
    readings: Reading[];
    source?: { fetchedAt: string };
    sensors?: Sensor[];
};
export type Portion = { id: string; chamber: string; quantity: number; since: string; path: string[] };
export type Stay = Portion & { until: string };

export function addDays(date: string, days: number) {
    const parsed = new Date(`${date}T12:00:00Z`);
    parsed.setUTCDate(parsed.getUTCDate() + days);
    return parsed.toISOString().slice(0, 10);
}
export const daysBetween = (a: string, b = TODAY) =>
    Math.round((Date.parse(`${b}T12:00Z`) - Date.parse(`${a}T12:00Z`)) / 86400000);
export const age = (lot: Lot) => daysBetween(lot.date) + 1;
export const number = (value: number | null | undefined) =>
    typeof value === 'number' && Number.isFinite(value)
        ? value.toLocaleString('es-ES', { maximumFractionDigits: 1 })
        : '—';
export const rangeLabel = (min: number, max: number) => (min === max ? number(min) : `${number(min)}–${number(max)}`);
export const timeLabel = (value: string) =>
    new Date(value).toLocaleTimeString('es-ES', { timeZone: 'Europe/Madrid', hour: '2-digit', minute: '2-digit' });
export const dateLabel = (date: string, year = false) =>
    new Date(`${date.includes('Z') || /[+-]\d\d:\d\d$/.test(date) ? madridDate(date) : date.slice(0, 10)}T12:00Z`)
        .toLocaleDateString('es-ES', { day: 'numeric', month: 'short', ...(year ? { year: 'numeric' } : {}) })
        .replace('.', '');
export const uid = () => crypto.randomUUID();

export function stayDays(stays: { since: string; until: string }[]) {
    const intervals = [...stays].sort((a, b) => a.since.localeCompare(b.since));
    let total = 0;
    let end = '';
    for (const interval of intervals) {
        const start = interval.since > end ? interval.since : end;
        if (interval.until > start) total += daysBetween(start, interval.until);
        if (interval.until > end) end = interval.until;
    }
    return total;
}

// Replaying the declared branches keeps a correction from silently inventing a source.
export function route(lot: Lot, at = TODAY): { portions: Portion[]; stays: Stay[] } {
    if (!Number.isInteger(lot.quantity) || lot.quantity < 1)
        throw new Error('Introduce un número entero de piezas mayor que cero.');
    if (!lot.date || lot.date > TODAY) throw new Error('La recepción debe tener una fecha válida, no futura.');
    if ((!lot.next || lot.next === '102') && !lot.facts)
        throw new Error('Elige una cámara siguiente distinta de la 102.');
    const portions: Portion[] = [];
    const stays: Stay[] = [];
    if (lot.date > at) return { portions, stays };
    const initial: Portion = {
        id: lot.facts?.initialPortion ?? `${lot.id}:receipt`,
        chamber: lot.facts?.initialChamber ?? '102',
        quantity: lot.quantity,
        since: lot.facts?.receivedOn ?? lot.date,
        path: [lot.facts?.initialChamber ?? '102'],
    };
    const transition = addDays(lot.date, 15);
    if (lot.facts || transition > at) portions.push(initial);
    else {
        stays.push({ ...initial, until: transition });
        portions.push({
            id: `${lot.id}:initial`,
            chamber: lot.next,
            quantity: lot.quantity,
            since: transition,
            path: ['102', lot.next],
        });
    }
    const moves = [...lot.movements].sort((a, b) => a.date.localeCompare(b.date));
    for (const move of moves) {
        if (move.date > TODAY) throw new Error('Solo se pueden registrar movimientos ya realizados.');
        if (move.date > at) continue;
        const source = portions.find((p) => p.id === move.source);
        if (!source || move.date < source.since)
            throw new Error(
                'Esta fecha deja un movimiento posterior sin su porción de origen. Revisa primero ese movimiento.',
            );
        if (source.chamber === '102' && !move.initialTransfer)
            throw new Error('La salida de recepción se calcula automáticamente a los 15 días.');
        if (source.chamber === 'finished') throw new Error('Una porción finalizada no se puede trasladar.');
        if (!move.destinations.length) throw new Error('Indica al menos una cámara de destino.');
        const total = move.destinations.reduce((sum, d) => sum + d.quantity, 0);
        if (move.destinations.some((d) => !Number.isInteger(d.quantity) || d.quantity <= 0))
            throw new Error('Las piezas deben ser números enteros mayores que cero.');
        if (move.destinations.some((d) => d.chamber === source.chamber || d.chamber === '102'))
            throw new Error('El destino debe ser distinto del origen y de recepción.');
        if (new Set(move.destinations.map((d) => d.chamber)).size !== move.destinations.length)
            throw new Error('Agrupa las piezas de cada destino en una sola fila.');
        if (total > source.quantity) throw new Error(`Solo hay ${source.quantity} piezas disponibles en esa porción.`);
        stays.push({ ...source, quantity: total, until: move.date });
        source.quantity -= total;
        for (const destination of move.destinations) {
            portions.push({
                id: destination.portionId ?? `${move.id}:${destination.chamber}`,
                ...destination,
                since: move.date,
                path: [...source.path, destination.chamber],
            });
        }
        if (source.quantity === 0) portions.splice(portions.indexOf(source), 1);
        else if (move.remainderId) source.id = move.remainderId;
    }
    if (lot.facts?.gaps.length) {
        const knownStays: Stay[] = [];
        for (const stay of [...stays, ...portions.map((p) => ({ ...p, until: at }))]) {
            let intervals = [{ ...stay }];
            for (const gap of lot.facts.gaps)
                intervals = intervals.flatMap((interval) => {
                    if (gap.to <= interval.since || gap.from >= interval.until) return [interval];
                    return [
                        interval.since < gap.from ? { ...interval, until: gap.from } : null,
                        gap.to < interval.until ? { ...interval, since: gap.to } : null,
                    ].filter((s): s is Stay => s !== null);
                });
            knownStays.push(...intervals);
        }
        const current = lot.facts.gaps.some((gap) => gap.from <= at && at < gap.to)
            ? []
            : portions.map((portion) => ({
                  ...portion,
                  since: lot
                      .facts!.gaps.filter((gap) => gap.to > portion.since && gap.to <= at)
                      .reduce((since, gap) => (gap.to > since ? gap.to : since), portion.since),
              }));
        return {
            portions: current,
            stays: knownStays.filter((s) => !current.some((p) => p.id === s.id && s.until === at)),
        };
    }
    return { portions, stays };
}

export function stageFor(chamber: Chamber, lotAge: number) {
    let start = 1;
    for (let index = 0; index < chamber.stages.length; index++) {
        const stage = chamber.stages[index];
        if (stage.days === null || lotAge < start + stage.days)
            return { ...stage, index, start, end: stage.days === null ? null : start + stage.days - 1 };
        start += stage.days;
    }
    return {
        days: null,
        tMin: NaN,
        tMax: NaN,
        hMin: NaN,
        hMax: NaN,
        tHours: NaN,
        hHours: NaN,
        index: -1,
        start: 1,
        end: null,
    };
}

export function occupants(store: Store, chamber: string, at = TODAY) {
    return store.lots
        .flatMap((lot) => {
            const portions = route(lot, at).portions.filter((p) => p.chamber === chamber);
            return portions.length ? [{ lot, quantity: portions.reduce((n, p) => n + p.quantity, 0) }] : [];
        })
        .sort((a, b) => a.lot.date.localeCompare(b.lot.date));
}

const stages = (t: number, h: number): Stage[] => [
    { days: 15, tMin: t - 1, tMax: t + 1, hMin: h + 6, hMax: h + 12, tHours: 8, hHours: 8 },
    { days: 30, tMin: t, tMax: t + 2, hMin: h, hMax: h + 6, tHours: 8, hHours: 8 },
    { days: null, tMin: t + 2, tMax: t + 4, hMin: h - 4, hMax: h + 2, tHours: 8, hHours: 8 },
];

export const seed: Store = {
    lots: [
        {
            id: 'l91',
            code: 'J-26-091',
            date: '2026-11-01',
            quantity: 480,
            next: '103',
            movements: [
                {
                    id: 'm91',
                    source: 'l91:initial',
                    date: '2026-12-04',
                    destinations: [{ chamber: '104', quantity: 160 }],
                    recordedAt: '2026-12-04T09:10',
                },
            ],
        },
        { id: 'l89', code: 'J-26-089', date: '2026-10-18', quantity: 360, next: '105', movements: [] },
        { id: 'l92', code: 'J-26-092', date: '2026-11-09', quantity: 420, next: '103', movements: [] },
        { id: 'l93', code: 'J-26-093', date: '2026-11-22', quantity: 280, next: '104', movements: [] },
        { id: 'l94', code: 'J-26-094', date: '2026-12-05', quantity: 500, next: '103', movements: [] },
    ],
    chambers: [
        {
            id: '102',
            name: 'Recepción',
            color: '#b3bbaa',
            temperature: 2.8,
            humidity: 81.2,
            plan: 'Recepción',
            version: 1,
            stages: stages(2, 78),
        },
        {
            id: '103',
            name: 'Secado inicial',
            color: '#6f855d',
            temperature: 4.2,
            humidity: 81.4,
            plan: 'Secado progresivo',
            version: 3,
            stages: stages(3, 72),
        },
        {
            id: '104',
            name: 'Secado lento',
            color: '#a09578',
            temperature: 8.1,
            humidity: 71.2,
            plan: 'Secado lento',
            version: 2,
            stages: stages(7, 68),
        },
        {
            id: '105',
            name: 'Maduración',
            color: '#859eaa',
            temperature: 14.3,
            humidity: 65.8,
            plan: 'Maduración',
            version: 2,
            stages: stages(11, 66),
        },
        {
            id: '108',
            name: 'Producto terminado',
            color: '#9e9caa',
            temperature: 16.1,
            humidity: 64.5,
            plan: 'Conservación',
            version: 1,
            stages: stages(13, 64),
        },
    ],
    events: [
        {
            id: 'e1',
            kind: 'deviation',
            date: '2026-12-12T09:10',
            title: 'Humedad fuera de rango',
            detail: '81,4 % HR · el plan admite 72–78 %. Más de 8 horas continuas desde las 01:10. Afecta a 740 piezas de 2 lotes.',
            lots: ['l91', 'l92'],
            chamber: '103',
            read: false,
        },
        {
            id: 'e2',
            kind: 'manual',
            date: '2026-12-08T11:20',
            title: 'Consigna manual de temperatura',
            detail: 'Se aplicaron 6–8 °C en lugar de 7–9 °C. Motivo: ajuste tras la entrada del lote. Retirada el 9 dic a las 08:00; se retomó el plan.',
            lots: ['l91', 'l93'],
            chamber: '104',
            resolved: true,
            read: true,
        },
        {
            id: 'e3',
            kind: 'delay',
            date: '2026-12-02T10:00',
            title: 'Cambio de consigna con retraso',
            detail: 'El cambio a 13–15 °C estaba previsto el 1 dic a las 00:00. Se aplicó el 2 dic a las 10:00: 34 horas después.',
            lots: ['l89'],
            chamber: '105',
            read: false,
            resolved: true,
        },
    ],
    readings: [],
};

export function loadStore(): Store {
    try {
        const saved = localStorage.getItem(STORAGE_KEY);
        if (saved) {
            const store: Store = JSON.parse(saved);
            if (
                store.lots.length &&
                store.chambers.length &&
                Array.isArray(store.events) &&
                Array.isArray(store.readings)
            ) {
                store.lots.forEach((lot) => route(lot));
                return store;
            }
        }
    } catch {
        /* An incompatible local draft falls back to the demonstration. */
    }
    return structuredClone(seed);
}
