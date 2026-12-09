# Consignas

Seguimiento de temperatura y humedad durante la curación del jamón, relacionado con los planes de las cámaras y el recorrido de cada lote.

Las reglas acordadas se conservan en [Decisiones de la aplicación](docs/database-plan.es.md).

- Laravel for Rust y PostgreSQL; empaquetado en Docker.
- API bajo `/api`, salud JSON en `/up` e interfaz React con Inertia protegida por la autenticación de sesión de Laravel.
- La interfaz utiliza los mismos handlers, políticas y acciones de la API. Los formularios no calculan reglas de negocio en el navegador.
- PostgreSQL y la aplicación se ejecutan en dos contenedores separados. El contenedor de la aplicación ejecuta también el procesamiento periódico.
- El despliegue en Dokploy utiliza `compose.dokploy.yaml`. Nginx Proxy Manager publica `https://consignas.villarroya.org` y reenvía a `http://192.168.1.4:18080`. PostgreSQL no publica un puerto en el servidor.
- `TRUSTED_PROXIES` contiene las direcciones del proxy, separadas por comas. Dokploy utiliza `192.168.1.2` para conservar HTTPS en las redirecciones y reconocer las cabeceras reenviadas por Nginx Proxy Manager.
- La integración se distribuye desde este repositorio mediante HACS, con el dominio `registros_camaras_v2`.
- Home Assistant captura, conserva y entrega los reportes. La aplicación calcula las condiciones e incidencias.
- Las cantidades se cuentan en piezas. Cada lote conserva su identidad al dividirse entre cámaras y volver a reunirse.
- Las correcciones conservan la evidencia y atribución anteriores.
- El detalle de documentos sanitarios y avisos queda aplazado.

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

En **Cámaras → Plan de la cámara**, se consulta la tabla vigente y se accede a **Modificar y aplicar plan**. Al guardar, el backend edita una versión sin uso o publica una nueva si ya fue utilizada. El cambio entra en vigor inmediatamente para los lotes presentes, conservando su antigüedad y el historial anterior.

- `POST /api/chambers/{chamber}/plan`: crea el plan propio y lo aplica. Acepta una copia independiente de `source_plan_id` o una definición inicial con `title` y `steps`, nunca ambos. Requiere `command_id` y `reason`. Una cámara solo puede tener un plan propio.
- `GET /api/chambers/{chamber}/plan`: consulta el plan y la versión vigentes; `at` permite consultar un instante ISO 8601 exacto, o `on` una fecha. No se combinan ambos filtros.
- `PATCH /api/plans/{plan}`: modifica y aplica la definición completa (`title`, `steps`, `reason`, `command_id`, `expected_revision`, `expected_edit_revision`). Si ya tiene uso, publica una nueva versión.
- `PATCH /api/plans/{plan}/versions/{revision}`: edita exclusivamente la versión actual sin uso, con el mismo cuerpo. Devuelve `409` si ya se utilizó o la revisión está desactualizada.
- `POST /api/plans/{plan}/versions`: publica una nueva versión; para planes de cámara, la aplica automáticamente. Comprueba `expected_revision` y `expected_edit_revision` de la definición base. Las versiones y las cámaras se consultan con sus endpoints habituales.

Las temperaturas y humedades son cadenas decimales exactas. Solo el último paso tiene `duration_days: null`, hasta finalizar el lote. Las escrituras requieren permiso de planes; los cambios son transaccionales y las repeticiones de edición/copia con el mismo `command_id` y contenido devuelven su recibo original.

### Entrada obligatoria y transición inicial

Toda recepción nueva entra en la cámara 102. La estancia inicial es de **15 días naturales de Europe/Madrid**: una entrada en jueves sale el viernes de dos semanas después, también cuando el intervalo cruza un cambio de hora. La salida de 102 y la entrada en la cámara siguiente son la misma fecha calculada, sin reiniciar la antigüedad.

El alta requiere código, piezas enteras, fecha de entrada y cámara siguiente. El backend fija la cámara inicial, la fecha de origen y el vencimiento; la duración no depende de la tabla editable de condiciones. Una transición futura permanece programada, y `production:sync` procesa las vencidas de forma transaccional e idempotente. El contenedor ejecuta este comando cada minuto mediante el programador de Laravel.

Las correcciones de fecha inicial y destino se hacen conjuntamente en la admisión del lote. La salida inicial no se puede trasladar, dividir, cancelar ni corregir por las operaciones manuales de movimientos. Las revisiones conservan los hechos originales y reconstruyen los movimientos posteriores cuando son compatibles. Los lotes anteriores a esta regla conservan su historial y sus operaciones de corrección.

- `POST /api/lots`: `command_id`, `code`, `quantity` (cadena de piezas enteras), `occurred_on` (fecha inicial), `destination_id` y `reason`. Los campos antiguos `chamber_id`, `created_on` y `unit` solo se admiten si coinciden con 102, la fecha inicial y `pieces`, respectivamente.
- `GET /api/lots/{lot}/intake`: admisión vigente, vencimiento calculado y estado de la transición.
- `PATCH /api/lots/{lot}/intake`: `command_id`, `expected_revision` de la admisión, `expected_route_revision`, `reason` y al menos uno de `received_on` o `destination_id`. Los campos omitidos conservan su valor; no se admite `null`.
- `GET /api/lots/{lot}/intake/revisions`: historial paginado con `before` y `limit`, incluida la admisión original como revisión cero; cada revisión puede consultarse en `/revisions/{revision}`.

### Edición y trazabilidad

- Las cámaras y almacenes se crean con `POST /api/chambers` y se renombran con `PATCH /api/chambers/{chamber}`. El código y el tipo son identidades estables. El historial de catálogo está en `/changes`.
- `POST /api/chambers/{chamber}/archive` archiva una ubicación vacía, sin control activo ni entradas iniciales pendientes; `DELETE` sobre ese subrecurso la restaura. Ambas operaciones conservan planes e historia y requieren `expected_revision` de catálogo. La cámara 102 y el destino terminal están protegidos.
- `PATCH /api/lots/{lot}` modifica el código, conservando las piezas y el recorrido. Para lotes anteriores también permite corregir `created_on`; en los nuevos la fecha se corrige mediante la admisión. Requiere motivo, clave de comando y revisiones esperadas del lote y del recorrido.
- `GET /api/movements/{movement}` muestra el estado vigente; `PATCH` corrige sus campos o cancela el movimiento con `status: "cancelled"`. Las correcciones reconstruyen los descendientes afectados de forma transaccional. Cancelar un registro erróneo no representa un traslado físico.
- Los historiales de lotes y movimientos incluyen el registro original y sus correcciones. Las porciones se modifican mediante movimientos, conservando su genealogía.
- `GET /api/incidents/{incident}/actions?view=current` muestra una actuación por identidad; sin ese filtro conserva el historial completo. `action_id` permite consultar las revisiones de una actuación concreta.
- Los formularios conservan el borrador y sus revisiones ante un conflicto. Cargar el estado actual exige descartar explícitamente el borrador; una respuesta de validación no renueva silenciosamente sus precondiciones.

El diseño utiliza la base publicada en [vercel.com/design.md](https://vercel.com/design.md), conservada sin cambios en `public/assets/vercel-brand.css`. Los cambios de UI se verifican primero en local; su despliegue requiere autorización posterior.
