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

- `POST /api/chambers/{chamber}/plan`: copia de forma independiente la última versión de `source_plan_id`, con `command_id` y `reason`; crea el plan con el nombre de la cámara y lo aplica. Una cámara solo puede tener un plan propio.
- `GET /api/chambers/{chamber}/plan`: consulta el plan y la versión vigentes; `at` permite consultar un instante ISO 8601 exacto, o `on` una fecha. No se combinan ambos filtros.
- `PATCH /api/plans/{plan}`: modifica y aplica la definición completa (`title`, `steps`, `reason`, `command_id`, `expected_revision`, `expected_edit_revision`). Si ya tiene uso, publica una nueva versión.
- `PATCH /api/plans/{plan}/versions/{revision}`: edita exclusivamente la versión actual sin uso, con el mismo cuerpo. Devuelve `409` si ya se utilizó o la revisión está desactualizada.
- `POST /api/plans/{plan}/versions`: publica una nueva versión; para planes de cámara, la aplica automáticamente. Las versiones y las cámaras se consultan con sus endpoints habituales.

Las temperaturas y humedades son cadenas decimales exactas. Solo el último paso tiene `duration_days: null`, hasta finalizar el lote. Las escrituras requieren permiso de planes; los cambios son transaccionales y las repeticiones de edición/copia con el mismo `command_id` y contenido devuelven su recibo original.

El diseño utiliza la base publicada en [vercel.com/design.md](https://vercel.com/design.md), conservada sin cambios en `public/assets/vercel-brand.css`. Los cambios de UI se verifican primero en local; su despliegue requiere autorización posterior.
