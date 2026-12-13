import type { Api, Chamber } from './api';
import { change, choice, edit, initialRoom, positive, select, text } from './operations';
import { cell, col, key, line, metric, occupancy, section, stat, table, type Sheet } from './views';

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
