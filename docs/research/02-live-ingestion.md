# Revisión 2 — Ingesta, Home Assistant y garantías operativas

## Dictamen

**La aplicación anterior implementa una ingesta con identidad de reporte, persistencia local, reintento estable y confirmación durable; no demuestra la conservación integral de todas las observaciones ni una visibilidad suficiente de la cobertura sanitaria.** Sus garantías empiezan en distintos puntos del recorrido y deben describirse por separado. La saturación puede detener la captura; Recorder no recupera los reportes idénticos que no almacenó. Además, el estado textual no numérico se pierde, el tiempo consultable se reduce a milisegundos y la primera asociación atribuye retrospectivamente el histórico de una entidad a la cámara actual.

No debe confundirse «hay lecturas históricas en D1», «se consultó Recorder hasta una fecha», «la cola está confirmada» y «se conserva una historia completa de la cámara». Son afirmaciones distintas.

## 1. Alcance, fuentes y comprobación del despliegue

Se leyeron primero `docs/research/requirements.es.md` y `docs/research/review-plan.md`, y después las instrucciones aplicables. Esta revisión es de solo lectura: no se ejecutaron pruebas, cambios de configuración, despliegues ni comandos de negocio. El único archivo escrito es este informe. No se utilizaron navegador, terminal de HA, credenciales ni los checkouts originales sucios de HA/tarjetas.

Convenciones de citas:

- **APP** = `/home/hugo/Projects/registros_camaras`, HEAD comprobado `98debc317c9346697382e0fa581f958003c3bfbd`. `git status --short --untracked-files=no` no mostró cambios de archivos versionados durante esta revisión.
- **HA** = `/tmp/opencode/registros-ha-current-main`, HEAD comprobado `ff3f50339e7ea3a1eb7f1085486379a22fc0a82d`; mismo resultado de estado de archivos versionados. `custom_components/registros_camaras/manifest.json:1-14` declara versión **3.0.2**. Esto verifica el checkout, no la versión instalada ahora en HA.
- **REQ** = `/home/hugo/Projects/registros_camaras2/docs/research/requirements.es.md`.
- **TRACE** = `/tmp/opencode/ha-throughput-new-history-trace.json`, evidencia histórica ya existente.

### Verificación HTTP nueva, exclusivamente de identidad

El **7 de diciembre de 2026 a las 22:59:10 UTC**, una petición HEAD a `https://registros.villarroya.app/api/health` devolvió:

```text
HTTP/2 200
date: Mon, 07 Dec 2026 22:59:10 GMT
content-type: application/json
x-deployment-commit: 98debc317c9346697382e0fa581f958003c3bfbd
server: cloudflare
```

Consulta reproducible, con salida limitada a cabeceras públicas pertinentes:

```sh
curl --silent --show-error --head --max-time 25 \
  https://registros.villarroya.app/api/health \
  | grep -Ei '^(HTTP/|date:|x-deployment-commit:|content-type:|server:)'
```

La raíz del sitio devolvió antes un 302 hacia Cloudflare Access. No se siguió la autenticación. La cabecera de la API coincide con el checkout inspeccionado y la implementación la obtiene de `DEPLOYMENT_COMMIT` (APP `apps/api/src/worker.ts:58-74`). Es una identidad declarada por el despliegue, no una atestación del binario ni una medición de ingesta. **No se verificaron de nuevo cola HA, configuración de Recorder, sensores activos, D1, latencia ni versión HA instalada.**

### Evidencia histórica, no estado actual

- Contexto recibido del encargo, **7 de diciembre, aproximadamente 22:08 UTC**: cola HA 50 000, `capture_paused=true`, D1 con 1600 lecturas históricas de 2 sensores y 4021 live de 36; aplicación `98debc3`, HA 3.0.2. Se cita como observación previa aportada, no como consulta propia ni prueba de que esos contadores persistan.
- TRACE registra una consulta creada a las `2026-12-07T22:12:25.455Z` (`:28-29`). Los 525 eventos del archivo cubren aproximadamente `22:06:37.262–22:08:36.825 UTC`; se contaron 524 `jsrpc` y una alarma. Entre ellos hay 200 llamadas a `ReadingReconciliationAggregate`, 103 a `ReadingTransactionAggregate`, 102 a su vista de estado y 100 al directorio Domain. Son conteos del archivo completo, no un muestreo nuevo del servicio.
- Una alarma `Registros.ReconcileReadingsWorkflow` figura con `outcome=ok`, **118 437 ms de wall time** y 49 ms de CPU (TRACE `:309-328`). No es la duración HTTP de un POST ni demuestra por sí sola el rendimiento sostenible. Sí acredita que una reconciliación histórica podía tardar mucho, aun terminando correctamente, en ese episodio.

## 2. Matriz de requisitos

«Implementado» describe código inspeccionado; solo la identidad del despliegue tiene comprobación HTTP nueva. Ninguna fila implica haber validado de extremo a extremo el funcionamiento actual de HA.

| Requisito | Evaluación | Evidencia y límite |
|---|---|---|
| Temperatura/humedad desde HA relacionadas con una cámara (REQ 15) | Implementado, con límites temporales | Asociaciones con cámara, magnitud, fuente, entidad y posición; validación de clase/unidad en HA. APP `packages/contracts/src/environment.ts:31-53`; `apps/api/src/ingestion.ts:27-45`. |
| Instante de observación y de llegada separados (REQ 17) | Parcial | Se conservan `observedAt` y `receivedAt`, pero ambos son milisegundos y el segundo se fija al reservar en Domain, no al recibir HTTP. APP `packages/domain/src/environment/reading-reconciliation.ts:165-171,217-221`. |
| Cada reporte distinto, también valores idénticos (REQ 19) | Implementado mientras la captura funciona; no garantía integral | Dos listeners nativos, copia inmediata, UUID para reportes iguales. HA `updates.py:43-65,251-297` bajo `custom_components/registros_camaras/`. Se desuscribe al saturarse (`:287-293,358-364`). |
| Reenvío del mismo reporte sin duplicación (REQ 19) | Implementado con fronteras explícitas | UUID y payload de lote congelados; identidad por asociación/reporte; conflicto por contenido contradictorio. HA `update_store.py:660-717`; APP `reading-identity.ts:9-11`, `reading-reconciliation.ts:70-81,106-149` bajo `packages/domain/src/environment/`. |
| Diferenciar válido, estado desconocido y ausencia (REQ 21,69) | Parcial | El callback conserva una fila no numérica, pero `unknown`, vacío y otros errores quedan como `invalid/null` sin texto original; `unavailable` sí se distingue. El detector reconoce falta/frescura vencida como `unknown`. HA `updates.py:43-65`; APP `condition-evaluation.ts:77-103`. |
| Recuperar atrasados en su momento histórico (REQ 17,47) | Implementado para lo retenido por Recorder | Páginas por tiempo original, modo `history`, cursores persistidos; no inventa datos purgados, excluidos o reportes idénticos ausentes. HA `history.py:56-121`, `updates.py:384-465`. |
| Asociaciones históricas correctas sensor/cámara (REQ 15,69,78) | Parcial, decisión de negocio no validada | Cierra vínculo y crea otro, pero el primer vínculo tiene `historyFrom=0` aunque `startsAt=ahora`. APP `sensors.ts:119-166`; `ingestion.ts:153-165`. |
| Recalcular por datos atrasados (REQ 47,78) | No demostrado por este circuito | El histórico se guarda sin intents live y el detector descarta observaciones de más de 30 s. No hay aquí una garantía de revisión sanitaria retrospectiva. APP `reading-reconciliation.ts:165-182`; `conditions.ts:490-502`. |
| Mostrar recepción, hasta dónde hay datos, progreso y huecos (REQ 59) | Parcial e insuficiente para cobertura | Diagnósticos HA de cola/pausa/errores; no muestran cursores por sensor ni instante de último ACK. El sensor de conexión mide refresco de dashboard. HA `updates.py:483-495`, `diagnostics.py:4-15`, `binary_sensor.py:22-42`. |
| Mediciones originales y correcciones trazables (REQ 69,78) | Parcial | Original y enriquecimiento separados en D1; hechos de reconciliación conservados. No conserva el texto no numérico original ni una historia durable de pausas. APP `reading-identity.ts:39-53`; `packages/db/src/repositories/environment-history.ts:13-43`; HA `updates.py:89,483-495`. |

En todas las citas abreviadas del informe, los módulos Python sin directorio son de HA `custom_components/registros_camaras/` y los módulos ambientales TypeScript sin directorio de APP `packages/domain/src/environment/`. Las pruebas, contratos, adaptadores API y repositorios D1 se citan con su ruta específica.

## 3. Identidad: qué se conserva y dónde termina la deduplicación

### Captura HA

HA instala `async_track_state_change_event` y `async_track_state_report_event` sobre las entidades con asociación abierta. Copia inmediatamente el estado, unidad y fecha, para no depender de un `State` posteriormente mutado (HA `updates.py:43-65,251-274`). La identidad base contiene:

1. Timestamp UTC con la precisión de `datetime.isoformat()` — puede contener microsegundos.
2. `:change:` y SHA-256 del **texto** del estado.
3. `:report:<UUID>` para un evento de reporte idéntico.
4. `:occurrence:N` para cambios coincidentes con la misma identidad base.

Por tanto, dos valores iguales no se reducen a uno; tampoco dos timestamps dentro del mismo milisegundo. El contador de ocurrencias de cambios es de memoria, mientras que los identificadores ya capturados se conservan dentro del payload persistido (HA `updates.py:91,267-295`). El proceso no recibe un identificador durable del dispositivo físico: construye su propia identidad. No permite afirmar «exactamente una vez desde el sensor» ni reconstruir UUID de eventos idénticos jamás guardados.

### Cuatro fronteras distintas

| Frontera | Clave o control | Consecuencia |
|---|---|---|
| Cola local | `(source, assignmentId, sourceEventId)` | Solapamientos live/Recorder se comparan por contenido; una incompatibilidad falla. HA `update_store.py:38-39,503-576`. |
| Comando HTTP | `commandId` + entrada exacta + actor | Un reintento requiere el mismo comando, payload y actor; cambiar identidad del actor no es un reintento equivalente. APP `ingestion.ts:593-626`. |
| Autoridad de lectura | JSON del par `[assignmentId, sourceEventId]` | No deduplica por valor ni por timestamp solo. APP `reading-identity.ts:9-11`; `reading-reconciliation.ts:151-192,343-351`. |
| D1 y entrega al detector | ID único, revisión de autoridad, intents y ACK de entrega | Mantiene original/enriquecimiento y no crea nueva entrega por reconstruir proyecciones. APP `packages/db/src/repositories/environment-history.ts:35-43`; `reading-delivery.ts:139-201`. |

La identidad de lectura está **ligada a la asociación**, no a una observación física independiente del destino. Cambiar fuente/entidad/asociación es una frontera nueva; la deduplicación no debe anunciarse como universal entre reasignaciones, instalaciones o adaptadores. La fuente se valida al aceptar el comando aunque no figure de nuevo en el par de identidad servidor (APP `ingestion.ts:153-165`).

Los atributos HA no forman parte del hash. Los cambios de atributos con estado repetido dependen del timestamp/ordinal; el número y la unidad se contrastan como contenido. Se permite completar una unidad vacía con evidencia compatible sin sobrescribir el original, pero un número/estado/instante contradictorio es conflicto (APP `reading-reconciliation.ts:70-149`). Esto es enriquecimiento controlado, no una API general de corrección sanitaria con motivo y aprobación.

### No numéricos: conserva la observación, no el original completo

`unknown`, cadena vacía, `NaN` y texto arbitrario producen `value=null,status=invalid`; `unavailable` produce su estado específico. El hash permite distinguir textos, pero **no recuperar el texto original**. Tampoco se envían atributos originales completos ni una razón específica de invalidez. La estructura `raw` del servidor solo se crea para entradas originalmente numéricas válidas (HA `updates.py:45-64`; APP `reading-identity.ts:19-53`; `packages/contracts/src/environment.ts:54-74`).

Un cambio reportado a `unknown` no desaparece de la ingesta. Sin embargo, para demostrar qué informó exactamente el sensor, el modelo es insuficiente. Una fila `invalid` y la inexistencia de fila tampoco bastan para distinguir sensor silencioso, integración detenida, cola saturada, Recorder excluido y dato purgado: hacen falta estados operativos y cobertura.

## 4. Tiempo y precisión

- **Identidad:** puede conservar microsegundos en el string.
- **Tiempo de negocio y consultas:** `observedAt`, `receivedAt`, límites de asociaciones y cursores son enteros en milisegundos (`EpochMillis`). HA calcula `int(at.timestamp()*1000)`; APP usa ese campo para ordenar y consultar (HA `updates.py:51-55`; APP `packages/contracts/src/environment.ts:28-40,54-74`; `packages/db/src/repositories/environment.ts:49-66`).
- **Recepción:** el normalizador inicialmente recibe la hora de aceptación, pero la primera reconciliación fija `receivedAt=now` al reservar la identidad. El enriquecimiento mantiene ese primer `receivedAt` y añade `completedAt` (APP `ingestion.ts:116,167`; `reading-reconciliation.ts:125-132,165-171,217-221`). No hay aquí tres campos distintos para llegada HTTP, aceptación durable y proyección. Bajo cola interna, «llegó a la aplicación» y ese `receivedAt` pueden diferir.
- **Empates:** consultas y detector desempatan por ID lexicográfico, no por una secuencia física explícita. Los UUID de reportes idénticos no representan orden causal. Se preserva multiplicidad almacenada, no precisión temporal de cálculo submilisegundo (APP `packages/db/src/repositories/environment.ts:57-60`; `conditions.ts:507-516`).
- **Frontera Recorder:** hay cuidado específico con floats/microsegundos para que páginas contiguas no pierdan datos; `recorder_boundary` invierte la conversión y no divide un milisegundo. Más de 1000 filas en un milisegundo dejan la ventana pendiente (HA `history.py:26-53,99-104`). Es una limitación explícita, no redondeo silencioso de identidad.

No se identifica un requisito confirmado de precisión submilisegundo para los cálculos sanitarios. Sí debe decidirse y documentarse, evitando creer que conservar microsegundos en un identificador equivale a conservarlos en la columna temporal.

## 5. Durabilidad, reintentos y saturación

### Garantías implementadas

1. **Fuera del callback hay una ventana RAM.** El callback encola; un writer separado persiste. No retira de RAM lo que no se guardó correctamente (HA `updates.py:294-297,319-344`).
2. **Persistencia HA nativa y verificada.** `Store` privado, atómico y versionado; segmentos inmutables antes del índice; lectura posterior para verificar el guardado. Filas, cursor y ACK se comprometen mediante el índice (HA `update_store.py:98-115,350-378,380-475`). No demuestra resistencia a cualquier fallo de hardware; identifica un punto de durabilidad comprobado por el cliente.
3. **Payload de reintento estable.** Antes de HTTP se guarda un lote con UUID; tras reinicio se devuelve el lote congelado, sin reconstruirlo con otros datos. Máximo 100 filas, misma fuente/asociación/modo por lote (HA `update_store.py:660-717`).
4. **ACK significativo.** El servidor espera finalización de transacción y puesta al día de la proyección histórica antes de responder; el cliente valida comando, stream, versión y eventId antes de retirar datos (APP `ingestion.ts:356-389,624-626`; HA `api.py:356-368`, `updates.py:370-376`). El ACK no significa que se hayan calculado desviaciones, enviado avisos o recibido una notificación humana.
5. **Entrega posterior recuperable.** Políticas y saga de ingesta recuperan la entrega; manifiestos sellados e intents evitan repetir efectos por un ACK perdido (APP `ingestion.ts:474-553`; `reading-delivery.ts:169-201`). Los reintentos técnicos de pasos usan Activity/DurableClock (APP `reading-workflow.ts:20-40`).
6. **Apagado ordenado.** Cancela trabajo de red, espera al writer, conserva la reserva RAM y participa en `FINAL_WRITE` (HA `updates.py:149-185`; `update_store.py:350-378`). Esto no cubre pérdida de alimentación antes de persistir ni ausencia total de disco.

### Límites que impiden prometer «cada reporte» sin condiciones

- Cola normal: **50 000** reportes; RAM: **10 000**; reserva de cierre: otros 10 000; histórico numérico sin unidad: cupo separado de 1000 (HA `update_store.py:19-23,577-617`).
- Al llenarse la cola de entrega, HA **retira las suscripciones**. Al llenarse RAM, también se pausa y se incrementa un contador. Los eventos ocurridos mientras no hay listener no se cuentan uno a uno (HA `updates.py:251-260,287-293,358-367`).
- `capture_overflows` cuenta detecciones de desbordamiento RAM, no todos los reportes perdidos; se inicializa a cero al crear `Updates`. No hay registro persistido de inicio/fin de pausa en este circuito (HA `updates.py:89,287-293,483-495`).
- El sender es secuencial, con timeout HTTP de 30 s y backoff de 1–300 s más jitter (HA `api.py:267-279`; `updates.py:350-382`). Un lote lento retiene ese turno aunque otros datos sean recientes.
- **Solo el rechazo contractual `assignment_window` se aparta de la cola de envío.** Se guarda intacto como bloqueado y sigue consumiendo capacidad. Un conflicto 409, una credencial incorrecta u otro rechazo permanece en la ruta genérica de reintento del mismo lote; puede impedir el avance de los siguientes (HA `api.py:280-331`; `updates.py:370-382`; `update_store.py:727-765`). La corrección automática o una herramienta operativa para resolver todos esos casos no queda demostrada.

La arquitectura ofrece entrega al menos una vez desde la cola durable y deduplicación al aceptar; **no una garantía ilimitada desde el callback ni desde el dispositivo**. La evidencia histórica de saturación es consistente con esa limitación, pero no permite calcular cuántos reportes concretos se perdieron.

## 6. Recuperación histórica e independencia respecto a captura

### Recuperación local HA

El writer, sender y reconciliador son tareas distintas (HA `updates.py:125-137`). Se carga el manifiesto cacheado antes de esperar red, y puede capturarse con asociaciones verificadas previamente durante una caída (`:99-124`). Recorder se consulta localmente; se fija `until=ahora−10s`, se espera una barrera de sincronización, se consultan filas retenidas reales y se guarda el avance junto con los datos (`:384-465`; `update_store.py:618-647`).

La consulta excluye estado sintético inicial y tombstones NULL, pero incluye estados vacíos, `unknown`, `unavailable` y cambios de atributos (HA `history.py:72-83,105-120`). Busca directamente filas retenidas desde el cursor, incluso desde epoch, sin recorrer millones de ventanas vacías. Usa helpers privados de Recorder; su propia cabecera señala dependencia de HA 2026.10.3 y necesidad de compatibilidad real al actualizar (`history.py:1-11,58-65`).

El cursor significa **«intervalo leído de Recorder y puesto en almacenamiento local»**, no «histórico remoto ya confirmado» ni «todos los reportes físicos conservados». Una página vacía puede adelantar el cursor hasta su límite; también ocurre si la entidad no tiene metadata. No certifica que nunca existieron datos purgados o excluidos (HA `history.py:68-71,99-121`; `updates.py:443-464`).

Para conciliar cambios live ya confirmados con Recorder se retienen recibos locales hasta que el cursor los sobrepasa; los reportes idénticos no necesitan ese recibo porque no son filas de Recorder (HA `update_store.py:621-629,770-816`). Esta es una frontera de deduplicación importante, no una segunda copia permanente de todo el histórico.

### Independencia parcial, no aislamiento de recursos

- Se reserva el 20 % del presupuesto normal para que un backfill inicial no llene por sí solo toda la cola live; el histórico ordinario queda limitado a 40 000. Hay reservas adicionales acotadas para reconciliar presión de recibos (HA `update_store.py:588-609`).
- Se alterna el siguiente turno `live/history` y se persiste esa elección con el lote, protegiendo al histórico frente a tráfico live continuo (HA `update_store.py:683-715`).
- Se rota la primera asociación de recuperación; los casos de capacidad/ventana incompleta no deben impedir recorrer otras asociaciones (HA `updates.py:406-428,455-460`).
- **Comparten cola, bloqueo de Store y un sender.** Los bloqueados consumen cupo y un comando congelado lento no se adelanta. Las reservas mejoran justicia, no aseguran captura indefinida bajo cualquier atraso.
- El histórico no produce intents live; el detector solo aplica lecturas live de no más de 30 s y asociaciones activas (APP `reading-reconciliation.ts:165-182`; `conditions.ts:490-502`). Una cola lenta puede preservar la medición para historial y aun así dejarla fuera del detector live.

### Segunda vía: recuperación puntual desde la API

La aplicación también dispone de `SensorCollection`: fija una frontera `until` al configurar, avanza en ventanas de cinco minutos, crea lotes de 100 y termina en esa frontera o cierre de asociación. Sus estados/cursor/error son consultables. No debe confundirse ese cursor con el del spool HA (APP `collection.ts:95-113,139-145,159-175,266-319`; `packages/contracts/src/environment.ts:225-236,299-309`).

Esta vía usa REST de HA, `skip_initial_state`, timeout de 10 s y límite de validación de 10 000 estados por grupo; no es la misma paginación local por filas (APP `apps/api/src/home-assistant.ts:47-73`). No se ha comprobado que esté configurada o ejecutándose ahora. Dos mecanismos presentes en código no prueban recuperación doble operativa ni cobertura completa.

## 7. Asociaciones temporales y atribución retrospectiva

El libro de asociaciones conserva revisiones; cierra el vínculo anterior con `endsAt=now` y crea uno nuevo. Impide que la misma fuente/entidad esté activa dos veces y permite posiciones 1 y 2 por magnitud/cámara (APP `sensors.ts:114-166`; `packages/db/src/schema/environment.ts:49-60`).

Hay dos ventanas diferentes:

- Captura live válida: `[startsAt, endsAt)`.
- Histórico válido: `[historyFrom, endsAt)`.

**La primera vez que se conoce una fuente/entidad, `historyFrom=0`; si ya existía, `historyFrom=startsAt=now`.** El código autoriza, por tanto, asociar todo el histórico retenido previo al alta a la primera cámara elegida. No es evidencia de que ese sensor estuviera físicamente allí desde el comienzo del histórico (APP `sensors.ts:151-164`; `ingestion.ts:153-165,211-224`). La tabla de referencia de sensores documenta procedencia de configuración, no instalaciones efectivas de todas sus asociaciones (APP `docs/sensor-mappings.md:3-12,40-50`).

Tras un cambio, HA refresca el manifiesto cada cinco minutos aproximadamente. Puede capturar temporalmente con el vínculo anterior; si el lote aún no aceptado incluye muestras posteriores al cierre, el servidor rechaza **el lote entero** y HA lo guarda como bloqueado. Se preserva el payload y pueden continuar otros lotes, pero esto no reasigna automáticamente esas observaciones (HA `updates.py:467-481`; APP `ingestion.ts:120-151`; HA `update_store.py:727-751`).

Faltan decisiones explícitas para la aplicación nueva: importar histórico sin localización conocida, confirmar ubicación histórica, corregir ventanas con trazabilidad y resolver reportes capturados con manifiesto desfasado. Cambiar una relación no debe duplicar el reporte original ni borrar su procedencia.

## 8. Visibilidad: conectividad no equivale a captura sana

HA expone diagnóstico descargable con cantidad en cola, capacidad, pendientes RAM, pausa, errores de entrega/recuperación, desbordamientos y bloqueados (HA `diagnostics.py:4-15`, `updates.py:483-495`, `update_store.py:753-765`). Es útil, pero no ofrece en esos datos:

- último reporte observado/capturado/persistido/confirmado por sensor;
- edad del reporte más antiguo pendiente y demora live frente a histórico;
- cursor de recuperación por asociación y frontera remota confirmada;
- intervalos durables de captura detenida, exclusión/purga de Recorder o cobertura desconocida;
- avance/cantidad de histórico incompleto sin unidad como estado operacional completo.

El `ConnectionSensor.is_on` refleja `coordinator.last_update_success`; el coordinator únicamente consulta el snapshot de dashboard (HA `binary_sensor.py:22-42`; `coordinator.py:35-43`). **Puede haber dashboard conectado mientras la captura está pausada o el envío bloqueado.** Las entidades de sensor existentes muestran stock, planes, propuestas y tareas, sin un indicador específico de salud de captura (`sensor.py:10-31`).

La web inspeccionada solo declara rutas principal y visor de base de datos (APP `apps/web/src/routes.ts:1-7`); la propia documentación limita la web a Cuenta/visor y delega información operativa a tarjetas HA (`docs/sensor-mappings.md:40-46`). No se inspeccionó la implementación actual de tarjetas ni una pantalla autenticada, por lo que no se afirma qué presenta hoy su instalación. En los contratos de ingesta revisados no aparece un heartbeat remoto que comunique el estado de captura HA al servidor. El requisito REQ 59 no queda satisfecho por una luz de conexión y un cursor aislado.

## 9. Rendimiento y evidencia de pruebas

La reconciliación crea una autoridad por identidad; prepara reservas secuencialmente en orden canónico, confirma hasta ocho en paralelo y registra cada settlement en la transacción (APP `ingestion-reconciliation.ts:305-379`). Hay coordinación por lectura además del transporte por lotes. La traza histórica de 525 eventos es coherente con ese coste, pero no basta para atribuir todo el tiempo a una única causa o extrapolar capacidad mensual.

La diferencia entre un timeout HTTP de 30 s y una operación durable que puede seguir trabajando durante más tiempo explica por qué los reintentos estables son esenciales. **Durabilidad no implica rendimiento suficiente:** si el ritmo de captura supera de forma sostenida el ritmo de ACK, cualquier cola finita acaba deteniendo captura.

Se inspeccionaron regresiones existentes, sin ejecutarlas:

- Captura real de HA de `20,20,21` con tres identidades y copia no mutable: HA `tests/test_updates.py:685-707`.
- Validación de ACK y contrato HTTP repetido: `:710-775`.
- Diferencia entre precisión de identidad y milisegundo: `:781-788`.
- Carga lógica de 36 sensores: `:1048-1071`. Ese test drena mediante llamadas directas al Store y ACK inmediato; **no demuestra throughput de producción HA→red→Worker→D1**.
- Tiempo de reserva Domain, conservación del enriquecimiento e identidades distintas: APP `packages/domain/src/environment/reading-authority.test.ts:422-458`.

La existencia de pruebas es evidencia de intención y escenarios cubiertos en código, no un resultado nuevo de ejecución ni certificación operativa.

## 10. Decisiones de negocio pendientes

No convertir los valores de la aplicación anterior en decisiones del usuario para PostgreSQL:

1. **Cobertura temporal:** cuánto representa una lectura, frescura por sensor/magnitud y cuándo declarar desconocido (REQ 43,90). El límite live de 30 s y `staleSeconds` actuales son implementación previa.
2. **Varios sensores:** selección, combinación, discrepancias y sensor inválido (REQ 89). Actualmente la evaluación puede quedar desconocida si cualquiera de los asociados falta o es inválido, y marca mal si algún valor incumple (APP `condition-evaluation.ts:60-75,84-102`).
3. **Historia de ubicación del sensor:** desde cuándo está confirmada, cómo registrar incertidumbre y quién autoriza atribuir datos anteriores al alta. No asumir epoch como comienzo físico.
4. **Originales y correcciones:** conservar literal de estado, atributos relevantes, causas de invalidez, motivos/responsables de corrección y política de retención (REQ 69,78,92).
5. **Precisión y reloj:** microsegundos frente a milisegundos, significado de llegada/aceptación y tolerancia a relojes adelantados. Hoy el servidor rechaza observaciones futuras (APP `ingestion.ts:158-165`).
6. **Atrasados y avisos:** separar recalcular desviaciones históricas de activar una alarma ahora; determinar revisiones de informes emitidos (REQ 47,53,78). Guardar history sin alertar es correcto como separación, pero falta la decisión de recomputación sanitaria.
7. **Operación sin conectividad:** volumen/tiempo objetivo de autonomía, cuándo y a quién avisar por pausa, y tratamiento de periodos no recuperables. No prometer conservar eventos indefinidamente en un disco finito.

## 11. Requisitos accionables para el diseño PostgreSQL nuevo

Son condiciones de diseño y aceptación para la segunda fase, no una migración ni un esquema definitivo. La base acordada sigue siendo Laravel Rust + PostgreSQL externo + Docker, sin Alchemy (REQ 5,61).

### Identidad y almacenamiento

1. **Separar reporte fuente de asociación sensor/cámara.** Proponer una identidad estable de instalación/fuente y entidad física/lógica, más `source_event_id` opaco. La restricción única debe reflejar ese ámbito; no usar `(sensor, observed_at, value)` ni hash de payload como única identidad. Conservar los reportes idénticos y admitir varios en un mismo instante.
2. **Conservar payload fuente inmutable:** literal `raw_state`, número/unidad recibidos si existen, timestamp original y precisión, tipo de evento/procedencia, identidad de fuente y datos de calidad. La normalización va en campos/versiones derivados. Un hash no sustituye al original.
3. **Tres tiempos explícitos si se necesitan:** `observed_at`, `received_at` en entrada al servicio y `persisted_at/accepted_at` en la transacción. Considerar `timestamptz(6)` para microsegundos; si la fuente exige más precisión, conservarla en un campo adicional exacto, no en un `timestamptz` de precisión inexistente. Conservar también el timestamp exacto/ordinal fuente cuando su identidad u orden lo requiera. Usar precisión consistente en restricciones, cursores y API.
4. **Idempotencia de lote separada de reporte:** clave estable de cliente/lote + hash canónico del payload, recibo durable y conflicto explícito ante reutilización con contenido distinto. Un mismo reporte en otro lote no duplica filas. Documentar la política de rotación de credenciales/actor.
5. **ACK después del commit PG:** insertar reportes, estado de lote y trabajo derivado/outbox en una transacción. Fallar a mitad no debe publicar un prefijo como lote confirmado. Repetir tras perder la respuesta debe devolver el recibo original. Usar concurrencia y restricciones de PostgreSQL, evitando una autoridad remota por lectura.

### Recuperación, mapeo y calidad

6. **Cursores tipados por etapa:** consultado en fuente, persistido en adaptador, confirmado en servidor y procesado para informes. No avanzar más allá de datos no durables ni equiparar una página vacía a cobertura probada.
7. **Backfill y captura con recursos controlados:** reservas, turnos y concurrencia acotada; errores permanentes por lote con aislamiento y resolución trazable. Guardar payload/identidad rechazados, sin bloquear indefinidamente todos los sensores por un error de otro.
8. **Versionar asociaciones con intervalos semiabiertos y procedencia.** Restricciones que impidan solapamientos no autorizados de sensor y de posición; la regla exacta depende del negocio. Importaciones anteriores a una localización confirmada deben quedar sin atribuir o explícitamente calificadas, nunca trasladarse automáticamente a la cámara actual desde epoch.
9. **Registrar intervalos de calidad/captura:** integración apagada, listener pausado, almacenamiento fallido, Recorder sin cobertura, sensor no disponible y hueco desconocido. Diferenciar estimación de pérdidas, mínimo conocido y cantidad exacta; no fabricar lecturas para rellenar huecos.
10. **Reprocesamiento histórico independiente de alarmas:** los reportes atrasados deben invalidar/recalcular intervalos derivados afectados y generar una revisión reproducible, sin reenviar alarmas live por defecto. Conservar versión de algoritmo, política de cobertura, asociaciones y planes utilizados.

### Operación y criterios verificables

11. **Panel de captura, no solo conexión:** última observación/recepción/confirmación por sensor, cola y edad, errores/bloqueados, latencia, cobertura declarada y cursores de backfill. Heartbeat de integración con versión/manifiesto y estado de captura; el servidor debe distinguir heartbeat ausente de sensor silencioso.
12. **Dimensionar antes de prometer capacidad:** fijar número de sensores, máxima frecuencia, volumen histórico y autonomía offline. Demostrar drenaje sostenido mayor que la entrada objetivo y latencia live acotada mientras se importa histórico. Una prueba de Store con ACK instantáneo no es válida para esa afirmación.
13. **Escenarios mínimos de aceptación, en entorno aislado:** valores idénticos; `unknown/unavailable/vacío`; dos reportes en el mismo microsegundo; cambio de atributos; ACK perdido; reinicio entre commit y respuesta; caída antes de persistencia local; colisión de identidad con contenido distinto; mapeo que cambia durante un lote; backfill superpuesto con captura; cola llena; purga/exclusión de Recorder; precisión de fronteras; recuperación de informes revisados.
14. **Retención y restauración end-to-end:** conservar deduplicación durante todo el horizonte en que puedan llegar reintentos; comprobar restauración de PostgreSQL y compatibilidad con colas HA todavía pendientes. Fijar políticas de originales, derivados y registros emitidos con el usuario, sin atribuir un régimen jurídico no especificado.

### Conclusión para la segunda fase

Preservar las buenas propiedades actuales —identidad opaca, payload de reintento inmutable, ACK posterior a persistencia y separación de histórico/alerta live— y simplificar la coordinación con transacciones PostgreSQL. Las prioridades que no deben perderse son **conservación del original no numérico, observación independiente del mapeo, cobertura explícita, aislamiento del backfill y visibilidad durable de pausas/huecos**. El encabezado del despliegue está verificado; la recuperación completa y la salud actual de captura siguen sin verificación nueva.
