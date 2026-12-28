import type { Api } from './api';
import type { Branch, Definition, Descendant, ReferenceChoice } from './commands';
import { choice, date, destinations, initialRoom, pieces, positive, select, type Field, type Spec } from './operations';
import { occupancy } from './views';

export type Movement = {
    movement_id: number;
    input_portion_id: number;
    revision: number;
    occurred_on: string;
    fact_basis: string;
    status: string;
    destination_id: number | null;
    quantity: string | null;
    outputs: { id: number; chamber_id: number; quantity: string; branch: Branch }[];
};
type Portion = { room: number; quantity: bigint; since: string; input: NonNullable<Descendant['input']> };
type Root = {
    lot: number;
    id: number;
    revision: number;
    source: number;
    quantity: string;
    createdOn?: string;
    intake?: boolean;
    resize?: Field;
    direct?: boolean;
    definition: () => Definition;
};
const names = { moved: 'Salida', remainder: 'Resto', restored: 'Restituida' };

function outputs(
    api: Api,
    stock: Map<string, Portion>,
    id: number,
    room: number,
    available: bigint,
    definition: Definition,
) {
    const add = (branch: Branch, room: number, quantity: bigint) => {
        if (quantity > 0n && !api.chambers.some((c) => c.id === room && c.kind === 'terminal'))
            stock.set(`${id}:${branch}`, {
                room,
                quantity,
                since: definition.occurred_on,
                input: { movement_id: id, branch },
            });
    };
    if (definition.status === 'cancelled') return add('restored', room, available);
    if (room === definition.destination_id) throw Error(`Movimiento #${id}: el destino coincide con el origen.`);
    const quantity = pieces(definition.quantity);
    if (quantity > available) throw Error(`Movimiento #${id}: disponibles ${available} ud.`);
    add('moved', definition.destination_id, quantity);
    add('remainder', room, available - quantity);
}

function adjustment(api: Api, m: Movement, original: string, followTotal: boolean) {
    const prefix = `#${m.movement_id} · `;
    const input = choice(prefix + 'Origen', [], original);
    const status = select(prefix + 'Estado', { corrected: 'Traslado', cancelled: 'Anulado' }, m.status);
    const dest = choice(prefix + 'Destino', [], m.destination_id ?? '');
    const qty = positive(prefix + 'Piezas', m.quantity ?? '');
    const on = date(prefix + 'Fecha', m.occurred_on);
    const fields = () => (status.value === 'cancelled' ? [input, status, on] : [input, status, dest, qty, on]);
    function prepare(stock: Map<string, Portion>) {
        input.options = Array.from(stock, ([id, p]) => ({
            id,
            name: `#${p.input.movement_id} · ${names[p.input.branch]} · ${api.chamber(p.room)} · ${p.quantity} ud`,
        }));
        if (!input.options.length) throw Error(`${prefix}no hay porciones de origen disponibles.`);
        if (!stock.has(input.value)) input.value = '';
    }
    function take(stock: Map<string, Portion>, keep: boolean): Descendant {
        const key = keep ? original : input.value;
        const source = stock.get(key);
        if (!source) throw Error(`${prefix}la rama de origen ya no existe. Ajusta el recorrido.`);
        stock.delete(key);
        const definition: Definition = keep
            ? m.status === 'cancelled'
                ? { status: 'cancelled', occurred_on: m.occurred_on }
                : {
                      status: 'corrected',
                      destination_id: m.destination_id!,
                      quantity: followTotal ? source.quantity.toString() : m.quantity!,
                      occurred_on: m.occurred_on,
                  }
            : status.value === 'cancelled'
              ? { status: 'cancelled', occurred_on: on.value }
              : {
                    status: 'corrected',
                    destination_id: Number(dest.value),
                    quantity: qty.value,
                    occurred_on: on.value,
                };
        if (definition.occurred_on < source.since)
            throw Error(`${prefix}la porción está disponible desde ${source.since}.`);
        outputs(api, stock, m.movement_id, source.room, source.quantity, definition);
        return {
            movement_id: m.movement_id,
            expected_revision: m.revision,
            input: key === original ? undefined : source.input,
            definition,
        };
    }
    return { fields, input, status, dest, on, take, prepare, movement: m };
}

export async function corrections(api: Api, root: Root) {
    const [route, snapshot] = await Promise.all([
        api.get<{ route_revision: number; movements: Movement[] }>(`/lots/${root.lot}/route`),
        root.intake ? undefined : occupancy(api),
    ]);
    const first = route.movements.find((m) => m.movement_id === root.id);
    if (!first || route.route_revision !== root.revision) throw Error('El recorrido ha cambiado. Actualiza el lote.');
    const byInput = new Map(route.movements.map((m) => [m.input_portion_id, m]));
    const since = root.intake
        ? undefined
        : (route.movements.find((m) => m.outputs.some((o) => o.id === first.input_portion_id))?.occurred_on ??
          root.createdOn);
    const affected = [first];
    const leaves = new Map<number, bigint>();
    const edits: ReturnType<typeof adjustment>[] = [];
    for (const parent of affected)
        for (const o of parent.outputs) {
            const next = byInput.get(o.id);
            if (!next) {
                leaves.set(o.chamber_id, (leaves.get(o.chamber_id) ?? 0n) + pieces(o.quantity));
                continue;
            }
            affected.push(next);
            const full = !!root.resize && next.quantity != null && pieces(next.quantity) === pieces(o.quantity);
            edits.push(adjustment(api, next, `${parent.movement_id}:${o.branch}`, full));
        }
    const ties = new Map<number, Field>();
    for (const room of snapshot?.chambers ?? []) {
        if (room.code === initialRoom || room.state?.reference_lot_id !== root.lot) continue;
        const lot = room.lots.find((l) => l.id === root.lot);
        if (!lot || leaves.get(room.id) !== pieces(lot.quantity)) continue;
        const remaining = room.lots.filter((l) => l.id !== root.lot);
        const oldest = remaining.filter((l) => l.age_days === remaining[0]?.age_days);
        if (oldest.length > 1)
            ties.set(
                room.id,
                choice(
                    `Nueva referencia · ${room.name}`,
                    oldest.map((l) => ({ id: l.id, name: l.code })),
                ),
            );
    }
    if (root.direct && !edits.length) throw Error('Este movimiento no tiene movimientos posteriores.');
    const mode = root.direct
        ? choice(
              'Movimiento posterior',
              edits.map(({ movement: m }, i) => ({
                  id: i,
                  name: `#${m.movement_id} · ${m.occurred_on} · ${m.destination_id ? api.chamber(m.destination_id) : 'Anulado'}`,
              })),
              0,
          )
        : select(
              `Posteriores · ${edits.length}`,
              { keep: 'Mantener recorrido', edit: 'Ajustar movimientos y ramas' },
              'keep',
          );
    function rebuild(count: number) {
        const stock = new Map<string, Portion>();
        const definition = root.definition();
        if (since && definition.occurred_on < since) throw Error(`La porción está disponible desde ${since}.`);
        outputs(api, stock, root.id, root.source, pieces(root.resize?.value ?? root.quantity), definition);
        const descendants = edits
            .slice(0, count)
            .map((e, i) => e.take(stock, root.direct ? i !== Number(mode.value) : mode.value === 'keep'));
        return { stock, descendants };
    }
    let refs: [number, Field][] = [];
    function guide(spec: Spec) {
        const reason = spec.fields.pop()!;
        const lastRoot = spec.fields.at(-1);
        if (edits.length) spec.fields.push(mode);
        const start = spec.fields.length;
        function finish(stock: Map<string, Portion>) {
            const occupied = new Set(Array.from(stock.values(), (p) => p.room));
            refs = [...ties].filter(([room]) => !occupied.has(room));
            spec.fields.push(...refs.map(([, field]) => field), reason);
        }
        if (!start) finish(rebuild(0).stock);
        else spec.fields.push(reason);
        spec.advance = async (field: Field) => {
            if (field === reason || refs.some(([, f]) => f === field)) return;
            if (root.direct) {
                const i = Number(mode.value),
                    current = edits[i]!;
                if (field === mode) current.prepare(rebuild(i).stock);
                if (field === current.input)
                    current.dest.options = destinations(api, rebuild(i).stock.get(field.value)!.room);
                if (field === mode || field === current.status)
                    spec.fields.splice(start, Infinity, ...current.fields(), reason);
                if (field === current.on) {
                    const { stock } = rebuild(edits.length);
                    spec.fields.splice(start + current.fields().length);
                    finish(stock);
                }
                return;
            }
            if (field === lastRoot) {
                const { stock } = rebuild(0);
                if (!edits.length) {
                    spec.fields.splice(start);
                    finish(stock);
                }
                return;
            }
            if (spec.fields.indexOf(field) < start - 1) return;
            if (field === mode && mode.value === 'keep') {
                const { stock } = rebuild(edits.length);
                spec.fields.splice(start);
                finish(stock);
                return;
            }
            const index = field === mode ? -1 : edits.findIndex((e) => e.fields().includes(field));
            const current = edits[index];
            if (current && field === current.input) {
                current.dest.options = destinations(api, rebuild(index).stock.get(field.value)!.room);
                return;
            }
            if (current && field !== current.status && field !== current.on) return;
            const count = index + 1;
            const next = !current || field === current.on;
            const stock = next ? rebuild(count).stock : undefined;
            if (stock) edits[count]?.prepare(stock);
            const end = next ? count + 1 : count;
            spec.fields.splice(start, Infinity, ...edits.slice(0, end).flatMap((e) => e.fields()));
            if (stock && count === edits.length) finish(stock);
            else spec.fields.push(reason);
        };
        return spec;
    }
    return {
        guide,
        descendants: () =>
            root.direct
                ? [rebuild(edits.length).descendants[Number(mode.value)]!]
                : mode.value === 'edit'
                  ? rebuild(edits.length).descendants
                  : undefined,
        references: (): ReferenceChoice[] =>
            Array.from(refs, ([chamber_id, f]) => ({ chamber_id, lot_id: Number(f.value) })),
    };
}
