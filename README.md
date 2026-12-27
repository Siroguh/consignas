# Consignas

Seguimiento de lotes de jamón, recorrido por cámaras y condiciones de curación. Las [reglas de producción](docs/database-plan.es.md) describen las estancias, el cálculo de las consignas y la evaluación de desviaciones.

- **API**: Laravel for Rust y PostgreSQL. Salud en `GET /up`; [recursos](src/routes/api.rs) bajo `/api`.
- **[Integración de Home Assistant](integrations/home_assistant/README.md)**: captura, recuperación desde Recorder, cola local de resúmenes y conexión autenticada.
- **[Tarjetas de Home Assistant](integrations/home_assistant/cards/)**: controles propios para operar desde Lovelace. La API solo proporciona datos y operaciones.
- **[Terminal OpenTUI](clients/tui/)**: seguimiento y edición de producción, incidencias, planes y catálogo. Se ejecuta con Bun en local o [desde el navegador](clients/tui/README.md#terminal-web) mediante ttyd.

## Medición

Cada sensor tiene una ventana por cada cinco minutos UTC con datos. Se guarda la suma, el número de muestras numéricas y totales, los extremos y los instantes de la primera y última muestra. La media se calcula sobre las muestras numéricas. Un hueco permanece sin lectura. La captura directa tiene prioridad sobre Recorder. Los sensores fijos se asignan a la cámara sin fecha de inicio.

## Operaciones

Las operaciones de escritura incluyen `command_id` (UUID); un reintento conserva el identificador y el contenido. Las correcciones usan `PATCH` con la revisión leída y, cuando afectan al recorrido, `expected_route_revision`. Si la API devuelve `review_required`, hay que revisar los cambios y confirmar el mismo comando con `reviewed_changes`.

- `POST /api/lots`: `code`, `quantity` (piezas enteras como texto), `occurred_on` y `reason`. El lote queda en 102 hasta registrar su reparto, como mínimo 15 días naturales de Madrid. Si se indica expresamente `destination_id`, se programa el traslado íntegro al cumplir el plazo. La recepción se corrige en `/api/lots/{id}/intake`.
- `POST /api/lot-portions/{id}/distributions`: `expected_route_revision`, `occurred_on`, `reason`, `allocations` (una entrada por cámara con `destination_id` y `quantity`) y, si hay empate al cambiar de referencia, `next_reference_lot_id`. `GET /api/lots/{id}` devuelve `route_revision` y, para la salida inicial, `intake.pending_portion_id` e `intake.due_on`. El reparto se confirma en una transacción y devuelve los movimientos, la porción restante y su cantidad.
- `POST /api/lot-portions/{id}/movements`: traslado total o parcial. Los borradores de altas tardías se guardan en `/api/lot-registrations` hasta confirmar su distribución.
- `POST /api/chambers/{id}/plan` crea o copia un plan independiente. `POST /api/plans/{id}/versions` publica una versión inmutable. La consigna aplicada se consulta en `/api/chambers/{id}/setpoint`.
- `GET /api/sensors/{id}/reading-windows` acepta `from` y `to` con zona horaria, hasta 31 días. `GET /api/incidents` permite filtrar por `lot_id`.

## Ejecución

Configura `.env` a partir de `.env.example`. `docker compose up -d database` inicia PostgreSQL en `127.0.0.1:55432`. Para ejecutar desde el host necesitas `psql` en el PATH. Con `DATABASE_URL` apuntando a esa base, ejecuta `cargo run -- migrate` y `cargo run -- serve`. `cargo run -- schedule:work` ejecuta periódicamente `production:sync` y `deviations:process`.

El esquema de PostgreSQL incluye el catálogo inicial de cámaras, las categorías de incidencias y los actores de sistema. Al consolidar migraciones, conserva esos datos de referencia en el esquema para las instalaciones nuevas.

El alta `ingestion:enroll <archivo.json>` requiere `installation_key` (UUID), `name`, `epoch_key` y `sensors` con `entity_key`, `name` y `metric` (`temperature` o `humidity`). Configura `HA_INGEST_SOURCE_ID` y `HA_INGEST_TOKEN_SHA256` con el identificador emitido y la huella SHA-256 hexadecimal de la clave de captura. Las claves de operador se emiten con `api:token <actor> <nombre> --write --plans --production --days 365` y se revocan con `api:revoke-token <id>`.

En Dokploy, [compose.dokploy.yaml](compose.dokploy.yaml) ejecuta la API y PostgreSQL como servicios separados en `192.168.1.4`. Nginx Proxy Manager publica `https://consignas.villarroya.org` hacia `192.168.1.4:18080`. La [terminal web](clients/tui/README.md#terminal-web) usa Cloudflare Access en la raíz; `/api` y `/up` quedan fuera del inicio de sesión interactivo. `TRUSTED_PROXIES` admite direcciones IP explícitas separadas por comas.

## Verificación

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npm ci
npm run types:check
npm run cards:test
npm run cards:build
npm run check
```
