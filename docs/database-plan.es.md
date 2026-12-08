# Plan de base de datos — consignas, trazabilidad e ingesta

## 1. Autoridad y alcance

Este es el plan consolidado para implementar la nueva aplicación. Integra la conversación y las seis revisiones de `docs/research/`. **Las decisiones más recientes del usuario prevalecen sobre las alternativas antiguas.** Los informes de investigación permanecen como antecedentes, no como seis especificaciones simultáneas.

Tecnología: Laravel Rust 0.2.0 y PostgreSQL externo; empaquetado en Docker. La arquitectura no depende de un proveedor concreto.

El esquema comprende recepción durable y recuperación, interpretación, producción, evaluación y avisos. Las decisiones de negocio abiertas no se convierten en valores por defecto. Los registros sanitarios y avisos conservan su lugar en el diseño; su detalle funcional requiere definición del usuario.

## 2. Modelo de negocio confirmado

### Planes y cámaras

- Existe un único concepto de plan: **consignas de temperatura/humedad y días entre cambios**. Puede haber planes distintos para cámaras diferentes.
- Cada etapa contiene mínimos/máximos de ambas magnitudes, además de reglas de desviación permitida y sostenida en ventanas de horas.
- Las reglas de desviación son configurables por etapa y por magnitud: pueden combinar tiempo continuo fuera de límites y tiempo acumulado dentro de una ventana de horas.
- Las etapas anteriores a la última duran un número positivo de días. La última mantiene sus consignas hasta que el lote se da por terminado; no tiene una duración fija en días.
- La cámara aplica su plan. Cada porción del lote tiene una consigna natural correspondiente a sus días de curación dentro del plan de la cámara donde está.
- Una excepción respecto a esa consigna natural se conserva aunque el sensor todavía no haya medido una temperatura fuera del rango. Consigna aplicada y lectura medida son evidencias diferentes.
- Los mínimos y máximos son **inclusivos**: una lectura igual a cualquiera de los límites está dentro del rango.
- La cobertura de una lectura caduca al cumplir **una hora sin otra lectura**, medida desde su instante observado, no desde su recepción. Desde ese momento hasta la siguiente lectura utilizable hay falta de cobertura. Un estado explícito no utilizable interrumpe la cobertura desde su propio instante.
- La falta de datos **cuenta como tiempo fuera de rango** y no interrumpe un periodo continuo de desviación. Se conserva como ausencia de medición, diferenciada de una lectura fuera del rango; no se inventan valores, dirección ni extremos. Una lectura utilizable dentro del rango termina el periodo continuo.
- La duración será configurable. El valor provisional es **8 horas continuas**; se alcanza el umbral al completar esa duración, con tiempo transcurrido real, también durante los cambios de hora. Los periodos más cortos también conservan su evidencia.
- Cada regla publicada conserva su duración y sus márgenes. Si se omiten las reglas al publicar una etapa, se fijan dos reglas continuas de 8 horas, una por magnitud y sin margen adicional. Una publicación posterior no modifica reglas históricas.
- En reglas acumuladas se suma el tiempo fuera del rango permitido en una **ventana móvil** de las últimas horas configuradas. La igualdad con la duración permitida activa el resultado; este termina cuando la suma cae por debajo. Los huecos suman igual que en una regla continua. Los periodos de distintas cámaras o reglas no se suman entre sí.
- Todos los sensores asignados a una magnitud son necesarios: un sensor conforme no oculta otro fuera de rango o sin datos. No se promedian valores. Un tramo sin sensor asignado o con atribución incierta cuenta como ausencia de medición; una lectura observada antes de instalar el sensor en esa cámara no se arrastra a la nueva ubicación.
- La evaluación usa el plan natural de cada lote y conserva las porciones presentes en cada tramo. Una división parcial en la misma cámara no reinicia el contador. Una nueva regla/etapa o una estancia discontinua inicia su propio cómputo.
- El plan publicado, sus etapas y reglas se conservan por versión. Publicar otra versión no reescribe lo que correspondía en una estancia anterior.
- Cambiar el plan o su versión en una cámara tiene una fecha de entrada en vigor elegida explícitamente. Desde ese día se aplica a los lotes presentes conservando su fecha de origen y edad; publicar una versión por sí solo no cambia las asignaciones de cámaras.

### Lotes, porciones y tiempo

- Un lote tiene fecha de creación/entrada asignada. Su edad se calcula en **días**, no en horas.
- La fecha de origen es el **día 1**. La edad avanza a medianoche de **Europe/Madrid**, por días naturales, incluidos los cambios de horario de verano/invierno. Una etapa de N días ocupa N días del calendario; la siguiente comienza el día N+1.
- Se conserva división, cantidades, procedencias, remanentes y ocupación simultánea de varias cámaras. Cada porción conserva la fecha de origen del lote.
- El traslado es habitual en la curación del jamón. Cambia el contexto aplicado a la porción, sin reiniciar su edad ni reemplazar el historial anterior.
- Los movimientos se declaran por día. Se conserva además cuándo se registraron y quién los registró: esa hora de auditoría no se presenta como hora física del traslado.
- Para el cálculo se aplica el convenio de **día declarado con frontera a medianoche de Europe/Madrid**. Una porción creada y consumida el mismo día no aporta horas de estancia entre ambas operaciones. Es una atribución por día, no una hora física observada del traslado; esa precisión se identifica en las evidencias del cálculo. Las correcciones sustituyen el recorrido evaluable y conservan sus originales.
- La corrección del código o fecha de origen del lote publica una ficha atribuida y versionada; conserva la ficha de recepción y sus recibos. La fecha de origen no puede ser posterior a la recepción registrada. Todas las porciones usan esa fecha corregida para calcular su edad, también al reevaluar estancias de lotes ya finalizados.
- Corregir la ficha reconstruye la interpretación histórica; las consignas realmente registradas conservan su evidencia. El control vigente se actualiza al registrar la corrección. Si cambia el lote de referencia o su etapa natural, termina la consigna manual activa; si conserva referencia y etapa, sus límites continúan hasta la nueva frontera de calendario. El vencimiento revisado queda atribuido en el historial sin modificar el plazo originalmente registrado. Una excepción que ya había terminado no se reactiva al corregir la edad.

### Entrada, salida y consigna manual

| Operación | Regla confirmada | Evidencia a conservar |
|---|---|---|
| Entrada a cámara previamente vacía | Adopta la edad del entrante y el estado programado que corresponde en el plan de destino | Ocupación anterior vacía, lote de referencia, edad, versión/etapa y consigna aplicada |
| Entrada a cámara ocupada | Siempre gobierna el lote más antiguo: si el entrante es más antiguo, sustituye la referencia, termina la consigna manual activa y aplica su etapa; si no, conserva la referencia existente. Si la consigna aplicada sale de la natural de otro lote, se generan incidencias | Referencia anterior/nueva, edades, plan/etapa, consigna aplicada y porciones afectadas |
| Sale el lote que marcaba calendario; quedan otros | Termina la consigna manual activa y adopta el estado del lote más antiguo restante | Referencia anterior/nueva, causa, fin de la excepción y nuevo estado de calendario |
| Cámara queda vacía | Se reinicia para la siguiente entrada | Fin del ciclo anterior; no borrar sus datos ni confundir vacío con consigna cero |
| Cambio manual | Excepción hasta el siguiente cambio programado | Consigna prevista/aplicada, autor, motivo, inicio y cambio programado que la limita |
| Entra en vigor otro plan o versión | Termina la consigna manual activa y aplica el nuevo plan según la edad del lote de referencia | Fecha elegida, versiones anterior/nueva, fin de la excepción y consigna automática resultante |
| Consigna manual en la última etapa | Se mantiene hasta finalizar el lote de referencia, vaciar la cámara o sustituirla; puede retirarse antes para volver al plan | Motivo y fecha de cada sustitución, retirada o terminación; sin inventar un cambio de etapa futuro |

La edad se conserva al volver a una cámara; no se recupera sin más el número de fase de la visita anterior. Las fases de dos planes no son ordinales comparables de progreso. Cambiar a una temperatura inferior tampoco prueba por sí solo una regresión indebida.

## 3. Decisiones pendientes, sin reglas implícitas

| ID | Pregunta | Consecuencia técnica |
|---|---|---|
| P2 | Empate de fecha entre lotes; entradas/salidas del mismo día y movimiento declarado a futuro | Definir orden de decisión y fecha de efectividad; no usar ID SQL como verdad física |
| P5 | Ajuste operativo de duraciones y márgenes por etapa/magnitud | Valor provisional de 8 horas continuas; las reglas publicadas fijan su configuración y el cálculo conserva su versión |
| P6 | Inicio, terminación, cierre y reapertura de incidencias | Separa final del hecho detectado del cierre del expediente humano |
| P7 | Unidades/cantidades, mermas y mezclas dentro de un lote; mezcla entre lotes | Conservar porciones/procedencias; no asumir unidad entera, FIFO o mezcla entre lotes |
| P8 | Tratamiento especializado de relojes inciertos y futuras políticas de sensores redundantes | Política conservadora de todos los sensores requeridos, sin promediar ni ocultar desacuerdos; conservar siempre la incertidumbre de medición y atribución |

Registros sanitarios y avisos: pendientes para una fase posterior, sin elegir canales, plazo legal, aprobaciones o firma. Capacidad/autonomía se medirán con los reportes reales de HA; no se selecciona una tasa nueva de muestreo.

## 4. Ingesta: contrato de custodia y recuperación

Nombre técnico: **inbox/ledger durable + checkpoints + procesamiento idempotente**. En el adaptador: **spool persistente y store-and-forward**. No requiere event sourcing universal ni una autoridad remota por lectura.

1. Capturar los reportes que HA produce, ni más ni menos. Una repetición de valor es otro reporte si tiene otra identidad.
2. Conservar identidad/payload en almacenamiento local durable antes del envío. Reintentar con las mismas claves. La garantía comienza después de esa persistencia; una caída anterior puede dejar un hueco.
3. La recepción valida fuente y límites de transporte y escribe en una transacción: batch, identidades, variantes de evidencia, items ordinales, recibo y trabajo pendiente.
4. ACK únicamente después del commit. Confirma custodia, no procesamiento ni continuidad de cobertura.
5. Si se pierde el ACK, repetir la misma clave devuelve el recibo. Misma clave con otro contenido se registra como conflicto y no sustituye el original.
6. El worker procesa fuera del camino de recepción. Reclama un batch sellado, con lease y token; publica efectos y avance dentro de una transacción que verifica que sigue siendo el dueño.
7. El histórico se solicita por páginas por sensor/fuente. Se conserva consultado, recibido y procesado por separado. Una página vacía acredita consulta, no que el sensor estuviera reportando correctamente.
8. Los checkpoints solo avanzan sobre una cadena contigua de páginas confirmadas. Nunca mediante `MAX(timestamp)` o `MAX(id)`.
9. Captura y recuperación tienen reservas y concurrencia acotadas independientes. Se pausa primero el backfill cuando presiona recursos de captura; una cola prioritaria por nombre no basta.

### Identidad y conflictos

Clave propuesta: `(source_epoch_id, sensor_id, identity_namespace, source_event_key)`. La época identifica continuidad del espacio de IDs, no cada conexión ni rotación de token. El contrato de HA/Recorder debe acreditar qué identidad comparte directo/histórico; sin ella se conservan las evidencias y la incertidumbre, sin fusionar por tiempo+valor.

`readings` identifica un reporte; `reading_variants` conserva cada contenido recibido para él. Un ID con dos valores incompatibles genera dos variantes y disposición conflictiva, no un UPDATE silencioso. El hash es integridad/identificación de contenido, no identidad del reporte físico. La aplicación comprueba también los bytes y la versión de canonicalización.

El recibo detalla ordinales, custodia, duplicados, conflictos y cuarentenas. La aceptación semántica puede ser parcial mientras la persistencia es atómica. El adaptador necesita entender ese contrato antes de eliminar su copia. Un sobre no autenticable o demasiado grande se rechaza; un estado `unknown`, `unavailable`, inválido o sin timestamp interpretable se conserva como evidencia.

### Límites de recuperación

Recorder puede omitir repeticiones o purgar historia. Solicitar histórico no recupera lo que HA nunca guardó. No sintetizar lecturas para ocultar pérdidas. Mostrar periodo y causa conocida/desconocida. Retener todos los datos recibidos y sus estados no demuestra que todos los datos físicos se hayan capturado.

Una restauración de backup puede retroceder más allá de ACKs ya enviados: la autonomía, RPO/RTO y conservación de originales confirmados en el adaptador deben acordarse y probarse. No prometer pérdida cero con almacenamiento finito o solo por tener reintentos.

### Decisión confirmada: integración custom ligera + API oficial

El usuario ha elegido la segunda opción. La integración de Home Assistant se limita a escuchar los sensores seleccionados, persistir los reportes localmente y enviarlos. Planes, lotes, cálculos, incidencias y documentos se resuelven en Laravel/PostgreSQL. La API oficial sirve de apoyo para consultar entidades y recuperar el histórico que realmente conserve Recorder.

- Captura filtrada por entidad, incluyendo reportes sin cambio de valor; sin disco ni red bloqueantes en el callback de HA. El intervalo entre callback y persistencia debe medirse y quedar explícito.
- Cola local durable, identidad asignada antes del envío y bytes congelados de cada reporte y de cada envío pendiente. Tras desconexión o reinicio se reenvía exactamente lo pendiente.
- Envíos pequeños con latencia máxima de agrupación y concurrencia acotada; los tamaños y frecuencias se ajustan mediante mediciones, sin cambiar la frecuencia de reporte del sensor.
- Recursos reservados para directo e histórico. Los rechazos específicos se apartan sin bloquear otros envíos; un fallo global de autenticación o almacenamiento se trata como tal, sin bucles agresivos.
- ACK tras commit de custodia; el cálculo no forma parte del tiempo de respuesta. Las escrituras del receptor se agrupan por batch para evitar varias consultas remotas por cada lectura.
- La lentitud anterior no se atribuye a una causa única medida. Se comprobarán latencia de recepción, consumo de HA, recuperación tras cortes y comportamiento con histórico simultáneo.
- La cobertura de Recorder debe comprobarse por sensor. La posible omisión de reportes repetidos depende de las entidades y su configuración; no significa pérdida demostrada de registros ya guardados.

### Contrato del receptor — versión 1

`POST /api/ingestion/batches`, con `Content-Type: application/json`, `Accept: application/json` y token Bearer. Primer despliegue: una fuente autorizada por `HA_INGEST_SOURCE_ID` y el digest SHA-256 hexadecimal de un token aleatorio de al menos 32 caracteres en `HA_INGEST_TOKEN_SHA256`. Sin configuración válida, o con la fuente archivada, no se acepta ingesta. El cuerpo no elige la fuente. Fuente, época y sensores deben darse de alta antes de enviar.

```json
{
  "protocol_version": "1",
  "batch_key": "identidad-estable-del-envio",
  "epoch_key": "epoca-previamente-registrada",
  "lane": "live",
  "items": [{
    "entity_key": "sensor.temperature",
    "namespace": "ha-report-v1",
    "event_key": "identidad-persistente-del-reporte",
    "state": "5.2",
    "unit": "°C",
    "timestamp": "2026-12-08T10:00:00.123456Z",
    "attributes": {"friendly_name": "Temperatura"}
  }]
}
```

- Máximo inicial de transporte: 1 MiB y 500 elementos. No son objetivos de tamaño de envío ni de muestreo. `lane` admite `live` o `history`.
- El sobre valida versión, claves y límites. Se vuelven a leer los bytes originales para que los filtros de formularios no recorten identidades, estados, unidades o atributos. Un item no interpretable o un sensor no dado de alta queda en cuarentena con sus bytes; no bloquea los demás items.
- `state` conserva texto, también vacío, `unknown` y `unavailable`. Un timestamp no interpretable conserva el literal con `observed_at = NULL`. Las extensiones/atributos permanecen en el original.
- Hashes calculados por el receptor. La comparación inicial de variantes es **byte a byte**, identificada por `json-bytes-v1`; el adaptador debe conservar la serialización original del reporte al reagruparlo. Reordenar campos o reformatear un reporte con la misma identidad produce una variante conflictiva conservadora, no una equivalencia semántica demostrada. No hay fusión por valor/hora.
- `200` devuelve el recibo sellado: fuente, época, clave, ID, vía, digest del sobre, `custody: true`, cantidad y resultado por ordinal. La misma clave con los mismos bytes devuelve ese mismo recibo, incluso si el trabajo ya avanzó. No afirma que haya datos procesados o cobertura completa.
- Una clave reutilizada con otros bytes conserva el conflicto y devuelve `409`, `batch_key_reused`, `custody: false`. Ese rechazo no autoriza a eliminar el envío local. Fallos de autenticación, sobre inválido o tamaño excesivo tampoco dan custodia.
- La integración valida todos los campos de identificación/digest/cantidad del recibo antes de retirar un envío de la cola de transporte. La cuarentena/conflicto de un item aceptado se conserva en servidor y exige seguimiento; la custodia no lo convierte en una observación válida.
- Las inserciones agrupadas, el recibo y la obligación de procesamiento están en una transacción. Un error revierte el conjunto; las restricciones únicas coordinan solicitudes concurrentes y se reintenta la transacción ante deadlocks hasta tres intentos.

### Contrato de la integración de captura

Guía: [`integrations/home_assistant/`](../integrations/home_assistant/README.md). Dominio `registros_camaras_v2`, independiente de la integración antigua. Las credenciales quedan fuera del código y del paquete.

- Captura de `state_changed` y `state_reported` filtrada por entidad, UUID por reporte, copia serializada y escritor local independiente.
- Cola SQLite privada con WAL/FULL, operaciones en executor, presupuesto de RAM/disco, datos congelados antes de envío, comprobación de hashes al leer, grupos de hasta 100 reportes/900 000 bytes y validación estricta del recibo antes de liberar pendientes.
- Tras ACK normal, el original local pendiente se libera y queda el recibo. Conflictos/cuarentenas aceptados retienen el grupo local para revisión. Los recibos y eventos no se purgan automáticamente; autonomía, archivo y recuperación ante rollback remoto siguen requiriendo decisión operativa.
- Configuración por UI mediante catálogo autenticado `GET /api/ingestion/source`; exclusión de entidades de salida de la integración antigua. Renovación de clave y selección de sensores; destino/fuente/época inmutables para la cola existente.
- Alta del catálogo con `ingestion:enroll <json>`, repetible y transaccional, sin modificar magnitudes, contratos de identidad ni catálogos archivados ya existentes.
- Estado de captura, última señal observada por sensor, pendientes, memoria, errores, revisión y botón de reintento. Los diagnósticos omiten secretos y payloads. «Al día» se refiere a transporte, no a cobertura sanitaria.
- Parada ordenada con vaciado de RAM, detección de cierre brusco y registro local de huecos. El arranque tras un crash no inventa la cantidad de reportes perdidos antes de persistir.

## 5. Diccionario completo de tablas propuesto

Convenciones: `id BIGINT` interno; claves externas/namespace `TEXT`, comandos `UUID`; instantes `TIMESTAMPTZ(6)`, fechas de lote/movimiento `DATE`, valores/límites/cantidades `NUMERIC`, originales/archivos `BYTEA`, contratos/snapshots tipados `JSONB`. `?` indica nullable. Cada FK histórica es restrictiva. Las columnas listadas son el contrato principal; el DDL de I1 es la referencia exacta de sus columnas/constraints.

Revisiones **R**: propietario, número, predecesora, actor, fecha de registro, motivo, comando y sello; únicas por propietario/número y sucesor. Corrección inserta revisión. Sellar impide modificar/eliminar cabecera o hijos y también insertar hijos después. Estados técnicos de trabajo son mutables y distintos de evidencia.

### 5.1 Catálogos e ingesta — I1

| Tabla | Columnas principales | Propósito / restricciones |
|---|---|---|
| `sources` | `id`, `installation_key UUID`, `name`, `created_at`, `archived_at?` | Fuente estable; installation_key único, credenciales fuera de evidencia |
| `source_epochs` | `id`, `source_id`, `epoch_key`, `identity_contract JSONB`, `recorded_at` | Continuidad de IDs; única fuente+época; inmutable |
| `actors` | `id`, `kind`, `user_id?`, `source_id?`, `label`, `created_at` | Persona/integración/sistema; atribución conservada, no credenciales |
| `chambers` | `id`, `code`, `name`, `created_at`, `archived_at?` | Identidad física; código técnico único; no contiene un plan actual como autoridad histórica |
| `sensors` | `id`, `source_id`, `entity_key`, `metric`, `name`, `created_at`, `archived_at?` | Serie de temperatura/humedad; única fuente+entidad; identidad/magnitud no se reescriben |
| `ingestion_batches` | `id`, `source_id`, `batch_key`, `protocol_version`, `lane`, `received_at`, `payload`, `payload_sha256`, `item_count`, `receipt`, `sealed_at` | Recibo de transporte inmutable al sellar; única fuente+clave; ordinales completos |
| `readings` | `id`, `source_id`, `source_epoch_id`, `sensor_id`, `identity_namespace`, `source_event_key`, `first_batch_id` | Identidad original independiente de cámara/valor/hora; pertenencia de fuente con FK compuestas |
| `reading_variants` | `id`, `reading_id`, `source_id`, `first_batch_id`, `raw_payload`, `raw_state`, `raw_unit?`, `source_timestamp`, `observed_at?`, `received_at`, `payload_sha256`, `canonicalization_version` | Literal y tiempo original, incluso no numérico; variantes por identidad; inmutable |
| `ingestion_batch_items` | `batch_id`, `ordinal`, `source_id`, `reading_id?`, `variant_id?`, `disposition`, `quarantine_payload?`, `error_code?` | PK batch+ordinal; o variante coherente o payload en cuarentena; no descartar conflictos |
| `ingestion_conflicts` | `id`, `batch_id`, `incoming_payload`, `incoming_sha256`, `received_at`, `reason` | Reutilización contradictoria de clave de batch; conserva el intento sin editar el recibo |
| `ingestion_work` | `batch_id`, `state`, `attempts`, `available_at`, `lease_token`, `leased_until?`, `last_error?`, `completed_at?` | Obligación creada al crear batch; estados pending/running/retry/blocked/completed; índices de pendientes |
| `history_imports` | `id`, `source_id`, `source_epoch_id`, `sensor_id`, `requested_from/to`, `created_at` | Solicitud histórica inmutable, no promesa de cobertura |
| `history_pages` | `id`, `import_id`, `page_key`, `sequence`, `cursor_before/after JSONB`, `queried_at`, `result_count`, `coverage_note`, `sealed_at` | Página fija sus batches antes de sellar; secuencia única por import |
| `history_page_batches` | `page_id`, `batch_id`, `source_id` | Vínculos inmutables de custodia por página; pertenencia de fuente comprobada |
| `capture_events` | `id`, `source_id`, `source_epoch_id`, `sensor_id?`, `event_key`, `kind`, `reported_at?`, `received_at`, `details JSONB` | Pausa/reanudación/error/heartbeat/limitación; identidad única por época; no lectura sintética |

La custodia, el procesamiento de batches y el avance contiguo de checkpoints son conceptos separados. El estado global del import se obtiene de sus páginas y trabajos; no se guarda un máximo que pueda saltarse huecos.

Al sellar una página se comprueba que todos sus batches estén sellados y sean históricos, que el número de items coincida con `result_count` y que las lecturas identificadas pertenezcan al sensor y época solicitados. Los items en cuarentena conservan su payload y error; su custodia no los convierte en observaciones interpretadas ni demuestra cobertura.

### 5.2 Interpretación y ubicación de sensores — I2

| Tabla | Columnas principales | Propósito / restricciones |
|---|---|---|
| `observation_versions` | Fuente, reading/variante, revisión/predecesora, clave de cambio, actor/fecha/motivo, versión de intérprete, `value_status`, `numeric_value?`, `unit?`, `observed_at?`, `parse_error?`, calidad y exclusión | Interpretaciones y correcciones inmutables por variante; secuencia sin saltos ni bifurcaciones; autoridad y exclusiones explícitas, calidad disputada ante conflicto |
| `report_identity_resolutions` | Par de readings, R, `decision`, `evidence` | Equivalencia/revocación explícita si dos vías no comparten identidad demostrada |
| `sensor_mapping_revisions` | `sensor_id`, R | Calendario completo conocido; revisión vacía permite ubicación desconocida |
| `sensor_mapping_intervals` | Revisión, cámara, `starts_at/ends_at?`, `certainty`, `evidence_note` | Atribución por tiempo observado; sin asignación retroactiva automática desde epoch |

### Contrato de interpretación

- Reclama trabajo por vía con `SKIP LOCKED`, incrementa token/intentos y concede un minuto de lease. Recupera trabajo abandonado cuando vence. En una ejecución completa reserva tres turnos para directo y uno para histórico, aprovechando el otro si no hay trabajo de la vía preferida.
- Interpreta fuera del bloqueo de publicación. Dentro de una transacción verifica propietario y lease, inserta versiones y actualiza avance. Vuelve a verificar vigencia antes de terminar; si ha vencido, revierte los efectos. Un token sustituido no puede publicar ni reprogramar el trabajo del sustituto.
- `ha-state-decimal-v1` usa el decimal exacto del framework, conserva la unidad sin convertir y clasifica `numeric`, `unknown`, `unavailable` o `invalid`. Recorta espacios solo para interpretar, preservando el original. Sus límites técnicos son los del parser versionado: 1024 dígitos de mantisa y exponente absoluto máximo 1000. Un formato no interpretable conserva evidencia y causa, no se transforma en cero.
- `numeric` significa solamente «texto convertible a decimal». No acredita unidad válida, timestamp conocido, ausencia de disputa ni cumplimiento del plan. Los consumidores deben tratar como disputado un reporte con variantes contradictorias, hasta su resolución explícita; no elegir `MAX(id)` como verdad.
- Un timestamp inválido permanece desconocido. La interpretación inicial se crea una vez por variante; reenvíos y reintentos no generan versiones adicionales ni sustituyen correcciones posteriores. Variantes distintas conservan interpretaciones separadas.
- Los items en cuarentena dejan el batch `blocked` y explican el motivo, mientras las interpretaciones disponibles quedan guardadas. Los fallos técnicos reprograman a un minuto; una caída antes de registrar el fallo se recupera mediante el lease.
- El estado de procesamiento del batch acredita interpretación de la evidencia recibida, no evaluación de desviaciones, resolución de incidencias ni emisión de informes.
- Una corrección operativa conserva autor, motivo e interpretación anterior; puede rectificar valor, unidad o instante observado, declarar calidad disputada o excluir una variante del cálculo. La exclusión no borra evidencia ni prolonga la cobertura de otra lectura más allá de su caducidad; puede revocarse mediante otra revisión. Las variantes no excluidas de una identidad contradictoria mantienen la disputa.
- La equivalencia entre identidades exige evidencia explícita y selección atribuida del reporte representativo. No concede calidad de medición ni crea una lectura nueva. Su revocación conserva la decisión anterior y restaura la evaluación independiente que corresponda. Una variante recibida después de revisar la equivalencia requiere revisar de nuevo esa decisión antes de seguir aplicándola.
- Cada recálculo fija las revisiones de interpretación y resolución utilizadas, incluida la evidencia que justifica exclusiones. Una rectificación puede retirar o volver a detectar un hecho, sin borrar cálculos anteriores ni actuaciones humanas.

### 5.3 Planes, lotes y aplicación de consignas — I3

| Tabla | Columnas principales | Propósito / restricciones |
|---|---|---|
| `plans` | `id`, código/nombre/archivo | Catálogo de planes de consignas |
| `plan_versions` | `plan_id`, R, título, publicación | Definición histórica sellada; borradores separados si se necesitan |
| `plan_steps` | Versión, posición, `duration_days`, mínimos/máximos T/H | Etapas ordenadas; duración positiva; final abierta solo con semántica explícita |
| `plan_deviation_rules` | Etapa, magnitud, banda permitida, duración/ventana, modo continuo o acumulado | Consigna nominal distinta de tolerancia; semántica exacta de evaluación sujeta a P5 |
| `chamber_plan_revisions` | Cámara, R, política de calendario, zona, día de origen | Calendario completo de asignación de versiones a la cámara; `production-days-v1`, Europe/Madrid, día 1 |
| `chamber_plan_intervals` | Revisión, versión del plan, fecha de inicio/fin | Intervalos sin solapamiento `[inicio, fin)`; cambio de versión explícito, conserva versiones usadas |
| `lots` | `id`, archivo | Identidad estable independiente del código visible |
| `lot_revisions` | `lot_id`, R, código, `creation_date DATE`, cantidad/unidad | Ficha y recorrido coherentes por revisión; código no único hasta regla expresa |
| `lot_operations` | Revisión, clave estable, tipo, `occurred_on DATE`, secuencia, estado | Entrada, traslado, división, salida y anulación; fecha de registro distinta de efectiva |
| `lot_portions` | Revisión, clave de porción, cantidad/unidad, operación creadora | Porciones del mismo lote; versión coherente con operación |
| `operation_inputs` | Operación, porción consumida | Consumo único por porción/revisión; traslado parcial crea destino y remanente |
| `portion_origins` | Revisión, porción padre/hija, cantidad, precisión de procedencia | Genealogía y mezcla declarada; no FIFO implícito ni ciclos |
| `portion_stays` | Revisión, porción, cámara, fechas entrada/salida, operaciones | Recorrido derivado sellado por revisión, no segunda autoridad editable |
| `chamber_schedule_revisions` | Cámara, R, revisión ocupación/plan de origen | Reconstrucción del calendario y decisiones del ciclo de cámara |
| `chamber_schedule_entries` | Revisión, fecha/secuencia, lote de referencia, edad, etapa, motivo, rangos aplicados | Entrada vacía/relevo/vacío/cambio programado; diferencia programado y manual |
| `manual_setpoint_revisions` | Identidad excepción, R, cámara, fecha efectiva, límites, siguiente cambio previsto, fin efectivo | Excepción trazada; termina con el cambio de etapa, entrada en vigor de otro plan, salida del lote de referencia, vaciado o retirada/sustitución explícita |

Conservación de cantidades, ausencia de ciclos y validez de movimientos posteriores se verifican sobre el recorrido candidato bajo bloqueo del lote y revisión esperada. No son un CHECK por fila. Afectación de cámara se publica coherentemente con revisión de ocupación; dos entradas concurrentes no pueden ambas considerarse la primera sin arbitraje transaccional.

### 5.4 Evaluación, incidencias y documentos — I4, detalle pendiente

| Tabla | Columnas principales | Propósito / restricciones |
|---|---|---|
| `work_requests` | Causa FK tipada, clave idempotente, estado/lease/intentos | Correcciones de mapa/lote/plan/captura generan trabajo junto con el cambio; no duplica el ledger de recepción |
| `evaluation_scopes` | Cámara/lote, base (`setpoint_plan`/`measured_conditions`), generación, próximo deadline | Desviación de consigna distinta de desviación medida; despierta también durante silencios |
| `evaluation_requests` | Ámbito, intervalo afectado, generación, avance | Agrupa invalidaciones sin perder las que llegan durante un cálculo |
| `calculation_runs` | Ámbito/periodo, política/algoritmo, sellos, estado | Ejecución identificada; las pendientes no se muestran como resultado completo |
| `calculation_inputs` | Run, ordinal, FK tipada a versión/evidencia/item/decisión | Conjunto exacto, incluidos conflictos, huecos y entradas de borde; no un MAX(id) |
| `evaluation_intervals` | Run, contexto/porción, límites, clase, duración conocida/desconocida | Tramos atómicos; no confundir duración del expediente con exposición |
| `deviation_results` | Run, tipo, tramos/extremos/afectados | Resultado nuevo por recálculo; incidencia de consignas no espera lectura fuera de rango |
| `deviation_links` | Resultado anterior/nuevo, relación y causa | División/fusión/desaparición documentadas; no reasignar actuaciones automáticamente |
| `incidents`, `incident_revisions`, `incident_findings` | Expediente estable, R, estado/responsable y resultados vinculados | Ciclo pendiente P6; no cerrar por silencio ni por borrar un resultado |
| `action_revisions` | Clave actuación, R, contexto, texto, ejecutor/responsable, fecha/resultado | Observaciones y medidas correctoras corregibles conservando original |
| `report_documents`, `report_context` | Familia/revisión, run, emisor/motivo, bytes/hash, versiones exactas de contexto | Emisión inmutable; recuperar bytes originales sin render actual |

Documentación sanitaria detallada aplazada. Las tablas de este grupo son el encaje propuesto, no aprobación anticipada de formularios, estados o validaciones humanas. Resultados y documentos conservan versión de código/política; un string de versión sin código recuperable no garantiza reejecución.

### 5.5 Avisos — I5, aplazado

| Tablas | Datos previstos | Garantía buscada |
|---|---|---|
| `notification_rule_revisions`, `notification_rule_targets` | Regla versionada, persistencia/repetición/recuperación y destinos | No seleccionar canales ni confundir regla de aviso con definición de desviación |
| `notifications` | Clave de decisión, causa, mensaje congelado | Recálculo no equivale automáticamente a nuevo aviso |
| `notification_deliveries`, `delivery_attempts` | Destino, pendiente/aceptado/fallido/incierto, intentos y recibos | Registrar antes de red; respuesta perdida puede ser incierta; aceptación no acredita recepción humana |

### 5.6 Tablas del framework

`users`, `sessions`, `cache`, `cache_locks`, `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs`, `migrations`. Conservar el starter. Jobs transportan trabajo; no son el historial sanitario ni la única prueba de trabajo pendiente. No incorporar las cinco tablas de workflows sin un procedimiento que las justifique.

## 6. Relaciones y transacciones

```mermaid
flowchart TD
    HA[Reportes reales de HA] --> SP[Spool durable]
    SP --> B[Batch y recibo]
    B --> R[Identidad y variantes originales]
    B --> W[Trabajo de ingesta pendiente]
    H[Histórico por páginas] --> B
    W --> O[Interpretaciones versionadas]
    O --> C[Cálculo con entradas fijadas]
    M[Mapa histórico de sensores] --> C
    L[Lotes, porciones y recorrido diario] --> S[Calendario aplicado de cámara]
    P[Plan publicado de la cámara] --> S
    S --> C
    C --> D[Desviaciones e incidencias]
    D --> A[Actuaciones]
    D --> F[Registros emitidos y revisiones]
    A --> F
```

| Operación | Frontera atómica | Trabajo fuera de la transacción |
|---|---|---|
| Recibir | Originales/variantes/items + recibo + pending work | ACK tras commit; evaluación posterior |
| Corregir recorrido | Revisión nueva + porciones/operaciones + invalidación | Preparar candidato; replay pesado fuera y validar revisión al publicar |
| Decidir cámara | Bloquear cámaras afectadas en orden fijo, comprobar ocupación/referencias, nueva decisión y dependencias | No compartir lock con recepción de sensores |
| Fijar cálculo | Snapshot REPEATABLE READ corta, miembros exactos y sello | Calcular/renderizar sin mantener snapshot abierta |
| Publicar | Token/generación vigente, resultados y avance | Si llegó nueva generación, sigue pendiente |
| Emitir | Revisión documental, bytes y contexto exactos | Render previo sobre contexto fijado |
| Enviar aviso | Intención y entrega pendientes; intento antes de red | Llamada externa y registro posterior de su resultado |

Cambios retroactivos invalidan ambos contextos: cámara/fecha anterior y nueva, porciones y periodos dependientes. Ningún worker antiguo puede sustituir un resultado más nuevo por terminar después. Un informe previo conserva su contenido aunque nuevas evidencias cambien la interpretación.

La recuperación de condiciones termina el hecho sin cerrar la gestión humana. Una nueva evidencia que elimina un resultado publica una revisión que lo declara sustituido y enlaza el cálculo que lo retiró. Si el recálculo divide o une episodios, crea los expedientes resultantes y conserva enlaces de división/unión; las actuaciones y responsables de los expedientes anteriores no se trasladan automáticamente.

## 7. Casos límite y criterios de aceptación

| Caso | Resultado exigido |
|---|---|
| Dos reportes iguales con distinta identidad | Conservar ambos |
| Mismo reporte reenviado tras pérdida de ACK | Mismo recibo/identidad, sin duplicación |
| Mismo ID con otro payload | Conservar variantes/conflicto; no sobrescribir |
| ID reutilizado tras restaurar fuente | Nueva época explícita; no deducirlo solo del reloj |
| Lectura desconocida o timestamp inválido | Original conservado, interpretación no utilizable; nunca hora inventada |
| Directo e histórico sin identidad común | No fusionar por valor/hora; incertidumbre documentada |
| Histórico grande mientras llega directo | Recursos acotados, avance medido de ambos y captura priorizada |
| Commit fuera de orden | Pendientes explícitos; no saltar IDs menores que confirman tarde |
| Worker se reanuda con lease vencido | No puede publicar con token antiguo |
| Página posterior recibida antes que anterior | Checkpoint espera cadena contigua |
| Sensor cambia de cámara, dato llega tarde | Atribución según mapa histórico/observed_at, o desconocida |
| Lote repartido | Seguir cada porción; no sumar horas simultáneas como duración de todo el lote |
| Entrada a cámara vacía/ocupada | Siempre gobierna el lote más antiguo presente; P2 bloquea decisiones ambiguas de orden temporal |
| Sale referencia/vacía | Relevo al más antiguo restante o reinicio; historia anterior intacta |
| Movimiento corregido por día | Nueva revisión, validar descendientes y conservar incertidumbre intradía |
| Excepción manual | Consigna prevista/aplicada y siguiente cambio identificables; no necesita esperar lectura |
| Plan cambia | Nueva publicación y aplicación explícita; informe anterior usa su versión |
| Falta de lecturas | Suma tiempo fuera de rango por política conservadora, conservando la ausencia de medición como evidencia; el deadline despierta sin nueva muestra |
| Nuevo dato fusiona/divide desviaciones | Nuevos resultados, enlaces históricos, actuaciones anteriores intactas |
| Archivo de cámara/sensor/usuario | Conserva referencias e historia |
| Informe corregido | Otra revisión; bytes originales siguen descargables |
| Proveedor acepta aviso pero se pierde respuesta | Estado incierto y conciliación; no reenvío ciego |
| Restauración de backup | Recuperar datos, pendientes y documentos; comprobar ACKs que hayan quedado fuera del punto restaurado |

## 8. Restricciones técnicas y verificación

Laravel Rust: migraciones forward-only; SQL PG para timestamptz, triggers y aislamiento. Bulk omite hooks; el trabajo durable se guarda explícitamente. Dispatch dentro de transacción ocurre después del commit y puede fallar: no sustituye el ledger. `lock_for_update`/`skip_locked` están documentados; fencing y checkpoints son lógica propia.

Las pruebas con `refresh_database()` validan esquema y rollback; no acreditan red, crashes, concurrencia real ni throughput. La verificación requiere también pruebas entre conexiones independientes y caídas de proceso/red. Medir carga real, tamaño/WAL/índices, latencia ACK, backlog y conexiones antes de particionar. El registro global de identidad debe conservar unicidad si se particionan payloads en el futuro.
