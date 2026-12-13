import type { Api } from './api';
import {
    change,
    choice,
    date,
    destinations,
    edit,
    initialRoom,
    intakeRooms,
    pieces,
    positive,
    select,
    text,
    transferOn,
    transferPreview,
    type Field,
} from './operations';
import { checkGaps, gapFields } from './production';
import type { RegistrationDocument as Document } from './commands';
import { cell, col, key, line, section, stat, table, today, type Detail, type Row, type Sheet } from './views';

type Registration = { registration_id: number; revision: number; lot_id: number | null; content: Document };
const path = '/lot-registrations';

function save(
    api: Api,
    title: string,
    fields: Field[],
    document: () => Document,
    r?: Registration,
    context: Detail[] = [],
) {
    return change(
        api,
        title,
        r ? `${path}/${r.registration_id}` : path,
        fields,
        () => ({ expected_revision: r?.revision ?? 0, document: document() }),
        context,
        r ? 'PATCH' : 'POST',
    );
}
function intake(r?: Registration) {
    return edit('production', (api) => {
        const d = r?.content;
        const code = text('Código', d?.code ?? '', 255),
            qty = positive('Piezas', d?.quantity ?? '', true),
            on = date('Recepción', d?.received_on ?? '', true);
        const dest = choice(
            'Cámara posterior',
            [{ id: 0, name: 'Sin determinar' }, ...intakeRooms(api)],
            d?.destination_id ?? 0,
        );
        const pending = text('Datos pendientes', d?.pending ?? '', 10000);
        code.optional = pending.optional = true;
        const spec = save(
            api,
            r ? 'Editar alta tardía' : 'Nueva alta tardía',
            [code, qty, on, dest, pending],
            () => ({
                code: code.value || null,
                quantity: qty.value || null,
                received_on: on.value || null,
                destination_id: Number(dest.value) || null,
                pending: pending.value || null,
                current_confirmed: false,
                movements: d?.movements ?? [],
                gaps: d?.gaps ?? [],
            }),
            r,
        );
        spec.preview = transferPreview(on);
        return spec;
    });
}
export async function registrations(api: Api): Promise<Sheet> {
    const data = await api.cursor<Omit<Registration, 'content'> & Pick<Document, 'code' | 'quantity' | 'pending'>>(
        path,
        {},
        'before',
    );
    const pending = data.filter((r) => !r.lot_id);
    return {
        title: '◆ Altas tardías',
        keys: [key('a', 'Nueva alta', intake())],
        empty: 'Sin altas tardías',
        stats: [
            stat('Pendientes', pending.length, { jump: pending[0]?.registration_id.toString() }),
            stat('Publicadas', data.length - pending.length, {
                jump: data.find((r) => r.lot_id)?.registration_id.toString(),
            }),
        ],
        columns: [col('Lote'), col('Piezas', 12), col('Estado', 10), col('Revisión', 8, true)],
        rows: data.map((r) =>
            table(
                line(String(r.registration_id), r.code ?? '', { kind: 'registration', id: r.registration_id }, [
                    section(`Alta #${r.registration_id}`),
                    { label: 'Pendiente', text: r.pending || '—' },
                ]),
                cell(r.code || `#${r.registration_id}`, 'accent'),
                cell(r.quantity ?? '—'),
                cell(r.lot_id ? 'Publicada' : 'Pendiente', r.lot_id ? 'accent' : 'temperature'),
                cell(r.revision, 'lilac'),
            ),
        ),
    };
}

const branch = (input: string | null) =>
    input === 'intake'
        ? 'Recepción'
        : input
          ? `#${input.split(':')[0]} · ${input.endsWith(':moved') ? 'Salida' : 'Resto'}`
          : 'Sin origen';
type Stock = { room: number; quantity: bigint; since: string; finished: boolean };
function distribution(api: Api, d: Document, count = d.movements.length) {
    if (!d.received_on || !d.quantity || !d.destination_id) throw Error('Faltan fecha, piezas o cámara de recepción.');
    const due = transferOn(d.received_on),
        pending = due > today();
    const room = pending ? api.chambers.find((c) => c.code === initialRoom)?.id : d.destination_id;
    if (!room) throw Error('No se encuentra la cámara de entrada.');
    const stock = new Map<string, Stock>();
    stock.set('intake', { room, quantity: pieces(d.quantity), since: pending ? d.received_on : due, finished: false });
    for (const [i, m] of d.movements.slice(0, count).entries()) {
        const source = m.input && stock.get(m.input);
        const error = `Movimiento #${i + 1}: `;
        if (!source || source.finished) throw Error(error + 'porción de origen no disponible.');
        if (!m.quantity || !m.occurred_on || !m.destination_id) throw Error(error + 'faltan datos.');
        if (pending || m.occurred_on < source.since)
            throw Error(error + `disponible desde ${pending ? due : source.since}.`);
        const quantity = pieces(m.quantity);
        if (source.room === m.destination_id || quantity > source.quantity)
            throw Error(error + `revisa el destino y las piezas (${source.quantity} disponibles).`);
        stock.delete(m.input!);
        stock.set(`${i + 1}:moved`, {
            room: m.destination_id,
            quantity,
            since: m.occurred_on,
            finished: api.chambers.some((c) => c.id === m.destination_id && c.kind === 'terminal'),
        });
        if (quantity < source.quantity)
            stock.set(`${i + 1}:remainder`, { ...source, quantity: source.quantity - quantity, since: m.occurred_on });
    }
    return stock;
}
function projected(api: Api, d: Document): Detail[] {
    if (!d.code) throw Error('Falta el código del lote.');
    const stock = distribution(api, d);
    if (!intakeRooms(api).some((c) => c.id === d.destination_id))
        throw Error('Revisa la cámara posterior a la recepción.');
    const active = new Set(api.chambers.filter((c) => !c.archived_at).map((c) => c.id));
    checkGaps(d.gaps, transferOn(d.received_on!));
    for (const [i, m] of d.movements.entries()) {
        if (!active.has(m.destination_id!)) throw Error(`Movimiento #${i + 1}: destino no disponible.`);
        if (m.position_confirmation && !d.gaps.some((g) => g.to === m.occurred_on))
            throw Error(`Posición #${i + 1}: falta la laguna que termina el ${m.occurred_on}.`);
    }
    return Array.from(stock, ([id, p]) => ({
        label: branch(id),
        text: `${p.finished ? 'Finalizado' : api.chamber(p.room)} · ${p.quantity} ud`,
        tone: p.finished ? 'muted' : 'accent',
    }));
}
function movement(r: Registration, index: number) {
    return edit('production', (api) => {
        const d = r.content,
            m = d.movements[index];
        const used = new Set(d.movements.filter((_, i) => i !== index).map((m) => m.input));
        const stock = distribution(api, d, index);
        const due = transferOn(d.received_on!);
        if (due > today()) throw Error(`Salida de 102 el ${due}.`);
        const sources = Array.from(stock)
            .filter(([id, p]) => !used.has(id) && !p.finished)
            .map(([id, p]) => ({ id, name: `${branch(id)} · ${api.chamber(p.room)} · ${p.quantity} ud` }));
        if (!sources.length) throw Error('No quedan porciones disponibles.');
        const input = choice('Porción de origen', sources, m?.input ?? (sources.length === 1 ? sources[0]!.id : ''));
        const kind = select(
            'Hecho',
            { move: 'Movimiento declarado', position: 'Posición confirmada' },
            m?.position_confirmation ? 'position' : 'move',
        );
        const dest = choice('Destino', destinations(api), m?.destination_id ?? ''),
            qty = positive('Piezas', m?.quantity ?? ''),
            on = date('Fecha', m?.occurred_on ?? '');
        const spec = save(
            api,
            `Alta #${r.registration_id} · Movimiento ${index + 1}`,
            [input, kind, dest, qty, on],
            () => {
                const movements = d.movements.slice();
                movements[index] = {
                    input: input.value,
                    position_confirmation: kind.value === 'position',
                    destination_id: Number(dest.value),
                    quantity: qty.value,
                    occurred_on: on.value,
                };
                const next = { ...d, movements, current_confirmed: false };
                distribution(api, next, index + 1);
                return next;
            },
            r,
        );
        spec.advance = async (f) => {
            const source = stock.get(input.value)!;
            if (f === input) dest.options = destinations(api, source.room);
            if (f === qty && pieces(qty.value) > source.quantity) throw Error(`Disponibles: ${source.quantity} ud.`);
            if (f === on && on.value < source.since) throw Error(`Disponible desde ${source.since}.`);
        };
        return spec;
    });
}
function gap(r: Registration, index: number) {
    return edit('production', (api) => {
        const entry = gapFields(r.content.gaps[index]);
        return save(
            api,
            `Alta #${r.registration_id} · Laguna`,
            entry.fields,
            () => {
                const gaps = r.content.gaps.slice();
                gaps[index] = entry.value();
                checkGaps(gaps, r.content.received_on ? transferOn(r.content.received_on) : undefined);
                return { ...r.content, gaps, current_confirmed: false };
            },
            r,
        );
    });
}
function remove(r: Registration, list: 'movements' | 'gaps', index: number, label: string) {
    return edit('production', (api) =>
        save(
            api,
            `Quitar del alta #${r.registration_id}`,
            [],
            () => ({ ...r.content, [list]: r.content[list].filter((_, i) => i !== index), current_confirmed: false }),
            r,
            [{ label: 'Quitar', text: label }],
        ),
    );
}
export async function registration(api: Api, id: number): Promise<Sheet> {
    const r = await api.get<Registration>(`${path}/${id}`),
        d = r.content;
    const canEdit = !r.lot_id && api.can('production');
    const context: Detail[] = [
        { label: 'Lote', text: d.code ?? '—' },
        { label: 'Piezas', text: d.quantity ?? '—' },
        { label: 'Fecha', text: d.received_on ?? '—' },
        { label: 'Cámara posterior', text: d.destination_id ? api.chamber(d.destination_id) : '—' },
        { label: 'Pendiente', text: d.pending || '—' },
    ];
    const rows: Row[] = [section('Recepción'), ...context.map((f, i) => ({ ...f, id: `info:${i}` }))];
    if (r.lot_id) rows.push(line('lot', 'Abrir lote', { kind: 'lot', id: r.lot_id }));
    rows.push(section('Recorrido'));
    for (const [i, m] of d.movements.entries()) {
        const label = `#${i + 1} · ${m.occurred_on ?? '—'} · ${branch(m.input)} → ${m.destination_id ? api.chamber(m.destination_id) : '—'} · ${m.quantity ?? '—'} ud`;
        const info = { label: m.position_confirmation ? 'Posición' : 'Traslado', text: label };
        context.push(info);
        rows.push({
            ...line(`move:${i}`, label, canEdit ? movement(r, i) : undefined),
            label: info.label,
            keys:
                canEdit && i === d.movements.length - 1
                    ? [key('x', 'Quitar último', remove(r, 'movements', i, label))]
                    : [],
        });
    }
    if (canEdit && d.movements.length < 999)
        rows.push(line('add', '＋ Añadir movimiento', movement(r, d.movements.length)));
    rows.push(section('Lagunas'));
    for (const [i, g] of d.gaps.entries()) {
        const label = `${g.from} – ${g.to}`;
        context.push({ label: 'Laguna', text: label });
        rows.push({
            ...line(`gap:${i}`, label, canEdit ? gap(r, i) : undefined),
            tone: 'temperature',
            keys: canEdit ? [key('x', 'Quitar laguna', remove(r, 'gaps', i, label))] : [],
        });
    }
    if (canEdit && d.gaps.length < 1000) rows.push(line('gap', '＋ Añadir laguna', gap(r, d.gaps.length)));
    let ready = false;
    const summary: Detail[] = [];
    if (!r.lot_id) {
        summary.push(section('Distribución prevista'));
        try {
            summary.push(...projected(api, d));
            ready = true;
        } catch (error) {
            summary.push({ text: error instanceof Error ? error.message : 'Distribución incompleta', warn: true });
        }
        rows.push(...summary.map((line, i) => ({ ...line, id: `stock:${i}` })));
    }
    const review = (api: Api) => [...context, section('Distribución prevista'), ...projected(api, d)];
    const confirm = edit('production', (api) =>
        save(
            api,
            `Confirmar distribución · Alta #${id}`,
            [],
            () => ({ ...d, current_confirmed: true }),
            r,
            review(api),
        ),
    );
    const publish = edit('production', (api) =>
        change(
            api,
            `Publicar alta #${id}`,
            `${path}/${id}/publication`,
            [],
            () => ({ expected_revision: r.revision }),
            review(api),
        ),
    );
    return {
        title: `◆ Alta #${id} · r${r.revision}`,
        rows,
        detail: [...context, ...summary],
        detailTitle: 'Datos de publicación',
        stats: [
            stat('Lote', d.code ?? '—'),
            stat('Piezas', d.quantity ?? '—'),
            stat('Estado', r.lot_id ? 'Publicada' : d.current_confirmed ? 'Confirmada' : 'Borrador'),
        ],
        keys: canEdit
            ? [
                  key('e', 'Editar alta', intake(r)),
                  ...(ready
                      ? [
                            d.current_confirmed
                                ? key('p', 'Publicar', publish)
                                : key('c', 'Confirmar distribución', confirm),
                        ]
                      : []),
              ]
            : [],
    };
}
