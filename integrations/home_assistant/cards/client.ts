export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Data = { [key: string]: Json };
export type Hass = {
    callWS<T>(message: Record<string, unknown>): Promise<T>;
    states: Record<string, { state: string; attributes: Record<string, unknown> }>;
};
export type Operation = { id: string; path: string; method: string; title: string; group: string };
export type Reply = { ok: boolean; status: number; result: Data };
export type Command = { method: string; path: string; data: Data };
export type Pending = { command: Command; form: Data; uncertain: boolean; review?: Data };

export class Client {
    hass: Hass;
    entry: string;
    constructor(hass: Hass, entry: string) {
        this.hass = hass;
        this.entry = entry;
    }
    async request(method: string, path: string, data?: Data, query?: Data): Promise<Reply> {
        const { response } = await this.hass.callWS<{ response: Reply }>({
            type: 'call_service',
            domain: 'registros_camaras_v2',
            service: 'request',
            service_data: {
                config_entry_id: this.entry,
                method: method.toUpperCase(),
                path,
                ...(data ? { data } : {}),
                ...(query ? { query } : {}),
            },
            return_response: true,
        });
        if (
            !response ||
            typeof response.ok !== 'boolean' ||
            !Number.isInteger(response.status) ||
            !response.result ||
            typeof response.result !== 'object'
        )
            throw new Error('Respuesta no verificable.');
        return response;
    }
    async get(path: string, query?: Data): Promise<Data> {
        const response = await this.request('GET', path, undefined, query);
        if (!response.ok) throw new Error(errorMessage(response));
        return response.result;
    }
}

export function errorMessage(reply: Reply): string {
    const errors = reply.result.errors;
    if (errors && typeof errors === 'object')
        return Object.entries(errors)
            .map(([key, value]) => `${key}: ${Array.isArray(value) ? value.join(' ') : String(value)}`)
            .join('\n');
    return (
        (
            {
                401: 'La clave de operador ha caducado o no es válida.',
                403: 'No tienes permiso para esta operación.',
                404: 'El registro o la operación ya no está disponible.',
                409: 'Los datos han cambiado. Revisa una versión actual antes de guardar.',
                422: 'Revisa los valores, fechas y revisiones del formulario.',
            } as Record<number, string>
        )[reply.status] ?? `La aplicación respondió con el estado ${reply.status}.`
    );
}

export function commandKey(data: Data): string {
    const value = data.command_id ?? data._command_id;
    if (typeof value !== 'string' || !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(value))
        throw new Error('Falta el identificador de operación. Abre de nuevo el formulario.');
    return value;
}

export function verifyResult(command: Command, result: Data): void {
    if (
        !['receipt', 'review'].includes(String(result.kind)) ||
        result.command_id !== commandKey(command.data) ||
        result.action !== command.path ||
        result.method !== command.method.toLowerCase()
    )
        throw new Error('No se pudo verificar el recibo. Reintenta la misma operación.');
}

export class Draft {
    pending?: Pending;
    private storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
    private key: string;
    constructor(storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>, key: string) {
        this.storage = storage;
        this.key = key;
        const stored = storage.getItem(key);
        if (stored) {
            const value = JSON.parse(stored) as Pending;
            commandKey(value.command.data);
            this.pending = value;
        }
    }
    freeze(command: Command, form: Data): Command {
        if (!this.pending) {
            commandKey(command.data);
            this.pending = structuredClone({ command, form, uncertain: false });
            this.save();
        }
        return structuredClone(this.pending.command);
    }
    save() {
        this.storage.setItem(this.key, JSON.stringify(this.pending));
    }
    clear() {
        this.storage.removeItem(this.key);
        this.pending = undefined;
    }
    confirmReview(): Command {
        if (!this.pending?.review) throw new Error('No hay revisión pendiente.');
        const review = this.pending.review;
        const input = review.input as Data;
        if (commandKey(input) !== commandKey(this.pending.command.data))
            throw new Error('La revisión no pertenece a este borrador.');
        this.pending.command.data = { ...structuredClone(input), reviewed_changes: structuredClone(review.changes) };
        delete this.pending.review;
        this.save();
        return structuredClone(this.pending.command);
    }
    async send(client: Client): Promise<Reply> {
        if (!this.pending) throw new Error('No hay operación pendiente.');
        const command = structuredClone(this.pending.command);
        const wasUncertain = this.pending.uncertain;
        this.pending.uncertain = true;
        this.save();
        const reply = await client.request(command.method, command.path, command.data);
        if (!reply.ok) {
            if (!wasUncertain && [400, 401, 403, 404, 409, 413, 422].includes(reply.status)) this.clear();
            return reply;
        }
        verifyResult(command, reply.result);
        if (reply.result.kind === 'review') {
            this.pending!.review = reply.result;
            this.pending!.uncertain = false;
            this.save();
        } else this.clear();
        return reply;
    }
}

export function matchOperation(
    operations: Operation[],
    href: string,
): { operation: Operation; parameters: Data; query: Data; form: boolean } {
    const url = new URL(href, 'https://consignas.invalid');
    if (url.origin !== 'https://consignas.invalid' || !url.pathname.startsWith('/workspace/'))
        throw new Error('Enlace fuera de Consignas.');
    const path = url.pathname.slice('/workspace'.length);
    for (const operation of [...operations].sort((a, b) => Number(a.method === 'get') - Number(b.method === 'get'))) {
        const suffix =
            operation.method === 'get'
                ? ''
                : operation.method === 'patch'
                  ? '/edit'
                  : operation.method === 'delete'
                    ? '/restore'
                    : '/new';
        if (suffix && !path.endsWith(suffix)) continue;
        const actual = (suffix ? path.slice(0, -suffix.length) : path).split('/');
        const expected = operation.path.split('/');
        if (actual.length !== expected.length) continue;
        const parameters: Data = {};
        if (
            expected.every((part, i) => {
                if (!part.startsWith('{')) return part === actual[i];
                const key = part.slice(1, -1);
                if (!(key === 'action' ? /^[0-9a-f-]{36}$/i : /^[1-9][0-9]*$/).test(actual[i])) return false;
                parameters[key] = actual[i];
                return true;
            })
        )
            return { operation, parameters, query: Object.fromEntries(url.searchParams), form: Boolean(suffix) };
    }
    throw new Error('Esta operación no está disponible para tu conexión.');
}
