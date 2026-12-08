# Registros Cámaras · Captura v2

Integración pequeña para la aplicación nueva Laravel/PostgreSQL. Captura los reportes de sensores seleccionados, conserva pendientes en disco y envía grupos con confirmación de custodia. Compatible y probada con **Home Assistant 2026.10.3 / Python 3.14**.

## Instalar

1. Preparar la aplicación receptora y dar de alta la instalación/sensores como se indica abajo.
2. Ejecutar `uv run python package.py` en este directorio. Se genera `dist/registros_camaras_v2.zip`.
3. Descomprimir el ZIP en el directorio de configuración de HA: debe quedar `custom_components/registros_camaras_v2/`.
4. Reiniciar HA y añadir **Registros Cámaras · Captura v2** desde Ajustes → Dispositivos y servicios.
5. Introducir la **URL HTTPS y la clave de la aplicación Laravel**. No son la URL ni la API key de Home Assistant.
6. Elegir la época registrada y los sensores físicos. La integración consulta el catálogo autenticado; excluye los sensores de salida de la integración antigua y sus propios diagnósticos.

El dominio nuevo `registros_camaras_v2` permite probarla junto a la integración anterior. Cada aplicación recibe su propia captura; no se migra automáticamente la cola antigua. No se escribe ninguna credencial en el ZIP.

## Preparar el receptor

Configurar PostgreSQL y ejecutar las migraciones de la aplicación. Crear un JSON sin secretos, por ejemplo `source.json`:

```json
{
  "installation_key": "00000000-0000-4000-8000-000000000001",
  "name": "Home Assistant producción",
  "epoch_key": "capture-v1",
  "sensors": [
    {"entity_key": "sensor.camara_403_temperature", "metric": "temperature", "name": "Cámara 403 temperatura"},
    {"entity_key": "sensor.camara_403_humidity", "metric": "humidity", "name": "Cámara 403 humedad"}
  ]
}
```

Elegir un UUID propio para `installation_key` y conservarlo en posteriores altas. El ejemplo de sensores es ilustrativo; incluir los sensores elegidos, sin asignarles ubicaciones históricas implícitas.

Desde la raíz de la aplicación:

```sh
cargo run -- ingestion:enroll source.json
```

El comando es repetible, añade sensores/épocas y rechaza cambios de magnitud o reutilización de catálogos archivados. No archiva los sensores ausentes del JSON. Muestra el valor de `HA_INGEST_SOURCE_ID` que debe configurarse en el receptor.

Crear una clave aleatoria de al menos 32 caracteres y configurar **su digest SHA-256 hexadecimal** en `HA_INGEST_TOKEN_SHA256`. Guardar la clave original en un gestor de secretos y usarla al configurar la integración. Renovar la clave se hace con «Reconfigurar»; la URL, fuente y época permanecen vinculadas a la cola.

## Comportamiento

- Escucha `state_changed` y `state_reported` mediante helpers filtrados por entidad. Cada evento recibe un UUID propio; el valor no es identidad. No crea una lectura artificial del estado actual al arrancar.
- Guarda el estado textual, unidad, atributos y timestamp del evento. Conserva también `unknown`, `unavailable` y estado vacío.
- Cola SQLite privada en `.storage/registros_camaras_v2.<entry_id>.sqlite3`, con WAL y `synchronous=FULL`. Las operaciones de disco ocurren en el executor, nunca en el callback de HA.
- Agrupa las escrituras locales con una espera de 250 ms. El envío puede esperar hasta un segundo cuando estaba inactivo; el grupo tiene como máximo 100 reportes y 900 000 bytes. Son límites de transporte, no una frecuencia de muestreo.
- Persiste los bytes y la clave de cada envío antes de usar la red. Una reconexión o pérdida de ACK reenvía exactamente lo mismo. Comprueba digest, fuente, época, vía, clave, cantidad, ordinales y resultados antes de retirar datos pendientes.
- Un `409/413/422` específico conserva el grupo bloqueado y permite continuar otros envíos. Errores de conexión/servidor aplican espera creciente; un rechazo de credenciales espera cinco minutos. El botón de reintento permite volver a probar tras corregir el problema.
- Recupera las filas conservadas en **Recorder** de los sensores elegidos y continúa desde un punto de avance persistente después de reinicios. Consulta en el executor de Recorder, en ventanas de hasta seis horas y páginas de hasta 100 filas; usa timestamp e ID de fila para paginar sin confundir valores o timestamps iguales. Espera dos minutos antes de consultar el extremo reciente y no abre nuevas ventanas con menos de un minuto de avance.
- Los datos recuperados usan identidad `ha-recorder-v1`, distinta de los reportes en directo. Conservan ID de fila, timestamps y atributos originales. Recorder almacena cambios de estado: no permite reconstruir todos los reportes repetidos, datos purgados, entidades excluidas ni lecturas durante una parada. Esa limitación queda guardada en cada página; una página vacía no acredita cobertura del sensor.
- Persiste **página y cursor local en una misma transacción** antes de usar la red. El receptor publica página, lecturas y punto de avance remoto en otra transacción, y responde después del commit. Un ACK perdido reenvía los mismos bytes. Un cursor local avanzado significa datos custodiados localmente, no datos ya recibidos por el servidor.
- El directo, las páginas históricas y los eventos de captura tienen emisores independientes. Una página bloqueada detiene la publicación de páginas posteriores para no saltarse puntos de avance; el directo sigue funcionando. La recuperación reserva como máximo 64 MiB dentro del presupuesto de pendientes; si se llena, conserva el cursor anterior y reintenta cuando haya espacio.
- Presupuesto lógico inicial: 256 MiB de pendientes/revisión; como máximo 64 MiB históricos. La base, los envíos congelados y WAL requieren espacio adicional. Un reporte demasiado grande se conserva como bloqueado.
- RAM limitada a 10 000 reportes o 16 MiB. Si no puede persistir, conserva lo pendiente. Si tampoco cabe en RAM, registra un hueco con la cantidad de eventos que no pudo capturar; no borra evidencia anterior ni afirma cobertura continua.
- Las variantes/conflictos/cuarentenas aceptados por el receptor conservan además el grupo local para revisión. Tras un ACK normal, el original pendiente local se elimina y queda el recibo; el servidor pasa a custodiar el original. Esto no sustituye los backups de PostgreSQL ni permite recuperar un rollback remoto posterior al ACK.

## Estado y diagnóstico

El dispositivo muestra **Estado de captura**, con pendientes, memoria, errores, bloqueados, revisiones y última confirmación. «Al día» significa que no queda envío pendiente: no acredita histórico completo ni que todos los sensores estén sanos.

Los diagnósticos descargables omiten credenciales, URL y payloads. Incluyen puntos de avance locales, envíos históricos pendientes/bloqueados y fallos de Recorder. Los eventos distinguen arranque, parada, huecos, reinicio sin cierre limpio y limitaciones de recuperación. Se publican en `capture_events` con confirmación de custodia y reintentos exactos, incluidos los eventos locales pendientes de la versión anterior. Se emite un latido cada cinco minutos; no es una lectura de sensor. La cola de transporte de eventos reserva hasta 8 MiB adicionales; originales y recibos se conservan sin limpieza automática.

El receptor expone `POST /api/ingestion/history-pages`, `POST /api/ingestion/capture-events` y los últimos puntos de avance/eventos en `GET /api/sources/{source}/processing`. Los dos POST usan la misma credencial de instalación que los grupos de lecturas. El GET usa la credencial de catálogo.

La garantía de recuperación empieza al persistir. Un corte antes de escribir puede perder reportes en RAM; el siguiente arranque indica posible hueco. En un apagado ordenado se drena la RAM antes de marcar cierre limpio. Si falla el guardado, se impide descargar voluntariamente la integración y se informa del problema.

No se eliminan automáticamente recibos, revisiones ni el archivo al quitar la integración. Para respaldar la cola, detenerla primero o usar la API de backup de SQLite: copiar únicamente el `.sqlite3` con WAL activo no constituye un backup consistente.

## Desarrollo y comprobaciones

```sh
uv sync --group dev
uv run pytest -q
uv run ruff check .
uv run ruff format --check .
uv run python package.py
```

Prueba completa opcional, con el PostgreSQL de desarrollo arrancado y el backend compilado (`cargo build --locked` desde la raíz):

```sh
RUN_BACKEND_E2E=1 uv run pytest -q tests/test_backend_e2e.py
```

Crea una base temporal independiente, arranca la API compilada y conecta Recorder → cola SQLite → HTTP → PostgreSQL → procesamiento → incidencias. Comprueba ACK perdido y retirada de incidencias por recuperación tardía; al terminar elimina únicamente su base temporal.

Las pruebas usan el Home Assistant real como dependencia, su bus de eventos y su ciclo de configuración/descarga, además de SQLite real y un servidor HTTP local. Incluyen cierre de proceso tras commit, igualdad de reportes, ACK perdido/inválido, revisión, desbordamiento, selección, credenciales y redirecciones. No son una medición de latencia/consumo en el HA de producción.
