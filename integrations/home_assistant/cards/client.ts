export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Data = { [key: string]: Json };
export type Hass = {
    callWS<T>(message: Record<string, unknown>): Promise<T>;
    states: Record<string, { state: string; attributes: Record<string, unknown> }>;
};
export type Reply = { ok: boolean; status: number; result: Data };
export type Command = { method: string; path: string; data: Data };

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
    async get<T = Data>(path: string, query?: Data): Promise<T> {
        const read = () => this.request('GET', path, undefined, query);
        const response = await read().catch((error) => {
            if (error?.code !== 'home_assistant_error') throw error;
            return read();
        });
        if (!response.ok) throw new Error(errorMessage(response));
        return response.result as T;
    }
    async list<T>(path: string) {
        const rows: T[] = [];
        for (let page = 1; ; page++) {
            const result = await this.get<{ data: T[]; next_page_url: string | null }>(path, { per_page: 100, page });
            rows.push(...result.data);
            if (!result.next_page_url) return rows;
        }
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
