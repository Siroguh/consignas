import type { Api, Command, Lot, Receipt } from './api';
import { today, type Operation } from './views';

type Option = { id: number; name: string };
export type Field = { label: string; value: string; options?: Option[]; limit?: number };
const text = (label: string, value = '', limit = 4096): Field => ({ label, value, limit });
const choice = (label: string, options: Option[]): Field => ({ label, value: '', options });
const pieces = (s: string) => BigInt(s.replace(/\.0+$/, ''));
const initialRoom = 'villarroya-01-01-102';

export class Form {
    readonly title: string;
    readonly fields: Field[];
    private date = text('Fecha física (AAAA-MM-DD)', today(), 10);
    private quantity = text('Piezas', '', 80);
    private destination = choice('Destino', []);
    private code = text('Código de lote', '', 255);
    private reason = text('Motivo');
    private subject = text('Título', '', 255);
    private description = text('Descripción', '', 10000);
    private reference?: Field;
    private path: string;
    private context: string[] = [];
    index = 0;
    reviewing = false;

    constructor(
        private api: Api,
        private op: Operation,
    ) {
        const rooms = api.chambers.filter((c) => !c.archived_at);
        switch (op.kind) {
            case 'receive':
                this.title = 'Recepción de lote';
                this.path = '/lots';
                this.context = ['102 · 15 días naturales · traslado automático al destino'];
                this.destination = choice(
                    'Cámara posterior',
                    rooms.filter((c) => c.kind === 'chamber' && c.code !== initialRoom),
                );
                this.fields = [this.code, this.quantity, this.date, this.destination, this.reason];
                break;
            case 'move': {
                const p = op.portion;
                this.title = `${op.lot.code} · Mover porción #${p.id}`;
                this.path = `/lot-portions/${p.id}/movements`;
                this.context = [
                    `Origen: ${api.chamber(p.chamber_id)} · ${p.quantity} disponibles${p.parent_id ? ' · de #' + p.parent_id : ''}`,
                ];
                this.destination = choice(
                    'Destino',
                    rooms
                        .filter((c) => c.id !== p.chamber_id)
                        .map((c) => ({
                            id: c.id,
                            name:
                                c.kind === 'terminal'
                                    ? 'Finalizado · salida definitiva'
                                    : c.name + (c.kind === 'storage' ? ' · Almacén' : ''),
                        })),
                );
                this.quantity.value = String(pieces(p.quantity));
                this.fields = [this.destination, this.quantity, this.date, this.reason];
                break;
            }
            case 'note':
                this.path = '/incidents';
                this.title = `${op.lot.code} · Registrar incidencia`;
                this.fields = [this.subject, this.date, this.description];
                break;
            case 'action':
                this.path = `/incidents/${op.id}/actions`;
                this.title = `Incidencia #${op.id} · Nueva actuación`;
                this.fields = [this.description];
        }
    }

    get current() {
        return this.fields[this.index]!;
    }
    get lines() {
        const lines = [
            ...this.context,
            ...this.fields.map(
                (f) => `${f.label}   ${f.options?.find((o) => String(o.id) === f.value)?.name ?? (f.value || '—')}`,
            ),
        ];
        if (this.op.kind === 'move' && /^\d+$/.test(this.quantity.value)) {
            const left = pieces(this.op.portion.quantity) - BigInt(this.quantity.value);
            lines.push(
                left < 0n
                    ? 'Cantidad superior a la disponible'
                    : `Mueve ${this.quantity.value} · Quedan ${left} en origen de esta porción`,
            );
        }
        return lines;
    }
    get selected() {
        return this.context.length + this.index;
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
        if (!f.value) throw Error(`${f.label}: ${f.options ? 'elige con ↑↓' : 'campo obligatorio'}.`);
        if (
            f === this.date &&
            (!/^\d{4}-\d\d-\d\d$/.test(f.value) ||
                !Number.isFinite(Date.parse(f.value)) ||
                new Date(f.value).toISOString().slice(0, 10) !== f.value ||
                f.value > today())
        )
            throw Error('Fecha física no válida. Usa AAAA-MM-DD, hasta hoy.');
        if (f === this.quantity) {
            if (!/^[1-9]\d*$/.test(f.value)) throw Error('Indica un número entero positivo de piezas.');
            if (this.op.kind === 'move') {
                const total = pieces(this.op.portion.quantity);
                if (BigInt(f.value) > total) throw Error('La cantidad supera las piezas disponibles.');
                if (this.reference) this.fields.pop();
                this.reference = undefined;
                if (BigInt(f.value) === total) {
                    const ids = await this.api.get<number[]>(
                        `/lot-portions/${this.op.portion.id}/departure-reference-choices`,
                    );
                    if (ids.length) {
                        const options = await Promise.all(
                            ids.map(async (id) => {
                                const { data } = await this.api.get<{ data: Lot }>(`/lots/${id}`);
                                return { id, name: `${data.code} (#${id})` };
                            }),
                        );
                        this.reference = choice('Nueva referencia en origen', options);
                        this.fields.push(this.reference);
                    }
                }
            }
        }
        if (this.index === this.fields.length - 1) this.reviewing = true;
        else this.index++;
    }

    async confirm(): Promise<Receipt> {
        if (!this.reviewing) throw Error('Revisa la operación antes de confirmar.');
        const summary = [this.title, ...this.lines].join('\n');
        if (this.op.kind === 'action')
            return this.api.send(this.path, { description: this.description.value }, summary);
        if (this.op.kind === 'note')
            return this.api.send(
                this.path,
                {
                    lot_id: this.op.lot.id,
                    title: this.subject.value,
                    description: this.description.value,
                    occurred_on: this.date.value,
                },
                summary,
            );
        if (this.op.kind === 'move') {
            const { lot, portion } = this.op;
            const current = (await this.api.portions(lot.id)).find((p) => p.id === portion.id);
            if (
                !current ||
                current.finished ||
                current.quantity !== portion.quantity ||
                current.chamber_id !== portion.chamber_id ||
                current.occurred_on !== portion.occurred_on
            )
                throw Error('La porción ha cambiado. Vuelve a elegir el origen.');
        }
        return this.api.send(
            this.path,
            {
                code: this.op.kind === 'receive' ? this.code.value : undefined,
                quantity: this.quantity.value,
                destination_id: Number(this.destination.value),
                occurred_on: this.date.value,
                reason: this.reason.value,
                next_reference_lot_id: this.reference ? Number(this.reference.value) : undefined,
            },
            summary,
        );
    }
}

export function recovery(command: Command) {
    return [...command.summary.split('\n'), `UUID  ${JSON.parse(command.body).command_id}`];
}
