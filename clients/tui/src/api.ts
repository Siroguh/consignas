import { Database } from 'bun:sqlite';
import { mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import type { Changes, Incidents } from './commands';
import type { Draft } from './plans';
import type { Page } from './views';

export type Query = Record<string, string | number | boolean | undefined>;
export type Scope = 'production' | 'plans' | 'catalogue';
type Operator = {
    actor_id: number;
    can_write_production: boolean;
    can_write_plans?: boolean;
    can_write_catalogue?: boolean;
};
export type Lot = { id: number; code: string; created_on: string; initial_quantity: string };
export type Chamber = {
    id: number;
    name: string;
    code: string;
    kind: 'chamber' | 'storage' | 'terminal';
    archived_at: string | null;
    catalogue_revision: number;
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
    active_manual_id: number | null;
    nominal: Limits | null;
    reference_lot_id: number | null;
    step_id: number | null;
    next_stage_on: string | null;
    participants: { lot_id: number; quantity: string; portion_ids: number[]; step_id: number | null }[];
};
export type Method = 'POST' | 'PATCH' | 'DELETE';
export type Command = { path: string; body: string; summary: string; method: Method };
export type Receipt =
    | { navigate: Page }
    | { operation_id: number; lot_id: number }
    | { incident_id: number }
    | {
          saved: true;
          deletedIncident?: number;
          registration?: number;
          mapping?: number;
          plan?: number;
          publication?: { plan: number; chamber?: number };
          sensor?: { id: number; name: string };
      }
    | { review: Command }
    | { local: true; discard?: boolean };

export class Rejection extends Error {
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
            server TEXT, actor INTEGER, path TEXT, body TEXT, summary TEXT, method TEXT NOT NULL DEFAULT 'POST', PRIMARY KEY(server,actor))`);
        if (!this.db.query("SELECT 1 FROM pragma_table_info('pending') WHERE name='method'").get())
            this.db.run("ALTER TABLE pending ADD COLUMN method TEXT NOT NULL DEFAULT 'POST'");
        this.db.run(`CREATE TABLE IF NOT EXISTS favorite_sensors (
            server TEXT, actor INTEGER, sensor INTEGER, PRIMARY KEY(server,actor,sensor))`);
        this.db.run(`CREATE TABLE IF NOT EXISTS plan_drafts (
            server TEXT, actor INTEGER, target TEXT, content TEXT, PRIMARY KEY(server,actor,target))`);
    }

    close() {
        this.lifetime.abort();
        this.db.close();
    }

    async endTerminalSession() {
        // The renderer has already cancelled normal requests. An unreachable API expires the session by TTL.
        await fetch(`${this.url}/terminal-sessions/current`, {
            method: 'DELETE',
            redirect: 'error',
            headers: { Authorization: `Bearer ${this.token}` },
            signal: AbortSignal.timeout(2000),
        }).catch(() => {});
    }

    private async request<T>(path: string, query: Query, body?: string, method: Method | 'GET' = 'GET'): Promise<T> {
        const url = new URL(this.url + path);
        for (const [k, v] of Object.entries(query)) if (v !== undefined) url.searchParams.set(k, String(v));
        const response = await fetch(url, {
            method,
            ...(body !== undefined && { body }),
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

    can(scope: Scope) {
        if (!this.operator) return false;
        const allowed = this.operator[`can_write_${scope}`];
        if (allowed !== undefined) return allowed === true;
        // Earlier servers only report production; additional scopes are display hints, never authorization.
        return (
            scope !== 'production' && (process.env.CONSIGNAS_SCOPES ?? '').split(',').some((s) => s.trim() === scope)
        );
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
            .query<Command, [string, number]>('SELECT path,body,summary,method FROM pending WHERE server=? AND actor=?')
            .get(this.url, this.operator.actor_id);
    }

    planDraft(target: string): Draft | undefined {
        const row = this.db
            .query<{ content: string }, [string, number, string]>(
                'SELECT content FROM plan_drafts WHERE server=? AND actor=? AND target=?',
            )
            .get(this.url, this.operator!.actor_id, target);
        return row ? JSON.parse(row.content) : undefined;
    }

    savePlanDraft(target: string, draft?: Draft) {
        const args = [this.url, this.operator!.actor_id, target];
        if (draft) this.db.run('INSERT OR REPLACE INTO plan_drafts VALUES (?,?,?,?)', [...args, JSON.stringify(draft)]);
        else this.db.run('DELETE FROM plan_drafts WHERE server=? AND actor=? AND target=?', args);
    }

    favorites() {
        if (!this.operator) return new Set<number>();
        const rows = this.db
            .query<{ sensor: number }, [string, number]>(
                'SELECT sensor FROM favorite_sensors WHERE server=? AND actor=? ORDER BY rowid',
            )
            .all(this.url, this.operator.actor_id);
        return new Set(rows.map((r) => r.sensor));
    }

    toggleFavorite(sensor: number) {
        const remove = this.favorites().has(sensor);
        this.db.run(
            remove
                ? 'DELETE FROM favorite_sensors WHERE server=? AND actor=? AND sensor=?'
                : 'INSERT OR IGNORE INTO favorite_sensors VALUES (?,?,?)',
            [this.url, this.operator!.actor_id, sensor],
        );
    }

    send<P extends keyof Changes>(
        path: P,
        data: Changes[NoInfer<P>] & { reason: string },
        summary: string,
        method?: Method,
    ): Promise<Receipt>;
    send<P extends keyof Incidents>(
        path: P,
        data: Incidents[NoInfer<P>],
        summary: string,
        method?: Method,
    ): Promise<Receipt>;
    async send(path: string, data: object, summary: string, method: Method = 'POST'): Promise<Receipt> {
        const body = JSON.stringify({ ...data, command_id: crypto.randomUUID() });
        return this.submit({ path, body, summary, method });
    }

    async submit(command: Command) {
        const { path, body, summary, method } = command;
        const saved = this.db.run(
            'INSERT OR IGNORE INTO pending (server,actor,path,body,summary,method) VALUES (?,?,?,?,?,?)',
            [this.url, this.operator!.actor_id, path, body, summary, method],
        );
        if (!saved.changes) throw Error('Ya hay una operación pendiente. Pulsa u para revisarla.');
        return this.retry(command);
    }

    async retry(command: Command): Promise<Receipt> {
        const actor = this.operator!.actor_id;
        const clear = () =>
            this.db.run('DELETE FROM pending WHERE server=? AND actor=? AND body=?', [this.url, actor, command.body]);
        try {
            const result = await this.request<{
                operation_id?: number;
                lot_id?: number;
                incident_id?: number;
                id?: number;
                name?: string;
                chamber_id?: number;
                registration_id?: number;
                plan_id?: number;
                review_required?: boolean;
                changes?: unknown;
                data?: { id: number };
            }>(command.path, {}, command.body, command.method);
            if (result.review_required && result.changes) {
                const body = JSON.stringify({ ...JSON.parse(command.body), reviewed_changes: result.changes });
                clear();
                return { review: { ...command, body } };
            }
            const incident = command.path.startsWith('/incidents')
                ? (result.data?.id ?? result.incident_id)
                : undefined;
            const lot = result.operation_id && result.lot_id;
            if (!incident && !lot && !(result.id || result.chamber_id || result.registration_id))
                throw Error('Falta el comprobante.');
            if (result.plan_id && !JSON.parse(command.body).source_plan_id) this.savePlanDraft(command.path);
            clear();
            if (incident && command.method === 'DELETE') return { saved: true, deletedIncident: incident };
            if (incident) return { incident_id: incident };
            if (lot) return { operation_id: result.operation_id!, lot_id: lot };
            const sensor =
                command.path.startsWith('/sensors/') && result.id && result.name
                    ? { id: result.id, name: result.name }
                    : undefined;
            const chamber = command.path.match(/^\/chambers\/(\d+)\/plan$/)?.[1];
            const publication = result.plan_id
                ? { plan: result.plan_id, chamber: chamber ? Number(chamber) : undefined }
                : undefined;
            return {
                saved: true,
                registration: result.registration_id,
                mapping: Number(command.path.match(/^\/sensors\/(\d+)\/mappings$/)?.[1]) || undefined,
                plan: command.path === '/plans' ? result.id : undefined,
                sensor,
                publication,
            };
        } catch (error) {
            if (error instanceof Rejection && [400, 403, 404, 409, 413, 422].includes(error.status)) {
                clear();
                throw error;
            }
            throw Error(`${error instanceof Error ? error.message : 'Error de envío'} Sin confirmar · u Reintentar`);
        }
    }
}
