import { Database } from 'bun:sqlite';
import { mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

type Query = Record<string, string | number | boolean | undefined>;
type Operator = { actor_id: number; can_write_production: boolean };
export type Lot = { id: number; code: string; created_on: string; initial_quantity: string };
export type Chamber = {
    id: number;
    name: string;
    code: string;
    kind: 'chamber' | 'storage' | 'terminal';
    archived_at: string | null;
};
export type Portion = {
    id: number;
    chamber_id: number;
    quantity: string;
    occurred_on: string;
    finished: boolean;
    parent_id: number | null;
    fact_basis: string;
};
export type Limits = { temperature_min: string; temperature_max: string; humidity_min: string; humidity_max: string };
export type State = {
    mode: 'manual' | 'automatic' | 'empty' | 'unassigned';
    applied: Limits | null;
    nominal: Limits | null;
    reference_lot_id: number | null;
    step_id: number | null;
    next_stage_on: string | null;
    participants: { lot_id: number; quantity: string; portion_ids: number[] }[];
};
export type Command = { path: string; body: string; summary: string };
export type Receipt = { operation_id: number; lot_id: number } | { incident_id: number };

class Rejection extends Error {
    constructor(
        public status: number,
        message: string,
    ) {
        super(message);
    }
}

export class Api {
    readonly url: string;
    private readonly db: Database;
    private readonly lifetime = new AbortController();
    operator?: Operator;
    chambers: Chamber[] = [];

    constructor(
        url: string,
        private token: string,
    ) {
        const base = new URL(url);
        if (!['http:', 'https:'].includes(base.protocol) || base.username || base.password || base.search || base.hash)
            throw Error('CONSIGNAS_API_URL debe ser una URL HTTP de la API sin credenciales ni parámetros.');
        this.url = base.href.replace(/\/+$/, '');
        const dir = join(process.env.XDG_STATE_HOME || join(homedir(), '.local/state'), 'consignas');
        mkdirSync(dir, { recursive: true, mode: 0o700 });
        this.db = new Database(join(dir, 'operaciones.sqlite'));
        this.db.run(`CREATE TABLE IF NOT EXISTS pending (
            server TEXT, actor INTEGER, path TEXT, body TEXT, summary TEXT, PRIMARY KEY(server,actor))`);
    }

    close() {
        this.lifetime.abort();
        this.db.close();
    }

    private async request<T>(path: string, query: Query, body?: string): Promise<T> {
        const url = new URL(this.url + path);
        for (const [k, v] of Object.entries(query)) if (v !== undefined) url.searchParams.set(k, String(v));
        const response = await fetch(url, {
            method: body ? 'POST' : 'GET',
            body,
            redirect: 'error',
            headers: {
                Accept: 'application/json',
                Authorization: `Bearer ${this.token}`,
                ...(body && { 'Content-Type': 'application/json' }),
            },
            signal: AbortSignal.any([this.lifetime.signal, AbortSignal.timeout(20000)]),
        }).catch(() => {
            throw Error('Sin respuesta de la API. Comprueba la conexión.');
        });
        if (!response.ok) {
            const reasons: Record<number, string> = {
                401: 'Clave de operador no válida o caducada.',
                403: 'Sin permiso para esta acción.',
                404: 'Recurso no disponible. Actualiza la vista.',
                409: 'Los datos han cambiado. Actualiza y vuelve a elegir.',
                422: 'Revisa los datos de la operación.',
            };
            const error = (await response.json().catch(() => null)) as { errors?: Record<string, string[]> } | null;
            const detail = Object.values(error?.errors ?? {})
                .flat()
                .join(' ');
            throw new Rejection(
                response.status,
                [reasons[response.status] || `API: HTTP ${response.status}`, detail].join(' ').trim(),
            );
        }
        return (await response.json()) as T;
    }

    get<T>(path: string, query: Query = {}) {
        return this.request<T>(path, query);
    }

    async connect() {
        const [operator, rooms] = await Promise.all([
            this.get<Operator>('/operator'),
            this.pages<Chamber>('/chambers', { include_archived: true }),
        ]);
        this.operator = operator;
        this.chambers = rooms;
    }

    async pages<T>(path: string, query: Query = {}) {
        const rows: T[] = [];
        for (let page = 1; ; page++) {
            const result = await this.get<{ data: T[]; next_page_url: string | null }>(path, {
                ...query,
                page,
                per_page: 100,
            });
            rows.push(...result.data);
            if (!result.next_page_url) return rows;
        }
    }

    async cursor<T>(path: string, query: Query = {}, direction: 'after' | 'before' = 'after') {
        const rows: T[] = [];
        let cursor: number | undefined;
        do {
            const result = await this.get<{ data: T[]; next_after?: number; next_before?: number }>(path, {
                ...query,
                limit: 100,
                [direction]: cursor,
            });
            rows.push(...result.data);
            cursor = direction === 'after' ? result.next_after : result.next_before;
        } while (cursor);
        return rows;
    }

    chamber(id: number) {
        return this.chambers.find((c) => c.id === id)?.name ?? `Cámara #${id}`;
    }
    portions(id: number) {
        return this.cursor<Portion>(`/lots/${id}/portions`);
    }
    async lookup(code: string) {
        const { data } = await this.get<{ data: Lot[] }>('/lots', { code });
        if (data.length !== 1 || data[0]?.code !== code) throw Error('No se encontró un lote único con ese código.');
        return data[0];
    }

    pending() {
        if (!this.operator) return null;
        return this.db
            .query<Command, [string, number]>('SELECT path,body,summary FROM pending WHERE server=? AND actor=?')
            .get(this.url, this.operator.actor_id);
    }

    async send(path: string, data: Record<string, string | number | undefined>, summary: string): Promise<Receipt> {
        const body = JSON.stringify({ ...data, command_id: crypto.randomUUID() });
        const saved = this.db.run('INSERT OR IGNORE INTO pending VALUES (?,?,?,?,?)', [
            this.url,
            this.operator!.actor_id,
            path,
            body,
            summary,
        ]);
        if (!saved.changes) throw Error('Ya hay una operación pendiente. Pulsa u para revisarla.');
        return this.retry({ path, body, summary });
    }

    async retry(command: Command): Promise<Receipt> {
        const actor = this.operator!.actor_id;
        const clear = () =>
            this.db.run('DELETE FROM pending WHERE server=? AND actor=? AND body=?', [this.url, actor, command.body]);
        try {
            const result = await this.request<{
                operation_id: number;
                lot_id: number;
                incident_id: number;
                data?: { id: number };
            }>(command.path, {}, command.body);
            const incident = command.path === '/incidents' ? result.data?.id : result.incident_id;
            if (!incident && !(result.operation_id && result.lot_id)) throw Error('Falta el comprobante.');
            clear();
            return incident ? { incident_id: incident } : { operation_id: result.operation_id, lot_id: result.lot_id };
        } catch (error) {
            if (error instanceof Rejection && [400, 409, 422].includes(error.status)) {
                clear();
                throw error;
            }
            throw Error(`${error instanceof Error ? error.message : 'Error de envío'} Sin confirmar · u Reintentar`);
        }
    }
}
