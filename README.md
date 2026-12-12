# Consignas

Seguimiento de temperatura y humedad durante la curación del jamón, relacionado con los planes de las cámaras y el recorrido de cada lote.

Las reglas acordadas se conservan en [Decisiones de la aplicación](docs/database-plan.es.md).

- Laravel for Rust y PostgreSQL; empaquetado en Docker.
- API bajo `/api`, salud JSON en `/up` e interfaz React con Inertia protegida por la autenticación de sesión de Laravel.
- La interfaz utiliza los mismos handlers, políticas y acciones de la API. Los formularios no calculan reglas de negocio en el navegador.
- PostgreSQL y la aplicación se ejecutan en dos contenedores separados. El contenedor de la aplicación ejecuta también el procesamiento periódico.
- El despliegue en Dokploy utiliza `compose.dokploy.yaml`. Nginx Proxy Manager publica `https://consignas.villarroya.org` y reenvía a `http://192.168.1.4:18080`. PostgreSQL no publica un puerto en el servidor.
- `TRUSTED_PROXIES` contiene direcciones IPv4 o IPv6 explícitas, separadas por comas; no admite comodines, redes, nombres de host ni entradas vacías. Una configuración inválida impide el arranque; dejar la variable vacía no confía en ningún proxy. Dokploy utiliza `192.168.1.2` para conservar HTTPS en las redirecciones y reconocer las cabeceras reenviadas por Nginx Proxy Manager.
- La integración se distribuye desde este repositorio mediante HACS, con el dominio `registros_camaras_v2`.
- Home Assistant captura, conserva y entrega los reportes. La aplicación calcula las condiciones e incidencias.
- Las cantidades se cuentan en piezas. Cada lote conserva su identidad al dividirse entre cámaras y volver a reunirse.
- Las correcciones conservan la evidencia y atribución anteriores.
- El detalle de documentos sanitarios y avisos queda aplazado.

## Aplicación dentro de Home Assistant

La misma instalación HACS de **Siroguh/consignas** incluye la captura, las acciones
nativas y las tarjetas, escritas para la API actual. No requiere otro repositorio
de tarjetas ni copiar archivos a Home Assistant.

1. Actualiza **Consignas · Registros Cámaras** en HACS y reinicia Home Assistant.
2. En **Dispositivos y servicios → Consignas → Configurar**, introduce una clave
   API de operador de la aplicación. La clave de captura se mantiene separada.
   Sus permisos de catálogo, planes y producción determinan las acciones disponibles.
   Las claves se emiten con `api:token <actor> <nombre> --write --plans --production --days 365`
   en el servidor de Consignas; pueden revocarse con `api:revoke-token <id>`.
3. Recarga el navegador. En **Añadir tarjeta** aparecen **Cámara**, **Nuevo lote**,
   **Movimientos** y **Aplicación**. Selecciona la conexión en el editor visual.
   Para una cámara, selecciona su código y sus sensores físicos.

```yaml
type: custom:consignas-camera-card
entry_id: ID_DE_LA_CONEXION_DE_CONSIGNAS
chamber_code: villarroya-01-01-407
title: 407 Postsalado
temperature_entity: sensor.secadero_407_temperature
humidity_entity: sensor.secadero_407_humidity
```

Las otras tarjetas usan `custom:consignas-lot-card`, `custom:consignas-movement-card`
y `custom:consignas-app-card`, con el mismo `entry_id`. Funcionan tanto en un panel
normal como dentro de un popup de Bubble Card. Las tarjetas antiguas
`custom:registros-*` deben sustituirse explícitamente por estos tipos y la entrada
actual. El recurso antiguo deja de ser necesario cuando ya no se usa en ningún panel.

El módulo `/consignas/consignas-cards.js?v=0.10.3` se registra automáticamente en
los recursos Lovelace de almacenamiento. En modo YAML, añade esa URL como `module`.
El JavaScript se sirve desde la propia integración y su versión se actualiza con HACS.

La tarjeta **Aplicación** permite consultar y editar lotes, movimientos, planes,
cámaras, incidencias y sensores usando los mismos formularios y políticas del servidor.
Los formularios conservan revisiones y cantidades decimales como texto. Las
correcciones con descendientes muestran el cambio concreto antes de confirmarlo.
Una respuesta perdida conserva el comando y su UUID en la sesión del navegador;
al volver a abrir la tarjeta se recupera el mismo borrador para reintentar. No cierres
la sesión del navegador ni borres su almacenamiento mientras haya operaciones sin recibo.

Las lecturas físicas son entidades HA independientes de la consigna. Cada cámara
expone también una entidad **Consigna** con modo, límites, `active_lots`, cantidad,
lote de referencia y siguiente etapa. Un fallo de conexión marca la entidad como
no disponible. Las acciones `registros_camaras_v2.request` requieren administrador
de HA (o una automatización interna) y permiten `return_response`.

El contrato de interfaz está bajo `/api/home-assistant`: catálogo de operaciones,
formularios y recursos presentados. Reutiliza los handlers existentes y una clave
API de operador; la credencial de ingestión no autoriza gestionar producción.
Las fuentes de las tarjetas están en `integrations/home_assistant/cards/`;
`npm run cards:build` genera el módulo incluido en la integración y
`npm run cards:test` verifica navegación, lecturas, reintentos y revisiones.

## Desarrollo local de la interfaz

Con PostgreSQL local disponible y `DATABASE_URL` apuntando a él:

```sh
npm ci
npm run build
cargo run -- migrate
APP_URL=http://localhost:8000 SESSION_SECURE_COOKIE=false cargo run -- serve --host 127.0.0.1 --port 8000
```

Las cuentas se crean mediante `cargo run -- users:create correo nombre --password-file /ruta/privada`; el archivo debe contener una contraseña de al menos 12 caracteres. `--read-only` crea una cuenta de consulta. No hay registro público. Cada cuenta tiene un autor propio para la trazabilidad; los permisos se comprueban en el servidor. La contraseña puede cambiarse desde `/account`.

Los formularios y las listas se definen en el backend. Las horas de los reportes y asignaciones de sensores se introducen en UTC; las fechas de producción conservan el calendario Europe/Madrid. La importación técnica recibe archivos originales sin reconstruir sus bytes.

### Plan propio de cada cámara

En **Cámaras → Plan de la cámara**, se consulta la tabla vigente y se accede a **Modificar y aplicar plan**. Al guardar, el backend publica una nueva versión, incluso si todavía no se han registrado lotes. El cambio entra en vigor desde su instante exacto de publicación, conservando la antigüedad de los lotes y las condiciones históricas anteriores.

- `POST /api/chambers/{chamber}/plan`: crea el plan propio y lo aplica. Acepta una copia independiente de `source_plan_id` o una definición inicial con `title` y `steps`, nunca ambos. Requiere `command_id` y `reason`. Una cámara solo puede tener un plan propio.
- `GET /api/chambers/{chamber}/plan`: consulta el plan y la versión vigentes; `at` permite consultar un instante ISO 8601 exacto, o `on` una fecha. No se combinan ambos filtros.
- `PATCH /api/plans/{plan}`: publica y aplica la definición completa (`title`, `steps`, `reason`, `command_id`, `expected_revision`, `expected_edit_revision`) en una nueva versión.
- `PATCH /api/plans/{plan}/versions/{revision}`: las versiones publicadas son inmutables; devuelve `409` para nuevas ediciones. Los reintentos de operaciones anteriores conservan sus recibos originales.
- `POST /api/plans/{plan}/versions`: publica una nueva versión; para planes de cámara, la aplica automáticamente. Comprueba `expected_revision` y `expected_edit_revision` de la definición base. Las versiones y las cámaras se consultan con sus endpoints habituales.

Las temperaturas y humedades son cadenas decimales exactas. Solo el último paso tiene `duration_days: null`, hasta finalizar el lote. Las escrituras requieren permiso de planes; los cambios son transaccionales y las repeticiones de edición/copia con el mismo `command_id` y contenido devuelven su recibo original.

### Entrada obligatoria y transición inicial

Toda recepción nueva entra en la cámara 102. La estancia inicial es de **15 días naturales de Europe/Madrid**: una entrada en jueves sale el viernes de dos semanas después, también cuando el intervalo cruza un cambio de hora. La salida de 102 y la entrada en la cámara siguiente son la misma fecha calculada, sin reiniciar la antigüedad.

El alta requiere código, piezas enteras, fecha de entrada y cámara siguiente. El backend fija la cámara inicial, la fecha de origen y el vencimiento; la duración no depende de la tabla editable de condiciones. Si el vencimiento ya pasó, el alta materializa el traslado dentro de la misma transacción y publica el control de la ubicación actual. Una transición futura permanece programada, y `production:sync` procesa las vencidas de forma transaccional e idempotente. El contenedor ejecuta este comando cada minuto mediante el programador de Laravel.

Las correcciones de fecha inicial y destino se hacen conjuntamente en la admisión del lote. La salida inicial no se puede trasladar, dividir, cancelar ni corregir por las operaciones manuales de movimientos. Las revisiones conservan los hechos originales y reconstruyen los movimientos posteriores cuando son compatibles. Los lotes anteriores a esta regla conservan su historial y sus operaciones de corrección.

- `POST /api/lots`: `command_id`, `code`, `quantity` (cadena de piezas enteras), `occurred_on` (fecha inicial), `destination_id` y `reason`. Los campos antiguos `chamber_id`, `created_on` y `unit` solo se admiten si coinciden con 102, la fecha inicial y `pieces`, respectivamente.
- `GET /api/lots/{lot}/intake`: admisión vigente, vencimiento calculado y estado de la transición.
- `PATCH /api/lots/{lot}/intake`: `command_id`, `expected_revision` de la admisión, `expected_route_revision`, `reason` y al menos uno de `received_on` o `destination_id`. Los campos omitidos conservan su valor; no se admite `null`.
- `GET /api/lots/{lot}/intake/revisions`: historial paginado con `before` y `limit`, incluida la admisión original como revisión cero; cada revisión puede consultarse en `/revisions/{revision}`.

### Edición y trazabilidad

Las correcciones de entrada o de movimientos que afectan a movimientos posteriores devuelven primero `review_required: true`, `changes` e `input`, sin modificar la producción. La interfaz muestra estos cambios. Para confirmarlos, se reenvía el mismo `input` con `reviewed_changes` igual al documento revisado. Una revisión de recorrido obsoleta o una confirmación diferente devuelve `409`. `descendants` permite declarar explícitamente correcciones de los movimientos posteriores y sus procedencias.

- Las cámaras y almacenes se crean con `POST /api/chambers` y se renombran con `PATCH /api/chambers/{chamber}`. El código y el tipo son identidades estables. El historial de catálogo está en `/changes`.
- `POST /api/chambers/{chamber}/archive` archiva una ubicación vacía, sin control activo ni entradas iniciales pendientes; `DELETE` sobre ese subrecurso la restaura. Ambas operaciones conservan planes e historia y requieren `expected_revision` de catálogo. La cámara 102 y el destino terminal están protegidos.
- `PATCH /api/lots/{lot}` modifica el código, conservando las piezas y el recorrido. Para lotes anteriores también permite corregir `created_on`; en los nuevos la fecha se corrige mediante la admisión. Requiere motivo, clave de comando y revisiones esperadas del lote y del recorrido.
- `GET /api/movements/{movement}` muestra el estado vigente; `PATCH` corrige sus campos o cancela el movimiento con `status: "cancelled"`. Las correcciones reconstruyen los descendientes afectados de forma transaccional. Cancelar un registro erróneo no representa un traslado físico.
- Los historiales de lotes y movimientos incluyen el registro original y sus correcciones. Las porciones se modifican mediante movimientos, conservando su genealogía.
- `GET /api/incidents/{incident}/actions?view=current` muestra una actuación por identidad; sin ese filtro conserva el historial completo. `action_id` permite consultar las revisiones de una actuación concreta.
- Las desviaciones que reaparecen después de una rectificación enlazan con la evidencia anterior. Una incidencia cerrada conserva su gestión y expone `new_evidence_since_closure` cuando cambian los hechos evaluados después del cierre; su detalle permite revisar la evidencia nueva.
- Los formularios conservan el borrador y sus revisiones ante un conflicto. Cargar el estado actual exige descartar explícitamente el borrador; una respuesta de validación no renueva silenciosamente sus precondiciones.

### Datos incompletos y registro histórico

**Registros pendientes → Guardar datos de un lote** conserva lo conocido sin crear ocupación. Código, piezas, fecha inicial y primer destino pueden quedar vacíos. La publicación exige esos datos y confirmación de toda la distribución actual. El registro publicado conserva su declaración original; las correcciones posteriores se hacen en el lote, su admisión, sus movimientos o su conocimiento histórico.

- `POST /api/lot-registrations` y `PATCH /api/lot-registrations/{registration}`: `command_id`, `expected_revision` (0 al crear), `reason` y `document`.
- `document`: `code`, `quantity`, `received_on`, `destination_id`, `current_confirmed`, `movements`, `gaps` y `pending`. Los campos desconocidos son `null` u omitidos. Las listas vacías no confirman por sí solas la ubicación actual.
- Cada hecho en `movements` incluye `input`, `quantity`, `destination_id`, `occurred_on` y `position_confirmation` (false por defecto). `intake` identifica la salida de 102; `1:moved` y `1:remainder` identifican las ramas del primer hecho, y así sucesivamente. Las cantidades siguen siendo piezas enteras, con un máximo de 999 hechos posteriores a la transición inicial.
- Una confirmación de presencia acredita la ubicación desde su fecha de observación, no la fecha física de traslado. Requiere un tramo desconocido que termine ese día. `fact_basis` diferencia esta declaración de un traslado con fecha conocida en movimientos, porciones, recorrido y trazabilidad.
- `gaps` contiene intervalos `{from,to}` de días de Madrid, con final excluido. Son lagunas del lote completo, no de una porción aislada; no se solapan entre sí ni con la estancia inicial obligatoria en 102. El evaluador las clasifica como `unknown_route`, distinto de `no_plan` y de falta de lecturas durante una estancia evaluable. La ausencia de lecturas mantiene la política de ocho horas continuas del plan.
- `POST /api/lot-registrations/{registration}/publication`: `command_id`, `expected_revision` y `reason`; publica el recorrido y su distribución final en una única transacción. Un error conserva el borrador y revierte toda la publicación.
- `GET /api/lot-registrations`, `GET /api/lot-registrations/{registration}` y `GET /api/lot-registrations/{registration}/revisions`: consulta e historial atribuido, con paginación `before` y `limit` en las listas.
- `GET` y `PATCH /api/lots/{lot}/history-knowledge`: consulta o reemplaza la lista completa de lagunas; la escritura requiere `command_id`, `expected_revision`, `reason` y `gaps`. Quitar una laguna afirma que el recorrido declarado ya está verificado: deben corregirse antes los movimientos que lo aclaren.

La reconstrucción histórica no crea consignas aplicadas ni actuaciones físicas pasadas. El control actual se publica desde la distribución confirmada y la evaluación histórica utiliza únicamente planes y lecturas efectivos.

El diseño utiliza la base publicada en [vercel.com/design.md](https://vercel.com/design.md), conservada sin cambios en `public/assets/vercel-brand.css`. Los cambios de UI se verifican primero en local y se despliegan con autorización del usuario.
