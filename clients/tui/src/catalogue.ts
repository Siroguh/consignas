import type { Api, Chamber } from './api';
import { change, choice, edit, initialRoom, positive, select, text } from './operations';
import { cell, col, key, line, metric, occupancy, section, stat, table, type Sheet, type Detail } from './views';
import { chamberHistory, instant } from './history';
import { sensorHistory, sources } from './diagnostics';

type Sensor = Pick<Chamber, 'id' | 'name' | 'archived_at' | 'catalogue_revision'> & {
    metric: string;
    entity_key: string;
};
type Resource = 'chambers' | 'sensors';
type Mapping = {
    chamber_id: number;
    position: number;
    starts_at: string | null;
    ends_at: string | null;
    certainty: string;
    evidence_note: string;
};
export type MappingPage = {
    kind: 'mapping';
    id: number;
    draft?: { revision: number; intervals: Mapping[]; name: string };
};

export function createResource(resource: Resource) {
    return edit('catalogue', async (api) => {
        const name = text('Nombre', '', 255);
        if (resource === 'chambers') {
            const code = text('Código', '', 255),
                kind = select('Tipo', { chamber: 'Cámara', storage: 'Almacén' });
            return change(api, 'Nueva ubicación', '/chambers', [code, name, kind], () => ({
                code: code.value,
                name: name.value,
                kind: kind.value,
            }));
        }
        const sources = await api.pages<{ id: number; name: string }>('/sources');
        if (!sources.length) throw Error('No hay fuentes activas.');
        const source = choice('Fuente', sources, sources.length === 1 ? sources[0]!.id : ''),
            entity = text('Entidad', 'sensor.', 255);
        entity.validate = (v) => {
            if (!v.startsWith('sensor.') || v.length < 8) throw Error('Entidad no válida: sensor.nombre');
        };
        const kind = select('Magnitud', { temperature: 'Temperatura', humidity: 'Humedad' });
        return change(api, 'Nuevo sensor', '/sensors', [source, entity, kind, name], () => ({
            source_id: Number(source.value),
            entity_key: entity.value,
            metric: kind.value,
            name: name.value,
        }));
    });
}

export function rename(resource: Resource, id: number) {
    return edit('catalogue', async (api) => {
        const path = `/${resource}/${id}` as const;
        const item =
            resource === 'chambers' ? await api.get<Chamber>(path) : (await api.get<{ data: Sensor }>(path)).data;
        const name = text('Nombre', item.name, 255);
        return change(
            api,
            `Renombrar · ${item.name}`,
            path,
            [name],
            () => ({ expected_revision: item.catalogue_revision, name: name.value }),
            [{ label: 'Nombre', text: item.name }],
            'PATCH',
        );
    });
}

function archive(resource: Resource, item: Chamber | Sensor) {
    const restore = !!item.archived_at;
    return edit('catalogue', async (api) => {
        if (resource === 'chambers' && !restore) {
            const { chambers } = await occupancy(api);
            const room = chambers.find((c) => c.id === item.id);
            if (!room) throw Error('Actualiza el catálogo de ubicaciones.');
            if (room.lots.length || room.state?.reference_lot_id || room.state?.active_manual_id)
                throw Error('La ubicación aún tiene lotes o una consigna activa.');
            if (chambers.some((c) => c.lots.some((l) => l.intake?.destination_id === item.id)))
                throw Error('Hay traslados automáticos pendientes a esta cámara.');
        }
        return change(
            api,
            `${restore ? 'Restaurar' : 'Archivar'} · ${item.name}`,
            `/${resource}/${item.id}/archive`,
            [],
            () => ({ expected_revision: item.catalogue_revision }),
            [{ label: resource === 'chambers' ? 'Ubicación' : 'Sensor', text: item.name }],
            restore ? 'DELETE' : 'POST',
        );
    });
}

export function assign(id: number) {
    return edit('catalogue', async (api) => {
        const path = `/sensors/${id}` as const;
        const { data, current_mapping_revision } = await api.get<{
            data: Sensor;
            current_mapping_revision: number | null;
        }>(path);
        if (data.archived_at) throw Error('Restaura el sensor antes de cambiar la asignación.');
        const revision = current_mapping_revision ?? 0;
        const intervals = revision
            ? (await api.get<{ intervals: Mapping[] }>(`${path}/mappings/${revision}`)).intervals
            : [];
        const previous = intervals[0];
        if (intervals.length > 1 || previous?.starts_at || previous?.ends_at || previous?.certainty === 'uncertain')
            throw Error('Esta asignación tiene historial temporal y no admite sustitución fija.');
        const room = choice(
            'Ubicación fija',
            api.chambers.filter((c) => c.kind !== 'terminal' && !c.archived_at),
            previous?.chamber_id,
        );
        const position = positive('Posición', String(previous?.position ?? 1), false, 2147483647);
        const certainty = select(
            'Procedencia',
            { recorded: 'Registrada', confirmed: 'Confirmada' },
            previous?.certainty,
        );
        const evidence = text('Evidencia');
        return change(
            api,
            `Asignación fija · ${data.name}`,
            `${path}/mappings`,
            [room, position, certainty, evidence],
            () => ({
                expected_revision: revision,
                intervals: [
                    {
                        chamber_id: Number(room.value),
                        position: Number(position.value),
                        certainty: certainty.value,
                        evidence_note: evidence.value,
                        starts_at: null,
                        ends_at: null,
                    },
                ],
            }),
            [
                { label: 'Entidad', text: data.entity_key },
                { label: 'Cámara', text: previous ? api.chamber(previous.chamber_id) : 'Sin asignar' },
                ...(previous ? [{ label: 'Evidencia', text: previous.evidence_note }] : []),
                { label: 'Vigencia', text: 'Fija · todo el historial', tone: 'temperature' },
            ],
        );
    });
}

function microseconds(value: string) {
    const fraction = value.match(/\.(\d+)/)?.[1] ?? '';
    return BigInt(Date.parse(value)) * 1000n + BigInt(fraction.padEnd(6, '0').slice(3, 6));
}
function validateIntervals(intervals: Mapping[]) {
    if (intervals.length > 1000) throw Error('Máximo de 1000 periodos.');
    const sorted = intervals.slice().sort((a, b) => {
        if (!a.starts_at) return b.starts_at ? -1 : 0;
        return !b.starts_at ? 1 : Number(microseconds(a.starts_at) - microseconds(b.starts_at));
    });
    for (const [i, m] of sorted.entries()) {
        const previous = sorted[i - 1];
        if (!m.starts_at && m.certainty === 'uncertain') throw Error('La evidencia incierta requiere inicio.');
        if (sorted.length === 1 && m.starts_at && !m.ends_at && m.certainty !== 'uncertain')
            throw Error('Un único periodo con inicio confirmado o registrado requiere fin.');
        if (m.starts_at && m.ends_at && microseconds(m.starts_at) >= microseconds(m.ends_at))
            throw Error('El fin debe ser posterior al inicio.');
        if (
            previous &&
            (!previous.ends_at || !m.starts_at || microseconds(previous.ends_at) > microseconds(m.starts_at))
        )
            throw Error('Se solapan periodos de asignación.');
    }
    return sorted;
}
export async function mapping(api: Api, page: MappingPage): Promise<Sheet> {
    const path = `/sensors/${page.id}` as const;
    if (!page.draft) {
        const { data, current_mapping_revision } = await api.get<{
            data: Sensor;
            current_mapping_revision: number | null;
        }>(path);
        const revision = current_mapping_revision ?? 0;
        const previous = revision
            ? (await api.get<{ intervals: Mapping[] }>(`${path}/mappings/${revision}`)).intervals
            : [];
        const intervals = previous.map(({ chamber_id, position, certainty, evidence_note, starts_at, ends_at }) => ({
            chamber_id,
            position,
            certainty,
            evidence_note,
            starts_at,
            ends_at,
        }));
        page.draft = { revision, intervals, name: data.name };
    }
    const { revision, intervals, name } = page.draft;
    const describe = (m: Mapping): Detail[] => [
        { label: api.chamber(m.chamber_id), text: `Posición ${m.position} · ${m.certainty}` },
        { label: 'Vigencia', text: `${m.starts_at ?? 'Sin inicio'} → ${m.ends_at ?? 'Sin fin'}` },
        { label: 'Evidencia', text: m.evidence_note },
    ];
    const period = (index: number, remove = false) =>
        edit('catalogue', (api) => {
            const m = intervals[index];
            const room = choice(
                'Ubicación',
                api.chambers
                    .filter((c) => c.kind !== 'terminal')
                    .map((c) => ({ id: c.id, name: c.name + (c.archived_at ? ' · Archivada' : '') })),
                m?.chamber_id,
            );
            const position = positive('Posición', String(m?.position ?? 1), false, 2147483647);
            const start = instant('Inicio', m?.starts_at ?? '', true),
                end = instant('Fin excluido', m?.ends_at ?? '', true);
            const certainty = select(
                'Procedencia',
                { recorded: 'Registrada', confirmed: 'Confirmada', uncertain: 'Incierta' },
                m?.certainty ?? 'recorded',
            );
            const note = text('Evidencia', m?.evidence_note);
            return {
                title: `${remove ? 'Quitar' : m ? 'Editar' : 'Añadir'} periodo · ${name}`,
                local: 'save',
                context: m ? describe(m) : [],
                fields: remove
                    ? [select('Retirar del borrador', { yes: 'Quitar este periodo' })]
                    : [room, position, start, end, certainty, note],
                check() {
                    if (remove) return;
                    if (certainty.value === 'uncertain' && !start.value)
                        throw Error('Indica el inicio del periodo incierto.');
                    if (start.value && end.value && microseconds(start.value) >= microseconds(end.value))
                        throw Error('El fin debe ser posterior al inicio.');
                },
                submit: async () => {
                    if (remove) intervals.splice(index, 1);
                    else
                        intervals[index] = {
                            chamber_id: Number(room.value),
                            position: Number(position.value),
                            certainty: certainty.value,
                            evidence_note: note.value,
                            starts_at: start.value || null,
                            ends_at: end.value || null,
                        };
                    return { local: true };
                },
            };
        });
    const publish = (unlink: boolean) =>
        edit('catalogue', (api) => {
            const next = unlink ? [] : validateIntervals(intervals);
            return change(
                api,
                `${next.length ? 'Publicar asignaciones' : 'Desvincular completamente'} · ${name}`,
                `${path}/mappings`,
                [],
                () => ({ expected_revision: revision, intervals: next }),
                [
                    { label: 'Sustituye', text: `Revisión ${revision} completa` },
                    ...(next.length
                        ? next.flatMap(describe)
                        : [{ text: 'Quedará sin asignación en todo el historial.', warn: true }]),
                ],
            );
        });
    const rows = intervals.map((m, i) => ({
        ...line(
            String(i),
            `${api.chamber(m.chamber_id)} · ${m.position} · ${m.starts_at ?? '−∞'} → ${m.ends_at ?? '+∞'}`,
            period(i),
            describe(m),
        ),
        keys: [key('x', 'Quitar periodo', period(i, true))],
    }));
    return {
        title: `Asignación avanzada · ${name} · r${revision}`,
        rows,
        empty: 'Sin periodos',
        detailTitle: 'Borrador temporal',
        detail: [{ text: 'Los huecos quedan sin asignar. Al salir se descartan los cambios sin publicar.' }],
        keys: [
            ...(intervals.length < 1000 ? [key('a', 'Añadir periodo', period(intervals.length))] : []),
            ...(intervals.length ? [key('p', 'Publicar periodos', publish(false))] : []),
            key('d', 'Desvincular completamente', publish(true)),
        ],
    };
}

export async function catalogue(api: Api, resource: Resource): Promise<Sheet> {
    const rooms = resource === 'chambers';
    const items: (Chamber | Sensor)[] = rooms
        ? (await api.pages<Chamber>('/chambers', { include_archived: true })).filter((c) => c.kind !== 'terminal')
        : await api.pages<Sensor>('/sensors', { include_archived: true });
    const archived = items.filter((c) => c.archived_at);
    return {
        title: `▦ Catálogo · ${rooms ? 'Ubicaciones' : 'Sensores'}`,
        detailTitle: 'Ficha de catálogo',
        stats: [
            stat('Activos', items.length - archived.length, { jump: items.find((i) => !i.archived_at)?.id.toString() }),
            stat('Archivados', archived.length, { jump: archived[0]?.id.toString() }),
            stat(rooms ? 'Sensores' : 'Ubicaciones', '→', {
                target: { kind: 'catalogue', resource: rooms ? 'sensors' : 'chambers' },
            }),
        ],
        keys: [
            ...(!rooms ? [key('o', 'Fuentes y procesamiento', sources())] : []),
            key('a', rooms ? 'Nueva ubicación' : 'Nuevo sensor', createResource(resource)),
            key('g', rooms ? 'Sensores' : 'Ubicaciones', {
                kind: 'catalogue',
                resource: rooms ? 'sensors' : 'chambers',
            }),
        ],
        columns: [col('Nombre'), col('Tipo', 12, true), col('Estado', 10), col('Revisión', 8, true)],
        rows: items.map((item) => {
            const code = 'code' in item ? item.code : item.entity_key;
            const kind = 'kind' in item ? (item.kind === 'storage' ? 'Almacén' : 'Cámara') : metric(item.metric);
            const detail = [
                section(kind),
                { label: 'Nombre', text: item.name },
                { label: 'Código', text: code },
                { label: 'Revisión', text: String(item.catalogue_revision) },
            ];
            const keys = [key('e', 'Renombrar', rename(resource, item.id))];
            keys.push(
                key('y', 'Historial y diagnóstico', 'kind' in item ? chamberHistory(item.id) : sensorHistory(item)),
            );
            if (!rooms) keys.push(key('t', 'Asignación avanzada', { kind: 'mapping', id: item.id }));
            if (item.archived_at || code !== initialRoom)
                keys.push(key('x', item.archived_at ? 'Restaurar' : 'Archivar', archive(resource, item)));
            if (!rooms && !item.archived_at) keys.push(key('v', 'Asignación fija', assign(item.id)));
            return table(
                {
                    ...line(
                        String(item.id),
                        item.name,
                        item.archived_at
                            ? { kind: 'text', title: item.name, lines: detail }
                            : 'kind' in item
                              ? { kind: 'room', id: item.id }
                              : { kind: 'windows', sensor: item },
                        detail,
                    ),
                    keys,
                },
                cell(item.name, 'accent'),
                cell(kind, 'lilac'),
                cell(item.archived_at ? 'Archivado' : 'Activo', item.archived_at ? 'muted' : 'humidity'),
                cell(item.catalogue_revision),
            );
        }),
    };
}
