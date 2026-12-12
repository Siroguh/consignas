import { cursorPages, mapLimited, pages, readApi } from './api.ts';

export async function collectSnapshot() {
    const at = new Date().toISOString();
    const lots = await pages('lots');
    const chambers = await pages('chambers');
    const sensors = await pages('sensors?include_archived=true');
    const lotDetails = await mapLimited(lots, async (lot) => {
        const detail = await readApi(`lots/${lot.id}`);
        const route = await readApi(`lots/${lot.id}/route`);
        const portions = await cursorPages(`lots/${lot.id}/portions?include_consumed=true`);
        const operations: Record<string, any>[] = [];
        const setpoints: Record<string, any>[] = [];
        let beforeCommand: number | null = null,
            beforeSetpoint: number | null = null;
        let commandsDone = false,
            setpointsDone = false;
        do {
            const trace: Record<string, any> = await readApi(
                `lots/${lot.id}/trace?limit=100${beforeCommand ? `&before_command=${beforeCommand}` : ''}${beforeSetpoint ? `&before_setpoint=${beforeSetpoint}` : ''}`,
            );
            if (!commandsDone) operations.push(...trace.operations);
            if (!setpointsDone) setpoints.push(...trace.setpoints);
            beforeCommand = trace.next_before_command;
            beforeSetpoint = trace.next_before_setpoint;
            commandsDone ||= !beforeCommand;
            setpointsDone ||= !beforeSetpoint;
        } while (!commandsDone || !setpointsDone);
        return { ...detail, route, portions, operations, setpoints };
    });
    const chamberDetails = await mapLimited(
        chambers.filter((c) => c.kind !== 'terminal'),
        async (chamber) => {
            const plan = await readApi(`chambers/${chamber.id}/plan`);
            const setpointHistory = await cursorPages(`chambers/${chamber.id}/setpoint-history`, 'before');
            const manual = await cursorPages(`chambers/${chamber.id}/manual-setpoints`, 'before');
            return { ...chamber, plan, setpointHistory, manual };
        },
    );
    const sensorDetails = await mapLimited(sensors, async (sensor) => {
        const revisions = await readApi(`sensors/${sensor.id}/mappings?limit=1`);
        const revision = revisions.data[0];
        const mapping = revision ? await readApi(`sensors/${sensor.id}/mappings/${revision.revision}`) : null;
        const from = new Date(Date.parse(at) - 86400000).toISOString();
        const readings = await readApi(
            `sensors/${sensor.id}/reading-windows?from=${encodeURIComponent(from)}&to=${encodeURIComponent(at)}`,
        );
        return { ...sensor, mapping, latest: readings.data.at(-1) ?? null };
    });
    const incidentList = await cursorPages('incidents', 'before');
    const incidents = await mapLimited(
        incidentList,
        async (incident) => (await readApi(`incidents/${incident.id}`)).data,
    );
    return {
        fetchedAt: at,
        lots: lotDetails,
        chambers: chamberDetails,
        catalogue: chambers,
        sensors: sensorDetails,
        incidents,
    };
}

export async function collectReadings(sensor: number, from: string, to: string) {
    const start = Date.parse(from),
        end = Date.parse(to);
    if (
        !Number.isSafeInteger(sensor) ||
        sensor < 1 ||
        !Number.isFinite(start) ||
        !Number.isFinite(end) ||
        start >= end ||
        end > Date.now() ||
        end - start > 366 * 86400000
    ) {
        throw new Error('Selecciona un sensor y un periodo válido de hasta un año.');
    }
    const windows: { from: string; to: string }[] = [];
    for (let cursor = start; cursor < end; cursor += 30 * 86400000)
        windows.push({
            from: new Date(cursor).toISOString(),
            to: new Date(Math.min(end, cursor + 30 * 86400000)).toISOString(),
        });
    const batches = await mapLimited(
        windows,
        async (window) =>
            (
                await readApi(
                    `sensors/${sensor}/reading-windows?from=${encodeURIComponent(window.from)}&to=${encodeURIComponent(window.to)}`,
                )
            ).data,
    );
    const rows = new Map<number, Record<string, any>>();
    for (const row of batches.flat()) rows.set(row.id, row);
    return [...rows.values()]
        .sort((a, b) => a.starts_at.localeCompare(b.starts_at))
        .map((row) => ({
            id: row.id,
            from: row.starts_at,
            to: row.ends_at,
            observedAt: row.last_observed_at,
            value:
                row.mean === null || row.conflicted || row.invalid_count > 0 || !row.numeric_count
                    ? null
                    : Number(row.mean),
            minimum: row.minimum === null ? null : Number(row.minimum),
            maximum: row.maximum === null ? null : Number(row.maximum),
        }));
}
