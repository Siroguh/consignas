import type { Lot, State } from './api';
import type { Definition, Gap } from './commands';
import { corrections } from './corrections';
import {
    change,
    choice,
    climate,
    date,
    destinations,
    edit,
    intakeRooms,
    pieces,
    positive,
    select,
    text,
    transferOn,
    transferPreview,
} from './operations';
import { key, limits, today, type Detail, type Shortcut } from './views';

export function manualKeys(id: number): Shortcut[] {
    const operation = (action: 'apply' | 'withdraw' | 'correct') =>
        edit('production', async (api) => {
            const path = `/chambers/${id}` as const;
            const { revision, state, on } = await api.get<{ revision: number; state: State; on: string }>(
                `${path}/setpoint`,
            );
            const context: Detail[] = [
                {
                    label: 'Referencia actual',
                    text: state.reference_lot_id ? `Lote #${state.reference_lot_id}` : 'Sin referencia',
                },
                { label: 'Último ajuste', text: limits(state.applied), tone: 'accent' },
                { text: 'Hoy: al guardar. Días anteriores: 00:00 de Madrid o primera entrada si estaba vacía.' },
            ];
            if (action !== 'apply') {
                context.push({
                    text: 'El plan quedará pendiente de aplicar. Se conservan los últimos valores hasta el siguiente ajuste o vaciado.',
                });
                if (action === 'withdraw') {
                    const active = state.active_manual_id;
                    if (!active)
                        throw Error('No hay consigna manual vigente. Usa X para corregir una retirada anterior.');
                    const end = date('Retirada', on);
                    const reason = text('Motivo', 'Retirada de la consigna manual');
                    return {
                        title: `Retirar consigna manual #${active} · ${api.chamber(id)}`,
                        fields: [end, reason],
                        context,
                        submitLabel: 'Retirar consigna manual',
                        submit: (summary) =>
                            api.send(
                                `${path}/manual-setpoint-withdrawals`,
                                {
                                    expected_revision: revision,
                                    manual_id: active,
                                    ends_on: end.value,
                                    reason: reason.value,
                                },
                                summary,
                            ),
                    };
                }
                type Manual = {
                    id: number;
                    starts_on: string;
                    ending: { effective_on: string } | null;
                    reason: string;
                };
                const list = (await api.cursor<Manual>(`${path}/manual-setpoints`, {}, 'before')).filter(
                    (m) => m.ending,
                );
                if (!list.length) throw Error('No hay consignas manuales finalizadas.');
                const manual = choice(
                    'Ajuste',
                    list.map((m) => ({
                        id: m.id,
                        name: `#${m.id} · ${m.starts_on} → ${m.ending!.effective_on} · ${m.reason}`,
                    })),
                    '',
                );
                const end = date('Retirada', '');
                const spec = change(
                    api,
                    `Corregir fecha de retirada · ${api.chamber(id)}`,
                    `${path}/manual-setpoint-withdrawals`,
                    [manual, end],
                    () => ({ expected_revision: revision, manual_id: Number(manual.value), ends_on: end.value }),
                    context,
                );
                return { ...spec, submitLabel: 'Corregir fecha de retirada' };
            }
            const range = climate(state.applied ?? state.nominal);
            const start = date('Inicio', state.nominal ? on : ''),
                end = date('Retirada opcional', '', true);
            context.push({
                text: 'La retirada deja el plan pendiente de aplicar y conserva los últimos valores hasta el siguiente ajuste o vaciado.',
            });
            const spec = change(
                api,
                `Consigna manual · ${api.chamber(id)}`,
                `${path}/manual-setpoints`,
                [...range.fields, start, end],
                () => {
                    if (end.value && end.value <= start.value) throw Error('La retirada debe ser posterior al inicio.');
                    return {
                        expected_revision: revision,
                        limits: range.value(),
                        starts_on: start.value,
                        ends_on: end.value || undefined,
                    };
                },
                context,
            );
            return { ...spec, submitLabel: 'Aplicar' };
        });
    const applyPlan = edit('production', async (api) => {
        const path = `/chambers/${id}/setpoint-confirmations` as const;
        const { on, state } = await api.get<{ on: string; state: State }>(`/chambers/${id}/setpoint`);
        const day = date('Fecha de ajuste', state.nominal ? on : '');
        let target: { revision: number; step_id: number; nominal: State['nominal'] } | undefined;
        return {
            title: `Aplicar consigna del plan · ${api.chamber(id)}`,
            submitLabel: 'Aplicar',
            fields: [day],
            context: [
                { label: 'Registrada', text: limits(state.applied) },
                { text: 'Hoy: al guardar. Días anteriores: 00:00 de Madrid o primera entrada si estaba vacía.' },
            ],
            async advance() {
                target = undefined;
                target = await api.get(`${path}/create`, { applied_on: day.value });
            },
            preview: () =>
                target
                    ? [
                          { label: 'Plan de esa fecha', text: limits(target.nominal), tone: 'accent' },
                          { text: 'Se registrarán estos valores como aplicados en la fecha elegida.' },
                      ]
                    : [],
            submit: (summary) =>
                api.send(
                    path,
                    { applied_on: day.value, expected_revision: target!.revision, step_id: target!.step_id },
                    summary,
                ),
        };
    });
    return [
        key('a', 'Aplicar consigna del plan', applyPlan),
        key('c', 'Consigna manual', operation('apply')),
        key('x', 'Retirar consigna manual', operation('withdraw')),
        key('X', 'Corregir fecha de retirada', operation('correct')),
    ];
}

type Incident = {
    id: number;
    revision: number;
    title: string;
    description: string;
    occurred_on: string;
    status: string;
    origin: string;
};
export function incidentKeys(item: Incident) {
    const path = `/incidents/${item.id}` as const,
        expected_revision = item.revision;
    const keys = [
        key(
            'x',
            'Eliminar incidencia',
            edit('production', (api) =>
                change(
                    api,
                    `Eliminar incidencia #${item.id}`,
                    path,
                    [],
                    () => ({ expected_revision }),
                    [
                        { label: 'Incidencia', text: item.title },
                        { text: 'Se retira de la gestión. Se conserva la evidencia histórica.', tone: 'danger' },
                    ],
                    'DELETE',
                ),
            ),
        ),
        key(
            't',
            'Gestión',
            edit('production', (api) => {
                const status = select(
                    'Gestión',
                    { open: 'Abierta', following: 'Seguimiento', closed: 'Cerrada' },
                    item.status,
                );
                return {
                    title: `Gestión · #${item.id}`,
                    fields: [status],
                    context: [{ label: 'Incidencia', text: item.title }],
                    submit: (summary) =>
                        api.send(
                            `${path}/management`,
                            {
                                expected_revision,
                                status: status.value,
                            },
                            summary,
                            'PATCH',
                        ),
                };
            }),
        ),
    ];
    if (item.origin === 'manual')
        keys.push(
            key(
                'e',
                'Editar incidencia',
                edit('production', (api) => {
                    const title = text('Título', item.title, 255),
                        on = date('Fecha', item.occurred_on),
                        description = text('Descripción', item.description, 10000);
                    return {
                        title: `Editar incidencia #${item.id}`,
                        fields: [title, on, description],
                        submit: (summary) =>
                            api.send(
                                path,
                                {
                                    expected_revision,
                                    title: title.value,
                                    description: description.value,
                                    occurred_on: on.value,
                                },
                                summary,
                                'PATCH',
                            ),
                    };
                }),
            ),
        );
    return keys;
}

export function editAction(id: number, a: { action_id: string; revision: number; description: string }) {
    return edit('production', (api) => {
        const description = text('Descripción', a.description, 10000);
        return {
            title: `Corregir actuación · #${id}`,
            fields: [description],
            context: [
                { label: 'Revisión', text: String(a.revision) },
                { label: 'Anterior', text: a.description },
            ],
            submit: (summary) =>
                api.send(
                    `/incidents/${id}/actions/${a.action_id}`,
                    { description: description.value, expected_revision: a.revision },
                    summary,
                    'PATCH',
                ),
        };
    });
}

export function editLot(id: number, intake: boolean | 'quantity' = false) {
    return edit('production', async (api) => {
        const path = `/lots/${id}` as const;
        const {
            data,
            route_revision,
            intake: entry,
            history_knowledge,
        } = await api.get<{
            data: Lot & { revision: number };
            route_revision: number;
            history_knowledge: { gaps: Gap[] };
            intake: {
                revision: number;
                received_on: string;
                destination_id: number | null;
                chamber_id: number;
                movement_id: number | null;
                status: string;
                due_on: string;
            } | null;
        }>(path);
        const context = [
            { label: 'Lote', text: data.code },
            { label: 'Recorrido', text: `r${route_revision}` },
        ];
        if (!intake) {
            const code = text('Código', data.code, 255);
            return change(
                api,
                'Editar lote',
                path,
                [code],
                () => ({ expected_revision: data.revision, expected_route_revision: route_revision, code: code.value }),
                context,
                'PATCH',
            );
        }
        if (!entry) throw Error('Sin recepción registrada.');
        if (intake === 'quantity') {
            const original = String(data.initial_quantity);
            const quantity = positive('Piezas iniciales', pieces(original).toString());
            const route = entry.movement_id
                ? await corrections(api, {
                      lot: id,
                      id: entry.movement_id,
                      revision: route_revision,
                      source: entry.chamber_id,
                      quantity: original,
                      intake: true,
                      resize: quantity,
                      definition: () =>
                          entry.status === 'pending'
                              ? { status: 'cancelled', occurred_on: entry.received_on }
                              : {
                                    status: 'corrected',
                                    destination_id: entry.destination_id!,
                                    occurred_on: entry.due_on,
                                    quantity: quantity.value,
                                },
                  })
                : null;
            const spec = change(
                api,
                'Corregir cantidad inicial',
                `${path}/quantity`,
                [quantity],
                () => {
                    if (pieces(quantity.value) === pieces(original)) throw Error('La cantidad inicial no ha cambiado.');
                    return {
                        expected_revision: data.revision,
                        expected_route_revision: route_revision,
                        initial_quantity: quantity.value,
                        descendants: route?.descendants(),
                    };
                },
                [
                    ...context,
                    { label: 'Inicial', text: `${original} ud` },
                    {
                        text: 'Los traslados completos siguen el total. Los parciales conservan sus piezas salvo ajuste.',
                    },
                ],
                'PATCH',
            );
            return route ? route.guide(spec) : spec;
        }
        if (entry.destination_id === null) {
            const on = date('Recepción', entry.received_on);
            const spec = change(
                api,
                'Corregir recepción',
                `${path}/intake`,
                [on],
                () => {
                    checkGaps(history_knowledge.gaps, transferOn(on.value));
                    if (on.value === entry.received_on) throw Error('La fecha no ha cambiado.');
                    return {
                        expected_revision: entry.revision,
                        expected_route_revision: route_revision,
                        received_on: on.value,
                    };
                },
                context,
                'PATCH',
            );
            spec.preview = transferPreview(on, 'Reparto permitido desde');
            return spec;
        }
        const rooms = intakeRooms(api);
        const previous = api.chambers.find((c) => c.id === entry.destination_id);
        if (previous?.archived_at && entry.movement_id) rooms.push(previous);
        const on = date('Recepción', entry.received_on),
            dest = choice('Cámara posterior', rooms, entry.destination_id);
        const validate = on.validate!;
        on.validate = (value) => {
            validate(value);
            const due = transferOn(value);
            checkGaps(history_knowledge.gaps, due);
            dest.options = due <= today() ? rooms : intakeRooms(api);
        };
        const definition = (): Definition =>
            transferOn(on.value) > today()
                ? { status: 'cancelled', occurred_on: on.value }
                : {
                      status: 'corrected',
                      destination_id: Number(dest.value),
                      quantity: String(data.initial_quantity),
                      occurred_on: transferOn(on.value),
                  };
        const route = entry.movement_id
            ? await corrections(api, {
                  lot: id,
                  id: entry.movement_id,
                  revision: route_revision,
                  source: entry.chamber_id,
                  quantity: String(data.initial_quantity),
                  intake: true,
                  definition,
              })
            : null;
        const spec = change(
            api,
            'Corregir recepción',
            `${path}/intake`,
            [on, dest],
            () => ({
                expected_revision: entry.revision,
                expected_route_revision: route_revision,
                received_on: on.value !== entry.received_on ? on.value : undefined,
                destination_id:
                    on.value !== entry.received_on && Number(dest.value) === entry.destination_id
                        ? undefined
                        : Number(dest.value),
                descendants: route?.descendants(),
            }),
            [
                ...context,
                { label: 'Recepción', text: entry.received_on },
                { label: 'Destino', text: api.chamber(entry.destination_id) },
            ],
            'PATCH',
        );
        spec.preview = transferPreview(on);
        return route ? route.guide(spec) : spec;
    });
}

export function editMovement(id: number, mode: 'correct' | 'cancel' | 'redate' | 'direct' = 'correct') {
    return edit('production', async (api) => {
        const cancel = mode === 'cancel' || mode === 'redate',
            direct = mode === 'direct';
        const path = `/movements/${id}` as const;
        const { data: m, route_revision } = await api.get<{
            data: {
                lot_id: number;
                lot_code: string;
                lot_created_on: string;
                revision: number;
                managed_intake: boolean;
                status: string;
                destination_id: number | null;
                source_chamber_id: number;
                quantity: string | null;
                occurred_on: string;
                input_quantity: string;
            };
            route_revision: number;
        }>(path);
        if (m.managed_intake) throw Error('El traslado automático se corrige desde la recepción.');
        if (cancel && (mode === 'redate') !== (m.status === 'cancelled'))
            throw Error('El estado del movimiento ha cambiado. Actualiza el recorrido.');
        const dest = choice('Destino', destinations(api, m.source_chamber_id), m.destination_id ?? ''),
            qty = positive('Piezas', m.quantity?.replace(/\.0+$/, '') ?? ''),
            on = date('Fecha', m.occurred_on);
        const validate = qty.validate!;
        qty.validate = (value) => {
            validate(value);
            if (pieces(value) > pieces(m.input_quantity)) throw Error(`Disponibles: ${m.input_quantity} ud.`);
        };
        const context = [
            { label: 'Lote', text: m.lot_code },
            { label: 'Origen', text: `${api.chamber(m.source_chamber_id)} · ${m.input_quantity} ud` },
            {
                label: 'Movimiento',
                text: m.destination_id
                    ? `${m.occurred_on} · ${api.chamber(m.destination_id)} · ${m.quantity} ud`
                    : `${m.occurred_on} · Anulado`,
            },
        ];
        const definition = (): Definition =>
            cancel || (direct && !m.destination_id)
                ? { status: 'cancelled', occurred_on: on.value }
                : {
                      status: 'corrected',
                      destination_id: Number(dest.value),
                      quantity: qty.value,
                      occurred_on: on.value,
                  };
        const route = await corrections(api, {
            lot: m.lot_id,
            id,
            revision: route_revision,
            source: m.source_chamber_id,
            quantity: m.input_quantity,
            createdOn: m.lot_created_on,
            direct,
            definition,
        });
        function patch() {
            if (direct) return {};
            if (mode === 'redate') return on.value === m.occurred_on ? {} : { occurred_on: on.value };
            const next = definition();
            if (next.status === 'cancelled' || !m.destination_id) return next;
            return {
                ...(next.destination_id !== m.destination_id ? { destination_id: next.destination_id } : {}),
                ...(pieces(next.quantity) !== pieces(m.quantity!) ? { quantity: next.quantity } : {}),
                ...(next.occurred_on !== m.occurred_on ? { occurred_on: next.occurred_on } : {}),
            };
        }
        const title = {
            direct: 'Corregir descendiente del',
            cancel: 'Anular',
            redate: 'Corregir fecha de anulación del',
            correct: m.status === 'cancelled' ? 'Reactivar' : 'Corregir',
        }[mode];
        return route.guide(
            change(
                api,
                `${title} movimiento #${id}`,
                path,
                direct ? [] : cancel ? [on] : [dest, qty, on],
                () => {
                    const fields = patch(),
                        descendants = route.descendants();
                    if (!Object.keys(fields).length && !descendants?.length)
                        throw Error('No hay cambios en el movimiento.');
                    return {
                        expected_revision: m.revision,
                        expected_route_revision: route_revision,
                        ...fields,
                        descendants,
                        reference_choices: route.references(),
                    };
                },
                context,
                'PATCH',
            ),
        );
    });
}

export function gapFields(gap?: Gap) {
    const from = date('Desde', gap?.from),
        to = date('Hasta (excluido)', gap?.to);
    return {
        fields: [from, to],
        value() {
            if (from.value >= to.value) throw Error('El fin debe ser posterior al inicio.');
            return { from: from.value, to: to.value };
        },
    };
}
export function checkGaps(gaps: Gap[], due?: string) {
    const sorted = gaps.slice().sort((a, b) => a.from.localeCompare(b.from));
    if (due && sorted[0] && sorted[0].from < due) throw Error(`La primera laguna puede empezar el ${due}.`);
    if (sorted.some((g, i) => i > 0 && g.from < sorted[i - 1]!.to)) throw Error('Las lagunas se solapan.');
}
export function editGaps(
    id: number,
    history: { revision: number; gaps: Gap[]; due?: string },
    index?: number,
    remove = false,
) {
    return edit('production', (api) => {
        const { gaps, revision } = history;
        const gap = gapFields(index === undefined ? undefined : gaps[index]);
        return change(
            api,
            `${remove ? 'Retirar' : 'Registrar'} laguna · Lote #${id}`,
            `/lots/${id}/history-knowledge`,
            remove ? [] : gap.fields,
            () => {
                const next = [...gaps];
                if (remove) next.splice(index!, 1);
                else next[index ?? next.length] = gap.value();
                checkGaps(next, history.due);
                return { expected_revision: revision, gaps: next };
            },
            gaps.map((g, i) => ({ label: i === index ? 'Seleccionada' : 'Laguna', text: `${g.from} – ${g.to}` })),
            'PATCH',
        );
    });
}
