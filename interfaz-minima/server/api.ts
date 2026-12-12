import http from 'node:http';
import https from 'node:https';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const origin = process.env.CONSIGNAS_API_ORIGIN ?? 'http://192.168.1.4:18080';
const host = process.env.CONSIGNAS_API_HOST ?? 'consignas.villarroya.org';

async function credential() {
    const contents =
        process.env.CONSIGNAS_API_TOKEN ??
        (await readFile(
            process.env.CONSIGNAS_TOKEN_FILE ??
                fileURLToPath(new URL('../../.local/production-api-token.txt', import.meta.url)),
            'utf8',
        ));
    const token = contents.trim().split(/\r?\n/).at(-1)!;
    if (!/^[A-Za-z0-9_-]{32,256}$/.test(token)) throw new Error('La credencial de lectura no tiene un formato válido.');
    return token;
}

export async function readApi<T = Record<string, any>>(path: string): Promise<T> {
    const token = await credential();
    const url = new URL(`/api/${path}`, origin);
    return new Promise((resolve, reject) => {
        const request = (url.protocol === 'https:' ? https : http).get(
            url,
            {
                headers: { Host: host, Authorization: `Bearer ${token}`, Accept: 'application/json' },
                timeout: 20000,
            },
            (response) => {
                let body = '';
                response.setEncoding('utf8');
                response.on('data', (chunk) => {
                    body += chunk;
                });
                response.on('end', () => {
                    if (response.statusCode !== 200) {
                        reject(
                            new Error(`La API respondió ${response.statusCode} al consultar ${path.split('?')[0]}.`),
                        );
                        return;
                    }
                    try {
                        resolve(JSON.parse(body) as T);
                    } catch {
                        reject(new Error('La aplicación no devolvió datos JSON válidos.'));
                    }
                });
                response.on('error', () => reject(new Error('Se interrumpió la respuesta de la aplicación.')));
            },
        );
        request.on('timeout', () => {
            request.destroy();
            reject(new Error('La aplicación tardó demasiado en responder.'));
        });
        request.on('error', () => reject(new Error('No se pudo conectar con la aplicación de Consignas.')));
    });
}

export async function pages(path: string) {
    const rows: Record<string, any>[] = [];
    let page = 1;
    while (true) {
        const result = await readApi(`${path}${path.includes('?') ? '&' : '?'}per_page=100&page=${page}`);
        rows.push(...result.data);
        if (page >= result.last_page) return rows;
        page++;
    }
}

export async function cursorPages(path: string, cursor: 'after' | 'before' = 'after') {
    const rows: Record<string, any>[] = [];
    let next: number | null = null;
    do {
        const result: Record<string, any> = await readApi(
            `${path}${path.includes('?') ? '&' : '?'}limit=100${next ? `&${cursor}=${next}` : ''}`,
        );
        rows.push(...result.data);
        next = result[`next_${cursor}`];
    } while (next);
    return rows;
}

export async function mapLimited<T, R>(values: T[], map: (value: T) => Promise<R>): Promise<R[]> {
    const results: R[] = [];
    let index = 0;
    await Promise.all(
        Array.from({ length: Math.min(4, values.length) }, async () => {
            while (index < values.length) {
                const i = index++;
                results[i] = await map(values[i]);
            }
        }),
    );
    return results;
}
