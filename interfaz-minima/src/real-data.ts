import {
    type Chamber,
    type LogEvent,
    type Lot,
    type Sensor,
    type Stage,
    type Store,
    madridDate,
    number,
    rangeLabel,
    route,
} from './model';

type Row = Record<string, any>;
export type Snapshot = {
    fetchedAt: string;
    lots: Row[];
    chambers: Row[];
    catalogue: Row[];
    sensors: Row[];
    incidents: Row[];
};

const colors = ['#6f855d', '#a09578', '#859eaa', '#9e9caa', '#b3bbaa'];
const numeric = (value: unknown) =>
    value === null || value === undefined || value === '' || !Number.isFinite(Number(value)) ? NaN : Number(value);
const limits = (value: Row) => ({
    tMin: numeric(value.temperature_min),
    tMax: numeric(value.temperature_max),
    hMin: numeric(value.humidity_min),
    hMax: numeric(value.humidity_max),
});

export function adaptSnapshot(snapshot: Snapshot): Store {
    const chamberCodes = new Map<number, string>(
        snapshot.catalogue.map((c) => [c.id, c.kind === 'terminal' ? 'finished' : c.code.split('-').at(-1)]),
    );
    const chamberCode = (id: number) => {
        const code = chamberCodes.get(id);
        if (!code) throw new Error(`No se encontró la cámara ${id} en el catálogo real.`);
        return code;
    };
    const sensors: Sensor[] = snapshot.sensors.map((sensor) => ({
        id: String(sensor.id),
        name: sensor.name,
        metric: sensor.metric,
        chamber: sensor.mapping?.intervals?.length ? chamberCode(sensor.mapping.intervals.at(-1).chamber_id) : null,
        value:
            sensor.latest &&
            !sensor.latest.conflicted &&
            sensor.latest.invalid_count === 0 &&
            sensor.latest.numeric_count > 0
                ? numeric(sensor.latest.mean)
                : null,
        observedAt: sensor.latest?.last_observed_at ?? null,
    }));
    const lots: Lot[] = snapshot.lots.map((detail) => {
        const original = detail.data;
        const receipt = detail.portions.find((p: Row) => p.parent_id === null);
        if (!receipt) throw new Error(`Falta la porción inicial del lote ${original.code}.`);
        const aliases = new Map<string, string>();
        const movements: Lot['movements'] = [];
        for (const move of [...detail.route.movements].sort(
            (a: Row, b: Row) => a.occurred_on.localeCompare(b.occurred_on) || a.movement_id - b.movement_id,
        )) {
            const source = aliases.get(String(move.input_portion_id)) ?? String(move.input_portion_id);
            if (move.status === 'cancelled') {
                for (const output of move.outputs ?? []) aliases.set(String(output.id), source);
                continue;
            }
            const trace = detail.operations.find((op: Row) => op.id === move.movement_id);
            movements.push({
                id: String(move.movement_id),
                source,
                date: move.occurred_on,
                recordedAt: trace?.recorded_at ?? '',
                imported: true,
                initialTransfer: detail.intake?.movement_id === move.movement_id,
                from: chamberCode(
                    detail.portions.find((p: Row) => p.id === move.input_portion_id)?.chamber_id ?? receipt.chamber_id,
                ),
                destinations: (move.outputs ?? [])
                    .filter((p: Row) => p.branch === 'moved')
                    .map((p: Row) => ({
                        chamber: chamberCode(p.chamber_id),
                        quantity: numeric(p.quantity),
                        portionId: String(p.id),
                    })),
                remainderId: move.outputs?.find((p: Row) => p.branch === 'remainder')?.id?.toString(),
            });
        }
        const lot: Lot = {
            id: String(original.id),
            code: original.code,
            date: original.created_on,
            quantity: numeric(original.initial_quantity),
            next: detail.intake?.destination_id ? chamberCode(detail.intake.destination_id) : '',
            movements,
            facts: {
                initialPortion: String(receipt.id),
                initialChamber: chamberCode(receipt.chamber_id),
                receivedOn: receipt.occurred_on,
                recordedAt:
                    detail.intake?.recorded_at ??
                    detail.operations.find((op: Row) => op.kind === 'receive')?.recorded_at ??
                    '',
                gaps: detail.history_knowledge?.gaps ?? [],
                pendingDestination:
                    detail.intake?.status === 'pending' ? chamberCode(detail.intake.destination_id) : null,
            },
        };
        const calculated = route(lot, madridDate(snapshot.fetchedAt)).portions;
        const totals = (parts: { chamber: string; quantity: number }[]) =>
            [
                ...parts.reduce(
                    (map, p) => map.set(p.chamber, (map.get(p.chamber) ?? 0) + p.quantity),
                    new Map<string, number>(),
                ),
            ].sort(([a], [b]) => a.localeCompare(b));
        const actual = detail.portions
            .filter((p: Row) => p.consumed_by === null)
            .map((p: Row) => ({ chamber: chamberCode(p.chamber_id), quantity: numeric(p.quantity) }));
        if (JSON.stringify(totals(calculated)) !== JSON.stringify(totals(actual)))
            throw new Error(`El recorrido del lote ${lot.code} necesita una revisión antes de representarlo.`);
        return lot;
    });
    const chambers: Chamber[] = snapshot.chambers
        .map((c, index) => {
            const code = chamberCode(c.id);
            const assigned = sensors.filter((sensor) => sensor.chamber === code);
            const latest = (metric: Sensor['metric']) =>
                assigned.filter((s) => s.metric === metric).sort((a, b) => Number(a.id) - Number(b.id))[0];
            const version = c.plan.current_version;
            const latestControl = [...c.setpointHistory].sort((a: Row, b: Row) => b.revision - a.revision)[0]?.snapshot;
            const currentManual = c.manual.find((manual: Row) => manual.id === latestControl?.active_manual_id);
            return {
                id: code,
                name: c.name.replace(new RegExp(`^${code}\\s+`), ''),
                color: colors[index % colors.length],
                temperature: latest('temperature')?.value ?? NaN,
                humidity: latest('humidity')?.value ?? NaN,
                temperatureAt: latest('temperature')?.observedAt,
                humidityAt: latest('humidity')?.observedAt,
                plan: c.plan.plan?.name ?? 'Sin plan asignado',
                version: version?.revision ?? 0,
                sensors: assigned,
                referenceLot: latestControl?.reference_lot_id?.toString() ?? null,
                planSince: c.plan.assignment?.starts_at ?? null,
                stages: (version?.steps ?? []).map((step: Row): Stage => ({
                    days: step.duration_days,
                    name: step.name,
                    ...limits(step),
                    tHours: numeric(step.rules.find((r: Row) => r.metric === 'temperature')?.duration_hours),
                    hHours: numeric(step.rules.find((r: Row) => r.metric === 'humidity')?.duration_hours),
                    tMode: step.rules.find((r: Row) => r.metric === 'temperature')?.mode,
                    hMode: step.rules.find((r: Row) => r.metric === 'humidity')?.mode,
                })),
                manual: currentManual
                    ? { ...limits(currentManual.limits), reason: currentManual.reason, since: currentManual.starts_on }
                    : undefined,
            };
        })
        .sort((a, b) => Number(a.id) - Number(b.id));
    const events = new Map<string, LogEvent>();
    for (const incident of snapshot.incidents) {
        const kind =
            incident.category === 'measured_deviation'
                ? 'deviation'
                : incident.category?.includes('setpoint')
                  ? 'manual'
                  : incident.category?.includes('delay')
                    ? 'delay'
                    : 'note';
        const evidence = incident.deviation?.details;
        const duration = evidence?.duration_microseconds ? number(evidence.duration_microseconds / 3600000000) : null;
        const mismatch = incident.category === 'setpoint_mismatch';
        const differences = (incident.findings ?? []).flatMap((finding: Row) => {
            if (!finding.applied_limits || !finding.expected_limits) return [];
            const applied = limits(finding.applied_limits),
                expected = limits(finding.expected_limits);
            return [
                [rangeLabel(applied.tMin, applied.tMax), rangeLabel(expected.tMin, expected.tMax), '°C'],
                [rangeLabel(applied.hMin, applied.hMax), rangeLabel(expected.hMin, expected.hMax), '% HR'],
            ]
                .filter(([a, b]) => a !== b)
                .map(([a, b, unit]) => `Consigna ${a} ${unit}, plan ${b} ${unit}`);
        });
        events.set(`incident-${incident.id}`, {
            id: `incident-${incident.id}`,
            kind,
            date: incident.occurred_on ?? madridDate(incident.recorded_at),
            recordedAt: incident.recorded_at,
            title: incident.title,
            detail:
                mismatch && differences.length
                    ? [...new Set(differences)].join('; ')
                    : `${duration ? `Umbral: ${duration} h. ` : ''}${incident.description}${evidence?.assumed_microseconds > 0 ? ` Incluye ${number(evidence.assumed_microseconds / 3600000000)} h sin cobertura de lecturas.` : ''}`,
            lots: incident.lots.map((lot: Row) => String(lot.id)),
            chamber: incident.chamber_id ? chamberCode(incident.chamber_id) : undefined,
            incident: true,
            read: incident.status !== 'open',
            resolved: incident.fact_status !== 'active',
            factStatus: incident.fact_status,
            imported: true,
            metric: evidence?.metric,
            summary: duration
                ? `Umbral ${duration} h${evidence?.assumed_microseconds > 0 ? ` · ${number(evidence.assumed_microseconds / 3600000000)} h sin datos` : ''}`
                : undefined,
        });
    }
    for (const detail of snapshot.lots) {
        for (const op of detail.operations) {
            const owner = op.receipt?.lot_id ?? op.payload?.lot_id;
            if (owner !== detail.data.id || !['correct_lot', 'correct_movement', 'history_knowledge'].includes(op.kind))
                continue;
            events.set(`command-${op.id}`, {
                id: `command-${op.id}`,
                kind: op.kind === 'history_knowledge' ? 'note' : 'correction',
                date: op.recorded_at,
                title:
                    op.kind === 'correct_lot'
                        ? 'Ficha del lote corregida'
                        : op.kind === 'correct_movement'
                          ? 'Movimiento corregido'
                          : 'Historia del lote confirmada',
                detail: op.reason,
                lots: [String(owner)],
                imported: true,
                revision:
                    op.kind === 'correct_movement'
                        ? `Fecha efectiva: ${op.occurred_on} · destino ${chamberCode(op.payload.input.destination_id)} · ${op.payload.input.quantity} piezas`
                        : undefined,
            });
        }
    }
    for (const c of snapshot.chambers) {
        for (const point of c.setpointHistory) {
            const participating = (point.snapshot?.participants ?? []).map((p: Row) => String(p.lot_id));
            const applied = point.snapshot?.applied;
            if (!applied || !participating.length) continue;
            const manual = c.manual.find((item: Row) => item.id === point.snapshot.active_manual_id);
            events.set(`setpoint-${point.id}`, {
                id: `setpoint-${point.id}`,
                kind: point.snapshot.active_manual_id ? 'manual' : 'plan',
                date: point.effective_on ?? madridDate(point.recorded_at),
                recordedAt: point.recorded_at,
                title: point.snapshot.active_manual_id ? 'Consigna manual registrada' : 'Consigna aplicada en cámara',
                detail: manual?.reason ?? '',
                setpointKey: JSON.stringify([point.snapshot.active_manual_id, limits(applied)]),
                lots: participating,
                chamber: chamberCode(c.id),
                imported: true,
                summary: `${rangeLabel(numeric(applied.temperature_min), numeric(applied.temperature_max))} °C   ${rangeLabel(numeric(applied.humidity_min), numeric(applied.humidity_max))} %`,
            });
        }
    }
    return {
        lots,
        chambers,
        events: [...events.values()],
        readings: [],
        source: { fetchedAt: snapshot.fetchedAt },
        sensors,
    };
}

export async function fetchRealStore(signal?: AbortSignal): Promise<Store> {
    const response = await fetch('/prototype-api/snapshot', { signal, cache: 'no-store' });
    const data = await response.json();
    if (!response.ok) throw new Error(data.error ?? 'No se pudieron leer los datos reales.');
    return adaptSnapshot(data);
}
