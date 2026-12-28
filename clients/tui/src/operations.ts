import type { Api, Command, Lot, Receipt, Scope, Method, Limits, Portion } from './api';
import type { Changes } from './commands';
import { section, today, type Detail, type Operation, type Page } from './views';

type Option = { id: number | string; name: string };
export type Field = {
    label: string;
    value: string;
    options?: Option[];
    limit?: number;
    optional?: boolean;
    validate?: (value: string) => void;
};
export const text = (label: string, value = '', limit = 4096): Field => ({ label, value, limit });
export const choice = (label: string, options: Option[], value: string | number = ''): Field => ({
    label,
    value: String(value),
    options,
});
export const select = (label: string, entries: Record<string, string>, value = '') =>
    choice(
        label,
        Object.entries(entries).map(([id, name]) => ({ id, name })),
        value,
    );
export const date = (label: string, value = '', optional = false): Field => ({
    ...text(label + ' (AAAA-MM-DD)', value, 10),
    optional,
    validate(v) {
        if (
            !/^\d{4}-\d\d-\d\d$/.test(v) ||
            !Number.isFinite(Date.parse(v)) ||
            new Date(v).toISOString().slice(0, 10) !== v ||
            v > today() ||
            v.startsWith('0000')
        )
            throw Error('Fecha no válida. Usa AAAA-MM-DD, hasta hoy.');
    },
});
export const positive = (label: string, value = '', optional = false, max?: number): Field => ({
    ...text(label, value.replace(/\.0+$/, ''), 80),
    optional,
    validate(v) {
        if (!/^[1-9]\d*$/.test(v) || (max !== undefined && Number(v) > max))
            throw Error(`${label}: indica un entero positivo${max !== undefined ? ` de hasta ${max}` : ''}.`);
    },
});
export function decimal(label: string, value = '', min = -Infinity, max = Infinity): Field {
    const f = text(label, value, 80);
    f.validate = (v) => {
        f.value = v.replace(',', '.');
        if (!/^-?\d+(?:\.\d+)?$/.test(f.value) || Number(f.value) < min || Number(f.value) > max)
            throw Error(`${label}: valor no válido.`);
    };
    return f;
}
export function climate(l?: Limits | null) {
    const a = decimal('Temperatura mínima °C', l?.temperature_min),
        b = decimal('Temperatura máxima °C', l?.temperature_max);
    const c = decimal('Humedad mínima %', l?.humidity_min, 0, 100),
        d = decimal('Humedad máxima %', l?.humidity_max, 0, 100);
    return {
        fields: [a, b, c, d],
        value() {
            if (Number(a.value) > Number(b.value) || Number(c.value) > Number(d.value))
                throw Error('El máximo debe ser igual o superior al mínimo.');
            return { temperature_min: a.value, temperature_max: b.value, humidity_min: c.value, humidity_max: d.value };
        },
    };
}
export type Spec = {
    title: string;
    submitLabel?: string;
    fields: Field[];
    context?: Detail[];
    local?: 'save' | 'discard' | 'query';
    check?: () => void;
    preview?: () => Detail[];
    advance?: (field: Field) => Promise<void>;
    submit: (summary: string) => Promise<Receipt>;
};
export type Edit = { kind: 'edit'; scope: Scope; prepare: (api: Api) => Spec | Promise<Spec> };
export type Search = { kind: 'query'; prepare: Edit['prepare'] };
export const query = (
    title: string,
    build: (api: Api) => { fields: Field[]; page: () => Page | Promise<Page> },
): Search => ({
    kind: 'query',
    prepare(api) {
        const { fields, page } = build(api);
        return { title, fields, local: 'query', submit: async () => ({ navigate: await page() }) };
    },
});
export const edit = (scope: Scope, prepare: Edit['prepare']): Edit => ({ kind: 'edit', scope, prepare });
export function change<P extends keyof Changes>(
    api: Api,
    title: string,
    path: P,
    fields: Field[],
    body: () => Changes[NoInfer<P>],
    context: Detail[] = [],
    method: Method = 'POST',
): Spec {
    const reason = text('Motivo');
    return {
        title,
        fields: [...fields, reason],
        context,
        check: () => body(),
        submit: (summary) => api.send(path, { ...body(), reason: reason.value }, summary, method),
    };
}
export const pieces = (s: string) => BigInt(s.replace(/\.0+$/, ''));
export const initialRoom = 'villarroya-01-01-102';
export function transferOn(received: string) {
    const date = new Date(received);
    date.setUTCDate(date.getUTCDate() + 15);
    return date.toISOString().slice(0, 10);
}
export const transferPreview =
    (on: Field, label = 'Traslado automático') =>
    (): Detail[] =>
        /^\d{4}-\d\d-\d\d$/.test(on.value) && Number.isFinite(Date.parse(on.value))
            ? [{ label, text: transferOn(on.value) }]
            : [];
export const destinations = (api: Api, source?: number) =>
    api.chambers
        .filter((c) => !c.archived_at && c.id !== source)
        .map((c) => ({
            id: c.id,
            name:
                c.kind === 'terminal'
                    ? 'Finalizado · salida definitiva'
                    : c.name + (c.kind === 'storage' ? ' · Almacén' : ''),
        }));
export const intakeRooms = (api: Api) =>
    api.chambers.filter((c) => !c.archived_at && c.kind === 'chamber' && c.code !== initialRoom);

async function departureReference(api: Api, portion: number) {
    const ids = await api.get<number[]>(`/lot-portions/${portion}/departure-reference-choices`);
    if (!ids.length) return;
    const options = await Promise.all(
        ids.map(async (id) => {
            const { data } = await api.get<{ data: Lot }>(`/lots/${id}`);
            return { id, name: `${data.code} (#${id})` };
        }),
    );
    return choice('Nueva referencia en origen', options);
}

export function distribute(lot: Lot, p: Portion, revision: number, due?: string) {
    return edit('production', (api) => {
        const rooms = api.chambers.filter((r) => !r.archived_at && r.kind === 'chamber' && r.id !== p.chamber_id);
        if (!rooms.length) throw Error('Sin cámaras disponibles.');
        const available = pieces(p.quantity);
        const since = due && due > p.occurred_on ? due : p.occurred_on;
        const on = date('Fecha del reparto', today());
        const count = positive('Número de cámaras', '1', false, Math.min(rooms.length, Number(available)));
        const rows: { dest: Field; qty: Field }[] = [];
        let reference: Field | undefined;
        const left = () =>
            available - rows.reduce((sum, { qty }) => sum + (/^\d+$/.test(qty.value) ? pieces(qty.value) : 0n), 0n);
        const spec = change(
            api,
            `${lot.code} · Repartir entre cámaras`,
            `/lot-portions/${p.id}/distributions`,
            [on, count],
            () => ({
                expected_route_revision: revision,
                occurred_on: on.value,
                allocations: rows.map(({ dest, qty }) => ({ destination_id: Number(dest.value), quantity: qty.value })),
                next_reference_lot_id: reference ? Number(reference.value) : undefined,
            }),
            [
                { label: 'Origen', text: api.chamber(p.chamber_id) },
                { label: 'Disponibles', text: `${available} piezas desde ${since}` },
            ],
        );
        const reason = spec.fields.at(-1)!;
        spec.preview = () => [{ label: 'Quedan en origen', text: `${left()} piezas`, warn: left() < 0n }];
        spec.advance = async (field) => {
            if (field === on && on.value < since) throw Error(`Puedes repartir desde ${since}.`);
            if (field === count && Number(count.value) !== rows.length) {
                reference = undefined;
                rows.length = 0;
                for (let n = 1; n <= Number(count.value); n++)
                    rows.push({
                        dest: choice(`Cámara ${n}`, rooms),
                        qty: positive(`Piezas ${n}`, count.value === '1' ? String(available) : ''),
                    });
                spec.fields.splice(2, Infinity, ...rows.flatMap(({ dest, qty }) => [dest, qty]), reason);
            }
            const index = rows.findIndex(({ qty, dest }) => field === qty || field === dest);
            if (index < 0) return;
            const previous = rows.slice(0, index);
            if (field === rows[index]!.dest) {
                if (previous.some(({ dest }) => dest.value === field.value))
                    throw Error('Esa cámara ya está en el reparto.');
                return;
            }
            const remaining =
                available - previous.reduce((sum, { qty }) => sum + pieces(qty.value), 0n) - pieces(field.value);
            if (remaining < BigInt(rows.length - index - 1)) throw Error('No hay suficientes piezas para el reparto.');
            const next = rows[index + 1];
            if (next) {
                if (index === rows.length - 2 && !next.qty.value) next.qty.value = String(remaining);
                return;
            }
            reference = remaining === 0n ? await departureReference(api, p.id) : undefined;
            spec.fields.splice(2 + 2 * rows.length, Infinity, ...(reference ? [reference] : []), reason);
        };
        return spec;
    });
}

export function prepare(api: Api, op: Operation): Spec | Promise<Spec> {
    if (op.kind === 'edit' || op.kind === 'query') return op.prepare(api);
    const on = date('Fecha física', today());
    if (op.kind === 'action' || op.kind === 'note') {
        const description = text('Descripción', '', 10000);
        if (op.kind === 'action')
            return {
                title: `Incidencia #${op.id} · Nueva actuación`,
                fields: [description],
                submit: (summary) =>
                    api.send(`/incidents/${op.id}/actions`, { description: description.value }, summary),
            };
        const title = text('Título', '', 255);
        return {
            title: `${op.lot.code} · Registrar incidencia`,
            fields: [title, on, description],
            submit: (summary) =>
                api.send(
                    '/incidents',
                    { lot_id: op.lot.id, title: title.value, description: description.value, occurred_on: on.value },
                    summary,
                ),
        };
    }
    if (op.kind === 'receive') {
        const code = text('Código de lote', '', 255),
            qty = positive('Piezas');
        const spec = change(
            api,
            'Recepción de lote',
            '/lots',
            [code, qty, on],
            () => ({
                code: code.value,
                quantity: qty.value,
                occurred_on: on.value,
            }),
            [{ label: 'Entrada', text: '102', tone: 'accent' }],
        );
        spec.preview = transferPreview(on, 'Reparto manual desde');
        return spec;
    }
    const { portion: p, lot } = op;
    const total = pieces(p.quantity),
        qty = positive('Piezas', String(total)),
        dest = choice('Destino', destinations(api, p.chamber_id));
    let reference: Field | undefined;
    const spec = change(
        api,
        `${lot.code} · Mover porción #${p.id}`,
        `/lot-portions/${p.id}/movements`,
        [dest, qty, on],
        () => ({
            quantity: qty.value,
            destination_id: Number(dest.value),
            occurred_on: on.value,
            next_reference_lot_id: reference ? Number(reference.value) : undefined,
        }),
        [
            { label: 'Origen', text: api.chamber(p.chamber_id), tone: 'humidity' },
            { label: 'Disponibles', text: `${p.quantity} ud`, tone: 'accent' },
            ...(p.parent_id ? [{ label: 'Procedencia', text: `Porción #${p.parent_id}` }] : []),
        ],
    );
    spec.preview = () => {
        if (!/^\d+$/.test(qty.value)) return [];
        const left = total - BigInt(qty.value);
        if (left < 0n) return [{ text: 'Cantidad superior a la disponible', warn: true }];
        return [
            section('Reparto de la porción'),
            {
                text: 'Salida',
                indicator: { value: `${qty.value} ud`, ratio: Number(qty.value) / Number(total) },
                tone: 'humidity',
            },
            {
                text: 'En origen',
                indicator: { value: `${left} ud`, ratio: Number(left) / Number(total) },
                tone: 'lilac',
            },
        ];
    };
    spec.advance = async (f) => {
        if (f === on && on.value < p.occurred_on) throw Error(`La porción está disponible desde ${p.occurred_on}.`);
        if (f !== qty) return;
        if (BigInt(f.value) > total) throw Error('La cantidad supera las piezas disponibles.');
        if (reference) spec.fields.pop();
        reference = undefined;
        if (BigInt(f.value) !== total) return;
        reference = await departureReference(api, p.id);
        if (reference) spec.fields.push(reference);
    };
    const submit = spec.submit;
    spec.submit = async (summary) => {
        const current = (await api.portions(lot.id)).find((item) => item.id === p.id);
        if (
            !current ||
            current.finished ||
            current.quantity !== p.quantity ||
            current.chamber_id !== p.chamber_id ||
            current.occurred_on !== p.occurred_on
        )
            throw Error('La porción ha cambiado. Vuelve a elegir el origen.');
        return submit(summary);
    };
    return spec;
}

export class Form {
    index = 0;
    reviewing = false;

    constructor(private spec: Spec) {}
    get title() {
        return this.spec.title;
    }
    get submitLabel() {
        return this.spec.submitLabel ?? 'Confirmar';
    }
    get local() {
        return this.spec.local;
    }
    get fields() {
        return this.spec.fields;
    }

    get current() {
        return this.fields[this.index]!;
    }
    get lines(): (Detail & { option?: number })[] {
        const context = this.spec.context ?? [];
        return [
            ...(context.length ? [section('Datos de referencia'), ...context] : []),
            section(
                this.local === 'query'
                    ? 'Parámetros de consulta'
                    : this.reviewing
                      ? 'Resumen'
                      : 'Datos de la operación',
            ),
            ...this.fields.map((f, index): Detail & { option?: number } => ({
                label: f.label,
                text: f.options ? (f.options.find((o) => String(o.id) === f.value)?.name ?? '—') : f.value || '—',
                tone: this.reviewing || index < this.index ? 'accent' : index === this.index ? 'humidity' : 'muted',
                option: !this.reviewing && index <= this.index ? index : undefined,
            })),
            ...(this.spec.preview?.() ?? []),
        ];
    }
    get option() {
        return this.current.options?.findIndex((o) => String(o.id) === this.current.value) ?? -1;
    }
    choose(delta: number) {
        const options = this.current.options!;
        const next = options[Math.max(0, Math.min(options.length - 1, this.option + delta))];
        if (next) this.current.value = String(next.id);
    }
    back() {
        if (this.reviewing) this.reviewing = false;
        else if (this.index > 0) this.index--;
        else return false;
        return true;
    }
    async advance() {
        const f = this.current;
        f.value = f.value.trim();
        if (f.options?.length === 0) throw Error(`${f.label}: sin opciones disponibles.`);
        if ((!f.value && !f.optional) || (f.options && this.option < 0))
            throw Error(`${f.label}: ${f.options ? 'elige con ↑↓' : 'campo obligatorio'}.`);
        if (f.value) f.validate?.(f.value);
        await this.spec.advance?.(f);
        if (this.index === this.fields.length - 1) {
            this.spec.check?.();
            this.reviewing = true;
        } else this.index++;
    }

    async confirm(): Promise<Receipt> {
        if (!this.reviewing) throw Error('Revisa la operación antes de confirmar.');
        const summary = [
            this.title,
            ...this.lines.map((l) => [l.label, l.text, l.indicator?.value].filter(Boolean).join('   ')),
        ].join('\n');
        return this.spec.submit(summary);
    }
}

export function recovery(command: Command, api: Api, review = false): Detail[] {
    const [title, ...lines] = command.summary.split('\n');
    const body = JSON.parse(command.body);
    const changes = body.reviewed_changes;
    const effects: Detail[] = [];
    if (changes) {
        if (changes.initial_quantity)
            effects.push(section('Cantidad inicial'), {
                label: api.chamber(changes.chamber_id),
                text: `${changes.before_quantity} → ${changes.initial_quantity} ud`,
                tone: 'accent',
            });
        if (changes.received_on)
            effects.push(section('Recepción corregida'), {
                label: changes.received_on,
                text: api.chamber(changes.destination_id),
            });
        for (const m of changes.movements ?? changes) {
            effects.push(section(`Movimiento #${m.movement_id} · r${m.expected_revision}`));
            effects.push({
                label: 'Origen',
                text: m.input.portion_id
                    ? `Porción #${m.input.portion_id} · ${api.chamber(m.input.chamber_id)}`
                    : `Movimiento #${m.input.movement_id} · ${m.input.branch === 'moved' ? 'Salida' : m.input.branch === 'restored' ? 'Restituida' : 'Resto'}`,
            });
            for (const [label, v] of [
                ['Antes', m.before],
                ['Después', m.after],
            ] as const)
                effects.push({
                    label,
                    text: `${v.occurred_on} · ${v.status === 'cancelled' ? 'Anulado' : `${api.chamber(v.destination_id)} · ${v.quantity} ud`}`,
                    tone: label === 'Antes' ? 'muted' : 'accent',
                });
            for (const o of m.outputs)
                effects.push({
                    label: o.branch === 'moved' ? 'Salida' : o.branch === 'restored' ? 'Restituida' : 'Resto',
                    text: `${api.chamber(o.chamber_id)} · ${o.quantity} ud · ${o.starts_on}`,
                });
        }
    }
    return [
        section(review ? 'Cambios en el recorrido' : 'Operación pendiente'),
        { label: 'Operación', text: title!, tone: 'temperature' },
        { label: 'UUID', text: body.command_id, tone: 'lilac' },
        ...effects,
        section('Datos del envío'),
        ...lines.map((text) => {
            const at = text.indexOf('   ');
            return at > 0 ? { label: text.slice(0, at), text: text.slice(at + 3) } : { text };
        }),
    ];
}
