import type { Plugin } from 'vite';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { collectReadings, collectSnapshot } from './snapshot';

export function realDataPlugin(): Plugin {
    let cached: { at: number; data: Awaited<ReturnType<typeof collectSnapshot>> } | undefined;
    let pending: ReturnType<typeof collectSnapshot> | undefined;
    const middleware = async (request: IncomingMessage, response: ServerResponse, next: () => void) => {
        const url = new URL(request.url ?? '/', 'http://localhost');
        if (!url.pathname.startsWith('/prototype-api/')) return next();
        response.setHeader('Content-Type', 'application/json; charset=utf-8');
        response.setHeader('Cache-Control', 'no-store');
        if (request.method !== 'GET') {
            response.statusCode = 405;
            response.end(JSON.stringify({ error: 'El prototipo solo consulta datos de la aplicación.' }));
            return;
        }
        try {
            if (url.pathname === '/prototype-api/snapshot') {
                if (!cached || Date.now() - cached.at > 30000) {
                    pending ??= collectSnapshot()
                        .then((data) => {
                            cached = { at: Date.now(), data };
                            return data;
                        })
                        .finally(() => {
                            pending = undefined;
                        });
                    await pending;
                }
                response.end(JSON.stringify(cached!.data));
            } else if (url.pathname === '/prototype-api/readings') {
                const data = await collectReadings(
                    Number(url.searchParams.get('sensor')),
                    url.searchParams.get('from') ?? '',
                    url.searchParams.get('to') ?? '',
                );
                response.end(JSON.stringify({ data }));
            } else {
                response.statusCode = 404;
                response.end(JSON.stringify({ error: 'Recurso no disponible.' }));
            }
        } catch (error) {
            response.statusCode = 502;
            response.end(
                JSON.stringify({
                    error: error instanceof Error ? error.message : 'No se pudieron cargar los datos reales.',
                }),
            );
        }
    };
    return {
        name: 'consignas-real-data',
        configureServer(server) {
            server.middlewares.use(middleware);
        },
        configurePreviewServer(server) {
            server.middlewares.use(middleware);
        },
    };
}
