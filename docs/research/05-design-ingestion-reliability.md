# Revisor 5 — Ingesta íntegra, concurrencia y recuperación independiente

## 1. Dictamen y alcance

**Recomiendo PostgreSQL como autoridad única de recepción, con originales inmutables, recibo transaccional por lote de transporte y un ledger durable de procesamiento por lote.** La captura no debe esperar normalización, atribución a cámara, recálculo sanitario, generación de documentos ni envíos. El histórico comparte el modelo de evidencia, pero dispone de cupos y trabajadores acotados, independientes de la vía live. Una cola genérica puede despertar trabajadores; no será la única prueba de trabajo pendiente.

La garantía propuesta es **entrega al menos una vez desde el almacenamiento durable del adaptador, recepción idempotente por identidad declarada y procesamiento recuperable**. No es «exactamente una vez desde el sensor»: hay ventanas antes de persistir, fuentes sin identidad común live/histórico, relojes inciertos, discos finitos y efectos externos ambiguos. Esas fronteras deben formar parte de los registros y de la interfaz.

El diseño incluye cámaras, sensores, lotes y porciones, movimientos, planes/fases/versiones, desviaciones retrospectivas, incidencias, actuaciones corregibles, informes emitidos y notificaciones. **Conservar y emitir evidencia sanitaria histórica es un objetivo central**, no una exportación posterior del dashboard.

- Referencia funcional: [requirements.es.md](requirements.es.md), especialmente líneas 15–21, 25–47 y 65–92. Organización: [review-plan.md](review-plan.md); escenarios: [design-review-criteria.md](design-review-criteria.md).
- Leídos primero `AGENTS.md`, los requisitos, el plan, los criterios y los tres informes completos de fase 1. No se han creado subagentes.
- Stack confirmado: Laravel Rust **0.2.0**, PostgreSQL externo y empaquetado futuro en Docker; **sin Alchemy**. `Cargo.lock:2154–2157` fija 0.2.0; `Cargo.toml:12–18` habilita PostgreSQL, Redis y SQS. Tener features disponibles no justifica adoptar esos servicios.
- Esta revisión es investigación/diseño. No se han ejecutado pruebas de carga ni escrituras sobre aplicaciones, infraestructura o producción. La única escritura deliberada es este informe. Las verificaciones propuestas son criterios futuros, no resultados obtenidos.
- No se eligen proveedor, canal, destinatarios, plazo jurídico de conservación ni certificación. La versión concreta del PostgreSQL externo todavía debe comprobarse; las referencias SQL externas se fijan en la documentación de PostgreSQL 18, no en una supuesta versión desplegada.

### Recomendación en seis decisiones

1. Identidad de reporte independiente de valor, tiempo y cámara; ámbitos de fuente/época explícitos y conflictos conservados.
2. ACK de **custodia durable** después del commit de originales + recibo + trabajo pendiente. El ACK no certifica que el dato sea utilizable ni que la historia esté completa.
3. Ledger de procesamiento por lote, reclamos cortos con leases y fencing, finalización junto con los efectos SQL; ningún job por lectura.
4. Recálculo coalescido por ámbito e intervalos, con generaciones y entradas fijadas; resultados nuevos sin modificar informes/avisos anteriores.
5. Prioridad y reservas live de extremo a extremo, límites medidos de red/disco/conexiones y pausa del backfill antes de consumir la reserva de captura.
6. Tablas inicialmente sin particionar. Añadir particiones solo con una medición que justifique su coste y preserve unicidad global, FK y evidencias.

## 2. Qué enseña realmente la auditoría anterior

Las siguientes son **evidencias citadas por los revisores anteriores**, no comprobaciones de producción repetidas aquí. APP es `/home/hugo/Projects/registros_camaras`, commit `98debc317c9346697382e0fa581f958003c3bfbd`; HA es el checkout y versión documentados en el informe 02.

| Hallazgo contrastado | Consecuencia para este diseño |
|---|---|
| Identidad opaca y payload estable sobreviven a reintentos; la identidad servidor incluye la asociación. [02](02-live-ingestion.md):67–91; APP `packages/domain/src/environment/reading-identity.ts:9–11`; HA `update_store.py:660–717`. | Conservar el protocolo idempotente, pero desacoplar reporte de ubicación. Reasignar un sensor no puede crear un original nuevo. |
| `unknown`, vacío y otros textos se reducen a `invalid/null`. [02]:93–97; HA `updates.py:43–65`. | Conservar literalmente estado, unidad, tiempo y payload fuente; normalización separada y versionada. |
| Cola de 50.000 y retirada de listeners al saturar; histórico y live comparten sender/bloqueo. [02]:109–148. | Dos carriles durables, cupos de disco y red; no confiar solo en alternancia de turnos. Registrar pausas y pérdida desconocida. |
| Evidencia histórica de reconciliación de 118.437 ms y numerosas coordinaciones por lectura. [02]:42–46,185–199; APP `ingestion-reconciliation.ts:305–379`. | No extrapolar un benchmark; eliminar coordinación distribuida por reporte. Medir transacciones bulk, latencia de ACK y drenaje real. |
| Primera asociación permite histórico desde epoch sin probar ubicación anterior. [02]:156–169; APP `sensors.ts:151–164`. | Histórico sin ubicación confirmada permanece sin atribuir; la evidencia fuente se acepta igualmente. |
| Movimientos diarios a las 23:59:59; hay porciones y correcciones, pero `asOf` usa la historia corregida actual. [01](01-live-model-history.md):73–95,126–150,197–215. | Capturar precisión real, intervalos `[inicio,fin)` y revisiones explícitas. No convertir una fecha en una hora física inventada. |
| El detector live ignora histórico y datos atrasados; no se encontró emisión/revisión sanitaria retrospectiva. [03](03-live-sanitary-records.md):83–110,166–187. | Un motor de cálculo histórico es una capacidad nueva, distinta del estado live. Los informes requieren entradas y artefactos conservados. |
| Producción consultada tenía lecturas, pero reglas ambientales/avisos vacíos; no había expedientes sanitarios en las vistas. [03]:46–61. | No usar el antiguo despliegue como prueba de funcionamiento sanitario extremo a extremo ni inventar su frecuencia sostenible. |
| Entrega `unknown` y conciliación manual ya estaban modeladas; `sent` no implicaba aceptación. [03]:137–164. | Mantener incertidumbre y procedencia de la aceptación. No convertir recuperación de worker en reenvío automático. |
| Publicaciones protegidas, pero no todos los diarios SQL eran inmutables. [01]:158–191; [03]:189–205. | Separar hechos retenidos de vistas reemplazables; roles SQL restringidos, FK restrictivas y restauración conjunta. Un hash aislado no es autenticidad ni certificación. |

## 3. Contrato de identidad, tiempos y recepción

### 3.1 Identidad que no depende del contenido

Clave fuente propuesta: **`(source_epoch_id, source_entity_id, identity_namespace, source_event_id)`**, todos no nulos. `report_id bigint` es la identidad interna estable. `source_entity_id` representa la entidad de origen; una asignación versionada determina dónde medía. No incluir `chamber_id`, `observed_at`, `value` ni el modo de transporte en la clave.

- Dos reportes con valor y timestamp idénticos, pero IDs distintos, son dos originales. Nunca `UNIQUE(sensor, timestamp, value)` ni hash de payload como identidad del evento.
- `identity_namespace` describe el contrato que generó el ID (`native`, `adapter`, `recorder`, etc.), no un permiso para duplicar un evento reconocido. Si live e histórico comparten realmente un ID, emplean el mismo namespace y época.
- Un ID de contexto HA, timestamp o hash del texto **no se presume** identificador único de cada reporte. Debe documentarse qué identifica el adaptador y qué puede reconstruir Recorder.
- Si no existe identidad común, **no puede garantizarse a la vez deduplicación física perfecta y conservación de todos los reportes distintos**. Se conservan ambas evidencias, marcando relación candidata/identidad no resuelta. No fusionarlas por coincidencia de valor/tiempo. La evaluación necesita una política versionada que evite contar duplicados candidatos como muestras independientes de cobertura o repetición; si la ambigüedad altera el resultado, señalarlo.
- Una reconciliación explícita puede declarar equivalencia entre reportes, con evidencia, actor, fecha y motivo. Es una nueva resolución versionada, nunca borrar uno ni reasignar sus recibos. También debe poder rectificarse una equivalencia incorrecta. En el primer incremento puede bastar mantener el caso pendiente y excluirlo del recuento inequívoco.

**Épocas y reinicios.** `source_id` identifica la instalación lógica; `source_epoch_id` identifica la continuidad del espacio de IDs, no la conexión TCP ni la credencial. Reiniciar un sender conserva los IDs/épocas de su spool pendiente. Si los contadores reinician sin persistencia, iniciar una nueva época antes de emitir nuevos eventos; si el dispositivo ya suministra IDs globales durables, no rotarla en cada reinicio. Recorder requiere identidad de su base/continuidad: recrear o restaurar su base puede reutilizar claves. El contrato debe detectar esa frontera, sin deducirla únicamente del reloj. Un UUID persistido del adaptador mejora la garantía desde captura, pero no recupera reportes que nunca persistió. Al rotar credenciales se conserva la instalación autorizada; se registra el actor técnico de cada intento sin cambiar la identidad del evento.

### 3.2 Mismo ID, payload distinto

Separar **reporte** y **variantes de evidencia recibidas**. Un mismo ID con 4 °C y luego 14 °C genera un conflicto, no `upsert(value=14)` ni `DO NOTHING` silencioso. Se conservan ambos payloads, sus recibos y hashes. Una versión de interpretación establece `disputed` hasta resolución explícita; haber llegado primero no prueba veracidad.

Definir dos comparaciones:

1. Reintento de lote: mismo `client_batch_id` exige mismo sobre contractual congelado; comparar bytes/hash del formato acordado, con versión de canonicalización si se acepta JSON semánticamente equivalente.
2. Repetición de reporte en otro lote/vía: comparar su núcleo de identidad/contenido fuente según contrato, excluyendo metadatos de transporte como `live/history` o llegada. Una representación enriquecida puede aportar otra variante compatible; una transformación de unidad solo es compatible si hay regla explícita, no por redondeo oportunista.

El hash acelera detección y verifica integridad, pero conservar los bytes permite contrastarlo; una discrepancia de bytes bajo el mismo digest se trata como error de integridad, nunca se descarta. No guardar tokens/cabeceras secretas en el sobre de evidencia.

### 3.3 Tiempos: no fabricar un orden físico

| Campo | Significado y autoridad |
|---|---|
| `source_time_text text` + `source_precision text` | Timestamp exacto declarado, zona/offset y precisión originales; permite preservar más de seis decimales o tiempo no parseable. |
| `observed_at timestamptz(6) NULL` | Conversión del tiempo declarado, no una verdad sobre el reloj físico. Nunca sustituirlo silenciosamente por recepción. |
| `captured_at timestamptz(6) NULL` | Hora declarada por el adaptador al copiar el evento; conservar también su calidad de reloj. |
| `request_received_at timestamptz(6)` | Hora tomada en la entrada del proceso HTTP, antes de esperar pool/normalizar. Misma recepción para los elementos de ese intento; no es la llegada del reporte al sensor. |
| `stored_at timestamptz(6)` | Hora del reloj PG al escribir el recibo dentro de la transacción. Es un instante de registro, **no el timestamp exacto del commit**. |
| `processed_at timestamptz(6) NULL` | Avance de etapa derivada. No modifica la primera recepción del original. |
| `source_sequence bigint NULL`, `clock_quality text`, `uncertainty_us bigint NULL` | Orden dentro de la época si realmente existe y calidad/incertidumbre de reloj. Secuencia no negativa; incertidumbre no negativa. |

Guardar la primera recepción **persistida** y las recepciones posteriores consultables. Si el primer HTTP se perdió antes de cualquier persistencia, no puede probarse desde PG; el siguiente intento no debe fingir esa hora anterior. Un log no durable tampoco subsana esa limitación.

No imponer `observed_at <= received_at` ni `stored_at >= received_at`: son relojes diferentes. Guardar y marcar adelantos, retrasos, saltos y timestamps inválidos. La autorización/validez del sobre es distinta de la plausibilidad temporal de una observación. En igualdad temporal, conservar multiplicidad; ordenar por ID para paginar **no da orden causal**. Si dos valores simultáneos se contradicen y no hay secuencia fiable, el algoritmo debe indicar ambigüedad, no escoger el UUID mayor como verdad.

## 4. Esquema completo propuesto

### 4.1 Convenciones e incrementos

Los nombres son una propuesta de diseño, no APIs existentes. `id` es PK; `→` indica FK con `ON DELETE RESTRICT` salvo vistas de trabajo prescindibles. Instantes `timestamptz(6)`; texto/estados acotados mediante `CHECK`; hashes `bytea` de 32 bytes; JSON no sustituye claves relacionales críticas. Los valores normalizados y límites usan `numeric` con `CHECK` que excluya explícitamente NaN e infinitos; la precisión/escala contractual se decide por magnitud, preservando siempre el literal. Cantidades `numeric(20,6)` y unidad explícita, con rango/escala que se validarán contra el negocio; no convertir la antigua unidad entera en regla nueva. Las FK omitidas gráficamente en columnas `*_id` siguen siendo obligatorias hacia la tabla indicada por el nombre; IDs de versión son UUID salvo observaciones/evidencias, que son bigint. Números de revisión/intento son enteros, flags booleanos, textos descriptivos `text` y snapshots `jsonb`.

**I** = primer incremento funcional sanitario: incluye recepción fiable, recorrido, planes versionados, cálculo histórico, actuaciones, informes y avisos trazados. Puede entregarse por cortes internos, pero no anunciar cumplimiento completo antes de tenerlos. **C** = condicional a una regla pendiente, conservando el espacio de diseño. **O** = optimización/extensión posterior. Versiones son append-only; sus cabeceras estables pueden apuntar a la revisión actual mediante CAS. Tablas de leases, progreso y punteros actuales son mutables y reconstruibles.

No propongo event sourcing universal. Para los dominios de baja frecuencia se usan **revisiones completas del pequeño agregado**, con filas normalizadas de su línea temporal. Evita editar `valid_to` de hechos antiguos y simplifica consultar una revisión. Tiene coste de copia proporcional a movimientos/asignaciones por revisión; medirlo antes de sustituirlo por deltas.

### 4.2 Identidades, fuentes y ubicación

| Tabla / etapa | Columnas principales | Claves, restricciones e índices |
|---|---|---|
| `actors` I | `id uuid`, `kind text` (persona/integración/sistema), `display_name text`, `external_ref text NULL`, `disabled_at` | PK; conservar identidad aunque el usuario de acceso se desactive. No guardar credenciales. Emisiones/actuaciones fijan además un snapshot legible. |
| `locations` I | `id uuid`, `code text`, `name text`, `kind text` (cámara/almacén/terminal), `timezone text`, `archived_at` | PK; `UNIQUE(code)` si el catálogo nuevo adopta esa regla; índice activo parcial. No borrar referencias sanitarias. Metadatos utilizados en documentos se congelan; cambios relevantes de tipo/zona se auditan. |
| `sources` I | `id uuid`, `name`, `adapter_kind`, `registered_at`, `disabled_at` | PK; identidad estable de instalación, no de token. |
| `source_epochs` I | `id uuid`, `source_id → sources`, `epoch_key text`, `identity_contract jsonb`, `started_at NULL`, `recorded_at`, `reason`, `predecessor_id NULL` | `UNIQUE(source_id,epoch_key)`; FK de predecesor; validación de misma fuente. Cerrar una época no impide reintentos de eventos anteriores. |
| `source_entities` I | `id uuid`, `source_id → sources`, `external_key text`, `quantity text`, `current_mapping_version_id NULL`, `retired_at` | `UNIQUE(source_id,external_key)`; si se recicla entidad para otro dispositivo, registrar nueva continuidad/identidad explícita. FK compuestas/validación transaccional impiden combinar entidad y época de fuentes distintas y mapping de otra entidad. |
| `sensor_mapping_versions` I | `id uuid`, `entity_id → source_entities`, `revision int`, `previous_id NULL`, `recorded_at`, `actor_id`, `reason`, `change_id` | `UNIQUE(entity_id,revision)`; revisión positiva; predecesor de la misma entidad y CAS. |
| `sensor_mapping_intervals` I | `id uuid`, `version_id → sensor_mapping_versions`, `location_id → locations`, `valid_from`, `valid_to NULL`, `position text NULL`, `provenance text`, `certainty text` | `CHECK(to IS NULL OR from<to)`; índice `(version_id,valid_from)`; exclusión GiST de solapamiento dentro de una versión de entidad cuando es una instalación física única. SQL PG específico. No atribuir intervalos anteriores sin evidencia. |

La simultaneidad de varios sensores en una cámara **sí** cabe; exclusión por posición/cámara solo si el usuario la establece. Para evitar mezcla de revisiones, toda evaluación fija los IDs de las versiones de mapping. Una lectura tardía se une por `observed_at` con esa versión, nunca por la cámara actual.

### 4.3 Recepción, evidencia y progreso

| Tabla / etapa | Columnas principales | Claves, restricciones e índices |
|---|---|---|
| `ingestion_batches` I | `id uuid`, `source_id`, `client_batch_id text`, `lane text` (live/history), `protocol_version int`, `payload_hash bytea`, `request_body bytea`, `received_at`, `stored_at`, `item_count int`, `receipt jsonb`, `actor_id` | `UNIQUE(source_id,client_batch_id)`; cantidad acotada positiva; recibo/cuerpo contractual sin secretos inmutables; índice `(lane,stored_at,id)`. El cuerpo permite verificar el hash y reconstruir el sobre exacto; su duplicación parcial con evidencia se incluye en mediciones de espacio. |
| `ingestion_attempts` I | `id uuid`, `source_id`, `client_batch_id`, `batch_id NULL → ingestion_batches`, `received_at`, `actor_id`, `request_hash`, `outcome text`, `conflicting_body bytea NULL` | Evidencia por intento admitido; índice `(source_id,client_batch_id,received_at)`. Conservar cuerpo completo en conflicto de sobre; los reintentos iguales solo necesitan referencia/hash. Limitar tamaño/abuso antes de admitir custodia. |
| `source_reports` I | `id bigint`, `epoch_id`, `entity_id`, `identity_namespace text`, `source_event_id text`, `first_batch_id`, `initial_received_at` | `UNIQUE(epoch_id,entity_id,identity_namespace,source_event_id)` con campos no nulos y longitudes acotadas; índice `(entity_id,id)`. No particionada inicialmente. `initial_received_at` corresponde al recibo creador; el mínimo de recepciones conocidas se consulta en recibos/intentos, pues un commit posterior puede aportar una llegada HTTP anterior. |
| `report_evidence` I | `id bigint`, `report_id → source_reports`, `content_hash`, `canonicalization_version`, `raw_payload bytea`, `raw_state text NULL`, `raw_unit text NULL`, `source_time_text`, `source_precision`, `observed_at NULL`, `captured_at NULL`, `source_sequence NULL`, `clock_quality`, `first_batch_id` | `UNIQUE(report_id,content_hash,canonicalization_version)` más contraste de bytes; `CHECK` tamaño hash/secuencia. Índice `(observed_at,report_id)` solo si las consultas crudas lo justifican. No sobreescribir para completar unidades. |
| `ingestion_batch_items` I | `batch_id`, `ordinal int`, `report_id NULL`, `evidence_id NULL`, `disposition text`, `rejected_payload bytea NULL`, `error_code NULL` | PK `(batch_id,ordinal)`; FK compuesta `(evidence_id,report_id)` a evidencia; exactamente evidencia o payload en cuarentena. Recibo contabiliza todos los ordinales. FK e índice inverso `(report_id,batch_id)`. |
| `observation_versions` I | `id bigint`, `report_id`, `revision int`, `previous_id NULL`, `evidence_id`, `effective_observed_at NULL`, `value numeric NULL`, `unit text NULL`, `status text`, `normalizer_version text`, `recorded_at`, `actor_id`, `reason`, `change_id NULL` | `UNIQUE(report_id,revision)`; FK evidencia del mismo reporte; finitud numérica; estado válido requiere valor/unidad/tiempo, estado no numérico conserva motivo y literal en evidencia. Índices `(report_id,revision DESC)` y `(effective_observed_at,report_id)`; no `UPDATE` del original. |
| `observation_heads` I | `report_id PK/FK`, `current_version_id NULL`, `revision int` | Cabecera mutable para CAS/bloqueo de normalización y corrección; FK compuesta garantiza versión del mismo reporte. Evita bloquear para escritura las filas de evidencia inmutable y no participa en el ACK de custodia. |
| `report_identity_resolutions` C | `id uuid`, `left_report_id`, `right_report_id`, `revision int`, `decision text`, `previous_id`, `evidence jsonb`, `actor_id`, `reason`, `recorded_at` | Par canónico `left<right`, `UNIQUE(left,right,revision)`; resolver equivalencias de forma transitiva y sin ciclos contradictorios es lógica de aplicación. Inicialmente admitir estado pendiente, no fusión automática. |
| `ingestion_work` I | `batch_id PK/FK`, `stage text`, `state text`, `attempts int`, `available_at`, `lease_token bigint`, `leased_until NULL`, `claimed_by NULL`, `last_error NULL`, `completed_at NULL` | Una obligación durable por lote; índice parcial `(available_at,batch_id) WHERE state IN ('pending','retry')` y `(leased_until) WHERE state='running'`. `stage` avanza solo con efectos comprometidos; ningún cursor por `MAX(report_id)`. |
| `work_attempts` I | `id uuid`, `batch_id`, `token bigint`, `started_at`, `ended_at NULL`, `outcome`, `error_code NULL` | `UNIQUE(batch_id,token)`; historial operacional. Cierre del intento es metadata mutable; una rectificación manual de resultado queda en auditoría. |
| `recovery_runs` I | `id uuid`, `source_id`, `entity_id`, `epoch_id`, `requested_from`, `requested_to`, `source_kind`, `status`, `started_at`, `finished_at NULL` | Periodo válido; índice `(source_id,status,started_at)`; fuente/método/versiones quedan identificados. |
| `recovery_pages` I | `id uuid`, `run_id`, `page_key text`, `cursor_before jsonb`, `cursor_after jsonb`, `queried_at`, `result_count`, `source_coverage text`, `source_hash NULL` | `UNIQUE(run_id,page_key)`; cursores opacos con contrato, no solo timestamp. Página vacía significa consultada, no cobertura completa. |
| `recovery_page_batches` I | `page_id`, `batch_id` | PK compuesta/FK; permite muchos lotes por página. Confirmación de página requiere todos sus lotes durables y disposición de cuarentenas explícita. |
| `capture_status_events` I | `id uuid`, `source_id`, `epoch_id`, `event_key`, `event_kind`, `reported_at NULL`, `received_at`, `entity_id NULL`, `details jsonb` | `UNIQUE(epoch_id,event_key)`; índice `(source_id,received_at)`. Pausa/reanudación, reboot, error de disco, capacidad/edad/contadores y heartbeat. Pérdida exacta/estimada/desconocida no se confunden. |

Si una misma identidad recibe evidencia contradictoria, los items y variantes ya conservan el conflicto; su resolución se registra mediante una nueva `observation_version` con actor/motivo y referencias a las variantes consideradas. La existencia de variantes incompatibles aún sin procesar debe ser visible como **calidad pendiente**, no dejar pasar una lectura aparentemente válida hasta que el worker la vea.

Los intervalos sin datos se calculan y versionan en §4.6. `capture_status_events` conserva evidencia operacional; no sustituye la cobertura de cada sensor ni requiere inventar una lectura por cada segundo de silencio.

### 4.4 Lotes, división, movimientos y estancias

| Tabla / etapa | Columnas principales | Claves, restricciones e índices |
|---|---|---|
| `lots` I | `id uuid`, `current_version_id NULL`, `archived_at NULL` | Identidad estable; FK de versión perteneciente al mismo lote. No imponer unicidad del código antiguo. |
| `lot_versions` I | `id uuid`, `lot_id`, `revision int`, `previous_id NULL`, `code text`, `initial_quantity numeric(20,6)`, `unit text`, `started_at NULL`, `source_date date NULL`, `time_precision text`, `timezone text`, `recorded_at`, `actor_id`, `reason`, `change_id` | `UNIQUE(lot_id,revision)`; cantidad positiva; dato temporal exacto o fecha declarada con precisión. Índices `(lot_id,revision DESC)`, `(code)` no único salvo regla aprobada. Snapshot de ficha y línea temporal por revisión. |
| `movement_versions` I | `id uuid`, `lot_version_id`, `movement_key uuid`, `kind text`, `effective_at NULL`, `source_date NULL`, `time_precision`, `sequence int`, `status text`, `origin_actor_id`, `origin_recorded_at` | `UNIQUE(lot_version_id,movement_key)` y orden determinista `(lot_version_id,effective_at,sequence)`; motivo/autor de corrección en `lot_versions/change`. Operación anulada permanece identificable. |
| `lot_portions` I/C | `lot_version_id`, `portion_key uuid`, `quantity`, `unit`, `created_by_movement_id`, `provenance_quality text` | PK `(lot_version_id,portion_key)`; cantidad positiva; FK compuesta asegura movimiento de la misma versión. Una porción raíz basta si no hay división. |
| `movement_inputs` I/C | `movement_id`, `lot_version_id`, `portion_key` | PK `(movement_id,portion_key)`; `UNIQUE(lot_version_id,portion_key)` impide consumir una porción dos veces en esa revisión; FK de versión coherente. |
| `portion_lineage` C | `lot_version_id`, `parent_key`, `child_key`, `quantity`, `provenance_quality` | PK `(lot_version_id,parent_key,child_key)`; FK a ambas porciones, `parent<>child`, cantidad positiva. Aciclicidad y conservación requieren validar todo el recorrido transaccionalmente. |
| `portion_stays` I | `id uuid`, `lot_version_id`, `portion_key`, `location_id`, `entered_at`, `left_at NULL`, `entry_movement_id`, `exit_movement_id NULL`, `certainty text` | FK compuestas a porción/movimientos; `entered<left`; índice `(location_id,entered_at,left_at)` y `(lot_version_id,portion_key,entered_at)`; exclusión temporal por porción **dentro de la revisión**, no por lote. |

Modelo de inventario propuesto: un traslado consume porción y produce sucesoras; un traslado parcial produce destino y remanente en origen. Entrada inicial crea cantidad desde el exterior; salida/merma requieren tipos y justificación explícitos. Cada porción tiene un lugar y vida temporal. Si se permite mezcla dentro de un lote, los bordes registran cantidades y pérdida de precisión cuando corresponda; mezclar **lotes diferentes** sería otro requisito, no se presupone.

Corregir un movimiento bloquea brevemente la cabecera del lote, exige revisión esperada, construye una nueva versión completa, valida saldo no negativo/conservación/orden/dependencias y cambia el puntero al commit. No bloquear tablas de lecturas. Una corrección retroactiva puede invalidar destinos posteriores y debe rechazarse o corregirlos explícitamente en la misma revisión. La suma entre filas no se garantiza con un simple `CHECK`; protección: único servicio de escritura autorizado + bloqueo del agregado + validación íntegra; un constraint trigger diferido PG sería refuerzo opcional, con coste de mantenimiento declarado.

**División pendiente:** mantener `portion` y exclusiones por porción evita imponer accidentalmente «un lote, una cámara». No habilitar división/mezcla, mermas o salidas parciales hasta que sus reglas estén aprobadas. La capacidad del esquema no equivale a aprobación de negocio. Si solo se conoce un día, mostrar la incertidumbre de exposición; no volver a convertirlo sin advertencia en 23:59:59.

### 4.5 Planes, fases y cambios auditados

| Tabla / etapa | Columnas principales | Claves, restricciones e índices |
|---|---|---|
| `plans` I | `id uuid`, `code text`, `name text`, `archived_at NULL` | PK; identificador de catálogo. Los borradores pueden ser editables, separados de publicaciones. |
| `plan_versions` I | `id uuid`, `plan_id`, `version int`, `published_at`, `actor_id`, `reason`, `content_hash`, `definition jsonb` | `UNIQUE(plan_id,version)`; publicada append-only. Versión nueva no cambia asignaciones previas. |
| `plan_phases` I | `id uuid`, `plan_version_id`, `position int`, `name text`, `transition_definition jsonb` | `UNIQUE(plan_version_id,position)`; posición no negativa; definición preserva modo manual/automático elegido, no lo infiere. |
| `phase_limits` I | `id uuid`, `phase_id`, `quantity text`, `unit text`, `lower numeric NULL`, `upper numeric NULL`, `lower_inclusive bool`, `upper_inclusive bool` | `UNIQUE(phase_id,quantity)` si una banda por magnitud; límites finitos y `lower<=upper` si ambos; nulidad explícita = sin límite, no conforme por defecto. |
| `plan_bindings` I | `id uuid`, `location_id NULL`, `lot_id NULL`, `role text`, `current_version_id NULL` | `CHECK(num_nonnulls(location_id,lot_id)=1)` y FK reales. Rol distingue exigencia y consigna, sin decidir su precedencia. |
| `plan_binding_versions` I | `id uuid`, `binding_id`, `revision`, `previous_id NULL`, `recorded_at`, `actor_id`, `reason`, `change_id` | `UNIQUE(binding_id,revision)`; modificación por revisión esperada. |
| `plan_binding_intervals` I | `id uuid`, `binding_version_id`, `plan_version_id`, `valid_from`, `valid_to NULL`, `basis jsonb` | Intervalos `[)` no vacíos; exclusión dentro de binding/revisión para una asignación de ese rol. Índice `(binding_version_id,valid_from)`. Adaptación privada crea versión explícita, no edita plan compartido. |
| `phase_occurrences` I | `id uuid`, `binding_interval_id`, `phase_id`, `starts_at`, `ends_at NULL`, `origin text`, `transition_actor_id NULL`, `decision_evidence jsonb` | FK compuestas aseguran fase del plan asignado; tramo contenido en binding; exclusión temporal para ejecución secuencial. Validación cruzada/trigger PG, no `CHECK` con subconsulta. Cambio de fase manual/automático queda registrado. |
| `evaluation_policy_versions` I | `id uuid`, `policy_key uuid`, `revision int`, `recorded_at`, `actor_id`, `reason`, `coverage_definition jsonb`, `sensor_selection jsonb`, `plan_precedence jsonb`, `tie_clock_policy jsonb`, `algorithm_version text` | `UNIQUE(policy_key,revision)`; inmutable. Define interpretación y conserva decisiones aprobadas. Si falta regla imprescindible, resultado `undetermined`. |
| `change_records` I | `id uuid`, `command_key uuid`, `actor_id`, `actor_snapshot jsonb`, `recorded_at`, `reason text`, `kind text`, `before_refs jsonb`, `after_refs jsonb`, `details jsonb` | `UNIQUE(command_key)` con comparación de payload/actor autorizado en reintento; índice `(recorded_at,id)`. Referencias concretas mediante FK desde versiones; JSON para resumen de antes/después, no autoridad exclusiva. |
| `change_work` I | `change_id PK/FK`, `state`, `available_at`, `lease_token`, `leased_until`, `attempts`, `last_error` | Misma disciplina que `ingestion_work`; obligación creada atómicamente con movimiento, mapping, plan, corrección o resolución. Índices parciales de pendientes/leases. |

Los límites sanitarios del lote, la exigencia de cámara y una eventual consigna manual/confirmada **son hechos distintos**. Si se decide conservar propuestas y confirmaciones como el antiguo, se añade un historial de decisiones de consigna (C), ligado a versiones; no se supone que una consigna relajada autorice relajar el plan sanitario del lote. Un conflicto de planes produce un resultado explícito, no una intersección automática elegida por esta revisión.

### 4.6 Recálculo, desviaciones e incidencias

| Tabla / etapa | Columnas principales | Claves, restricciones e índices |
|---|---|---|
| `evaluation_scopes` I | `id uuid`, `location_id NULL`, `lot_id NULL`, `quantity text`, `purpose text`, `current_publication_id NULL`, `lease_token bigint`, `leased_until NULL`, `next_due_at NULL` | XOR cámara/lote, FK; unicidades parciales por sujeto/magnitud/propósito e índice de deadlines pendientes. `purpose` separa reconstrucción sanitaria de vigilancia live. Serialización breve por ámbito, fuera de recepción. |
| `dirty_windows` I | `scope_id`, `bucket_start`, `dirty_from`, `dirty_to`, `generation bigint`, `first_requested_at`, `last_requested_at`, `available_at` | PK `(scope_id,bucket_start)`; límites válidos/generación positiva; índice `(available_at,first_requested_at)`. Bucket técnico, no frontera sanitaria. Coalescer solo invalida derivados, nunca deduplica originales. |
| `evaluation_runs` I | `id uuid`, `scope_id`, `from`, `to`, `policy_version_id`, `algorithm_version`, `input_manifest jsonb`, `input_manifest_hash`, `snapshot_started_at`, `finished_at NULL`, `state`, `cause_refs jsonb`, `claimed_generation jsonb` | Índice `(scope_id,from,to)`; inmutable al sellar. Un retry reutiliza run sellado o crea uno distinto no publicado; no modifica resultados previos. |
| `evaluation_inputs` I | `run_id`, `ordinal bigint`, `observation_version_id NULL`, `evidence_id NULL`, `mapping_version_id NULL`, `lot_version_id NULL`, `binding_version_id NULL`, `identity_resolution_id NULL`, `capture_event_id NULL`, `batch_id NULL`, `batch_item_ordinal int NULL` | PK `(run_id,ordinal)`; exactamente una referencia tipada: FK simple o par completo `(batch_id,batch_item_ordinal)` a item. Índices de dependencias relevantes. Todos los inputs, incluidas variantes disputadas/items en cuarentena que explican exclusiones. Manifiesto enumera filtros, ámbito, exclusiones, etapas pendientes y orden. |
| `evaluation_tracks` I | `id uuid`, `run_id`, `location_id NULL`, `lot_version_id NULL`, `portion_key NULL`, `stay_id NULL`, `context jsonb` | FK compuestas a porción/estancia cuando existan; cámara o recorrido de una porción identificados. Un run de lote puede contener tracks simultáneos de varias porciones; no los colapsa en una calificación única. |
| `condition_intervals` I | `id uuid`, `run_id`, `track_id`, `starts_at`, `ends_at`, `state text` (in/out/unknown/undetermined), `min_value NULL`, `max_value NULL`, `known_bad_us bigint`, `unknown_reason NULL`, `resolved_limits jsonb`, `context_refs jsonb` | FK compuesta track/run; `starts<ends`; duraciones no negativas y acotadas al intervalo; índice `(run_id,track_id,starts_at)`. Exclusión por track impide doble cobertura de esa porción/cámara/magnitud, sin prohibir porciones simultáneas. |
| `deviation_results` I | `id uuid`, `run_id`, `track_id`, `starts_at`, `ends_at NULL`, `quantity`, `direction`, `min_value`, `max_value`, `known_bad_us`, `unknown_us`, `boundary_status`, `limits_snapshot jsonb` | FK compuesta track/run; índice `(run_id,starts_at)`; extremos y duraciones coherentes. Son resultados de una revisión, no identidad eterna de fenómeno físico. |
| `deviation_exposures` I | `deviation_id`, `lot_version_id`, `portion_key`, `stay_id`, `from`, `to`, `affected_quantity`, `unit` | FK compuestas de porción/estancia; PK o UQ `(deviation_id,stay_id,from)`; intersección contenida en estancia/desviación; índice `(lot_version_id,portion_key,from)`. No sumar duraciones de porciones como duración del lote sin política. |
| `deviation_links` I | `old_result_id`, `new_result_id`, `relation text` (revises/merges/splits), `recorded_at` | PK compuesta; FK restrictivas. Una relación puede ser muchos-a-muchos. No inventa una identidad única tras merge/split. |
| `evaluation_publications` I | `id uuid`, `scope_id`, `revision int`, `previous_id NULL`, `recorded_at`, `manifest jsonb` | `UNIQUE(scope_id,revision)`; catálogo inmutable de resultados visibles para el ámbito. |
| `evaluation_publication_parts` I | `publication_id`, `run_id`, `from`, `to` | PK `(publication_id,from)` y FK; intervalos no solapados por publicación; cada parte dentro del run, incluyendo todos sus tracks; índice `(publication_id,from)`. Un puntero actual cambia atómicamente, las publicaciones anteriores permanecen. |
| `incidents` I | `id uuid`, `opened_at`, `current_version_id NULL` | Expediente estable, puede reunir varias desviaciones/revisiones y observaciones. |
| `incident_versions` I | `id uuid`, `incident_id`, `revision`, `previous_id`, `status`, `summary`, `assigned_actor_id NULL`, `recorded_at`, `actor_id`, `reason` | `UNIQUE(incident_id,revision)`; no resolver expediente por el solo hecho de recuperar temperatura. |
| `incident_deviations` I | `incident_version_id`, `deviation_id`, `relation text` | PK compuesta/FK; preserva qué revisión se vinculó. Revisión nueva explicita cambios de vínculo. |

Un informe de lote puede consumir resultados directos del ámbito lote o la composición de tramos de cámara + estancias + exigencias del lote. La política debe distinguirlos: no reutilizar automáticamente la calificación de cámara cuando el límite del lote difiere. El cálculo fija siempre porciones/estancias y límites efectivos propios.

### 4.7 Actuaciones, documentos y notificaciones

| Tabla / etapa | Columnas principales | Claves, restricciones e índices |
|---|---|---|
| `corrective_actions` I | `id uuid`, `incident_id NULL`, `location_id NULL`, `lot_id NULL`, `current_version_id NULL` | Al menos un contexto FK; permite observación/actuación sin desviación automática. |
| `corrective_action_versions` I | `id uuid`, `action_id`, `revision`, `previous_id`, `kind`, `description`, `cause NULL`, `status`, `responsible_actor_id NULL`, `executor_actor_id NULL`, `occurred_at NULL`, `due_at NULL`, `completed_at NULL`, `verification jsonb NULL`, `verified_by NULL`, `verified_at NULL`, `recorded_at`, `actor_id`, `reason` | `UNIQUE(action_id,revision)`; ejecutor y registrador son roles separados que pueden recaer en la misma persona; estado completado exige datos acordados de ejecución. Corrección del resultado es otra revisión, no solo nota libre. Índice de pendientes por responsable/vencimiento. |
| `evidence_assets` I | `id uuid`, `content_hash`, `byte_length bigint`, `mime`, `storage_key NULL`, `storage_version NULL`, `inline_bytes bytea NULL`, `created_at`, `created_by`, `retained_at NULL` | Exactamente almacenamiento externo identificado o bytes PG; hash/tamaño verificados. Restricción de no sustitución; FK restrictivas desde vínculos. No prescribir proveedor. |
| `action_assets` I | `action_version_id`, `asset_id`, `caption` | PK/FK; vínculo histórico inmutable. Desvincular crea versión nueva sin destruir activo retenido. |
| `reports` I | `id uuid`, `location_id NULL`, `lot_id NULL`, `from`, `to`, `title` | XOR sujeto/FK; periodo válido. Documento lógico por ámbito/periodo, no consulta efímera. |
| `report_revisions` I | `id uuid`, `report_id`, `revision`, `previous_id NULL`, `issued_at`, `issued_by`, `issuer_snapshot`, `reason`, `timezone`, `boundary_convention`, `manifest_asset_id`, `document_asset_id`, `content_hash`, `render_version`, `status` | `UNIQUE(report_id,revision)`; emisión inmutable. Anular/sustituir se registra en nueva revisión/acto, no editando bytes ni `issued_at`. Índice `(report_id,issued_at)`. |
| `report_runs` I | `report_revision_id`, `run_id`, `from`, `to` | PK `(report_revision_id,run_id,from)`; FK restrictivas a runs sellados; cubren periodo por magnitud/track o explicitan huecos. |
| `report_actions` I | `report_revision_id`, `action_version_id` | PK compuesta/FK; congela actuaciones incluidas; no recuperarlas de su estado actual al descargar. |
| `notification_rules` I | `id uuid`, `name`, `current_version_id NULL`, `disabled_at NULL` | Cabecera; no selecciona canal concreto en este diseño. |
| `notification_rule_versions` I | `id uuid`, `rule_id`, `revision`, `conditions jsonb`, `timing_policy jsonb`, `recipient_policy jsonb`, `template jsonb`, `recorded_at`, `actor_id`, `reason` | `UNIQUE(rule_id,revision)`; regla/contenido histórico inmutables. Persistencia/repetición/recuperación separadas de detección sanitaria. |
| `notification_decisions` I | `id uuid`, `rule_version_id`, `incident_id NULL`, `run_id NULL`, `deviation_id NULL`, `decision_key text`, `decision text`, `reason`, `created_at` | `UNIQUE(rule_version_id,decision_key)`; clave de transición/recordatorio de negocio, **no cada nuevo run**. Registrar supresión histórica/revisión ambigua. |
| `notification_deliveries` I | `id uuid`, `decision_id`, `recipient_key text`, `recipient_snapshot jsonb`, `channel_key text`, `content bytea`, `content_hash`, `due_at`, `status`, `provider_idempotency_key text`, `lease_token`, `leased_until NULL`, `provider_message_id NULL` | `UNIQUE(decision_id,recipient_key,channel_key)`; un intento lógico tiene contenido/destino fijos; índice parcial `(due_at,id)` para pendientes. Estados pending/running/accepted/failed/unknown; delivered solo con evidencia específica. |
| `notification_attempts` I | `id uuid`, `delivery_id`, `attempt_no int`, `started_at`, `finished_at NULL`, `outcome`, `provider_code NULL`, `provider_message_id NULL`, `response_evidence jsonb NULL`, `reconciled_by NULL`, `reason NULL` | `UNIQUE(delivery_id,attempt_no)`; evidencia de red o conciliación diferenciada. Nunca guardar secretos del transporte. |
| `report_notifications` I | `report_revision_id`, `delivery_id`, `snapshot jsonb` | PK/FK; congela el estado/contenido de avisos incluido al emitir, aunque lleguen estados posteriores. |

Para un primer volumen pequeño, almacenar documento/manifiesto en `bytea` permite emisión totalmente transaccional en PG. Si el tamaño aconseja almacenamiento externo, usar intención → objeto con clave única no sobrescribible → verificar bytes/hash → transacción de emisión. Un fallo antes de emitir deja un huérfano conciliable, no un informe falsamente emitido. Metadatos y bytes requieren backup/restore compatible; un hash sin bytes recuperables no conserva el documento. La ubicación externalizada es una decisión operativa posterior, sin elegir proveedor aquí.

### 4.8 Relaciones principales

```mermaid
erDiagram
    SOURCES ||--o{ SOURCE_EPOCHS : continuidad
    SOURCES ||--o{ SOURCE_ENTITIES : entidades
    SOURCE_EPOCHS ||--o{ SOURCE_REPORTS : identifica
    SOURCE_ENTITIES ||--o{ SOURCE_REPORTS : reporta
    SOURCE_REPORTS ||--|{ REPORT_EVIDENCE : originales
    INGESTION_BATCHES ||--|{ INGESTION_BATCH_ITEMS : contiene
    REPORT_EVIDENCE ||--o{ INGESTION_BATCH_ITEMS : recibido
    INGESTION_BATCHES ||--|| INGESTION_WORK : pendiente_atomico
    SOURCE_REPORTS ||--o{ OBSERVATION_VERSIONS : interpreta
    SOURCE_ENTITIES ||--o{ SENSOR_MAPPING_VERSIONS : ubicacion_versionada
    SENSOR_MAPPING_VERSIONS ||--o{ SENSOR_MAPPING_INTERVALS : intervalos
    LOCATIONS ||--o{ SENSOR_MAPPING_INTERVALS : mide
    LOTS ||--|{ LOT_VERSIONS : historia
    LOT_VERSIONS ||--o{ MOVEMENT_VERSIONS : movimientos
    LOT_VERSIONS ||--|{ LOT_PORTIONS : porciones
    LOT_PORTIONS ||--o{ PORTION_STAYS : estancias
    LOCATIONS ||--o{ PORTION_STAYS : aloja
    PLANS ||--|{ PLAN_VERSIONS : publica
    PLAN_VERSIONS ||--|{ PLAN_PHASES : fases
    PLAN_PHASES ||--o{ PHASE_LIMITS : limites
    PLAN_BINDINGS ||--|{ PLAN_BINDING_VERSIONS : revisa
    PLAN_BINDING_VERSIONS ||--|{ PLAN_BINDING_INTERVALS : aplica
    PLAN_VERSIONS ||--o{ PLAN_BINDING_INTERVALS : version_fija
    EVALUATION_SCOPES ||--o{ DIRTY_WINDOWS : invalida
    EVALUATION_SCOPES ||--o{ EVALUATION_RUNS : calcula
    EVALUATION_RUNS ||--|{ EVALUATION_INPUTS : fija_entradas
    EVALUATION_RUNS ||--|{ EVALUATION_TRACKS : recorridos
    EVALUATION_TRACKS ||--o{ CONDITION_INTERVALS : porcion_o_camara
    EVALUATION_RUNS ||--o{ CONDITION_INTERVALS : cobertura
    EVALUATION_RUNS ||--o{ DEVIATION_RESULTS : desviaciones
    DEVIATION_RESULTS ||--o{ DEVIATION_EXPOSURES : afecta
    INCIDENTS ||--|{ INCIDENT_VERSIONS : gestiona
    INCIDENTS ||--o{ CORRECTIVE_ACTIONS : actuaciones
    CORRECTIVE_ACTIONS ||--|{ CORRECTIVE_ACTION_VERSIONS : evidencia
    REPORTS ||--|{ REPORT_REVISIONS : emite
    REPORT_REVISIONS ||--|{ REPORT_RUNS : resultados_fijados
    EVALUATION_RUNS ||--o{ REPORT_RUNS : sustenta
    EVIDENCE_ASSETS ||--o{ REPORT_REVISIONS : bytes_retenidos
    NOTIFICATION_RULES ||--|{ NOTIFICATION_RULE_VERSIONS : politica
    NOTIFICATION_RULE_VERSIONS ||--o{ NOTIFICATION_DECISIONS : decide
    NOTIFICATION_DECISIONS ||--o{ NOTIFICATION_DELIVERIES : solicita
    NOTIFICATION_DELIVERIES ||--o{ NOTIFICATION_ATTEMPTS : evidencia_envio
```

El diagrama es una vista principal; las FK compuestas y vínculos de revisiones de las tablas anteriores siguen siendo necesarios. Los punteros `current_version_id` deben garantizar pertenencia al agregado mediante FK compuesta o constraint trigger, no una FK que admita cualquier versión existente. Las FK compuestas requieren declarar las correspondientes claves UNIQUE en sus destinos. Al sellar un plan, revisión, run o emisión, se impide también insertar/modificar/eliminar sus filas hijas fuera del protocolo: proteger solo la cabecera no congela su contenido. Roles SQL sin UPDATE/DELETE de hechos y triggers de sellado, donde hagan falta, son medidas concretas de implementación; no propiedades implícitas del ORM.

## 5. Transacción de ingesta y semántica del ACK

### 5.1 Camino corto de escritura

1. En entrada HTTP: marcar recepción, autenticar instalación, acotar bytes/filas y validar sobre/versión de protocolo. No cargar modelos ni consultar cámara/plan por cada fila. Un token no válido no autoriza guardar evidencia arbitraria.
2. Validar formato e identidad antes de abrir transacción. Valor no numérico, unidad ausente o reloj sospechoso **son datos aceptables como evidencia**, no causas para perder el original. Si no puede reconocerse identidad de un item, conservarlo en cuarentena con ordinal/payload, sin declararlo reporte deduplicado.
3. En una transacción PG, crear o resolver `ingestion_batches` por su clave única. Si ya existe con igual contenido, devolver el recibo original; si difiere, persistir `ingestion_attempts` con conflicto y cuerpo acotado, confirmar ese registro y después devolver error contractual. Lanzar un error que revierta esa transacción perdería la evidencia del conflicto. No regenerar batch ID para el mismo reintento.
4. Insertar en bulk los reportes ausentes y variantes; consultar y comparar los existentes. Ordenar las claves de conflicto de manera estable para reducir deadlocks. No usar `DO UPDATE` sobre evidencia. `ON CONFLICT DO NOTHING` es solo mecanismo de inserción, no verificación de equivalencia.
5. Persistir todos los items, sus disposiciones, el recibo final y `ingestion_work(pending)` en **la misma conexión/transacción**. La suma de nuevos + repetidos + variantes conflictivas + cuarentena coincide con `item_count` y ordinales completos; validar o reforzar con trigger diferido si se permite escritura SQL adicional.
6. Commit; únicamente entonces responder con recibo estable. Puede indicar `stored_with_issues`. El adaptador solo retira esos bytes de su spool cuando valida clave/hash/cantidad y custodia de todos los items. La cuarentena ya pertenece durablemente al servidor y tiene una vía de resolución, no un agujero descartado.

Un lote válido con un evento contradictorio no debe bloquear a otros sensores: se confirma su **custodia**, no su veracidad. Para un sobre inválido que no pueda custodiarse, rechazo explícito sin ACK; el adaptador lo aísla en dead-letter durable local y permite progreso de otros lotes. La política de tamaño/estado de disco impide convertir cuarentena en almacenamiento ilimitado.

### 5.2 Concurrencia y fallos de recepción

- Dos POST iguales: `UNIQUE(source,client_batch)` arbitra. Si uno aún no confirmó, el otro espera solo dentro de timeout acotado o recibe un estado reintentable; no presume que el recibo existe leyendo una réplica atrasada.
- Dos lotes comparten un evento: unicidad fuente arbitra reporte; variante igual se reutiliza, variante incompatible se conserva. Bajo `READ COMMITTED`, un `DO NOTHING` puede perder contra una fila aún no visible al snapshot de esa sentencia; resolverla con **otra sentencia y snapshot** después de la contención, o repetir la transacción. No asumir que una CTE con `INSERT ... DO NOTHING` y `SELECT` siempre devuelve la fila ganadora [PG-I].
- Rollback a mitad: ningún recibo de custodia parcial. Crash después de commit y antes de respuesta: reintento devuelve el mismo recibo sin nueva lectura/trabajo.
- Pérdida de conexión durante commit: resultado indeterminado, resolver por clave idempotente contra el primario. Nunca repetir con otro ID «por si acaso».
- No mantener una transacción abierta durante llamadas a HA, renderizado o envío externo. Timeouts de pool, sentencia, locks y HTTP deben estar ordenados para permitir una respuesta/reintento razonable.

**`stored_at`, secuencia autoincremental y `MAX(id)` no son orden de commit.** T1 puede reservar ID 100, T2 confirmar 101 y T1 confirmar después. Un worker que avance «procesado hasta 101» perdería T1. Se seleccionan filas pendientes explícitas por estado, con búsqueda de leases vencidos; los cursores de fuente avanzan por páginas confirmadas contiguas, no por máximo global de ID o timestamp.

## 6. Ledger de lotes frente a outbox genérico

| Alternativa | Qué resuelve | Coste/riesgo | Juicio |
|---|---|---|---|
| Job por lectura | Distribución granular de CPU | Serialización/filas/claims/reintentos por evento, enorme amplificación; no garantiza atomicidad con originales | Descartado como camino ordinario. La evidencia anterior ya muestra coordinación por reporte costosa, sin demostrar una capacidad suficiente. |
| Solo `dispatch` dentro de transacción Laravel | Evita que el worker vea filas no confirmadas | El dispatch se realiza **después** del commit y puede fallar entonces; crash deja datos sin job | Insuficiente como obligación durable [F-Q]. |
| Outbox genérico por lote, insertado con recibo | Cierra el hueco datos→intención; varios consumidores/transporte externos | Relay, contratos de mensajes, ACKs y dedup de consumidores; si se borra al publicar, aún falta probar procesamiento/completitud | Válido si se necesitan múltiples consumidores externos. No hacerlo por reflejo. |
| **Ledger `ingestion_work` por lote** | Recibo→normalización→invalidación con progreso, errores y recuperación consultables | Cola especializada propia: hay que implementar claims, fencing, fairness y supervisión | Recomendado para un único PG y motor de dominio. Es una inbox/obligación durable especializada; no tiene garantías mágicas distintas del patrón outbox. |

Las tablas `ingestion_batches/items/work` tienen responsabilidades distintas: custodia, contenido y avance. El ledger no duplica el payload. Un proceso de recuperación puede descubrirlo aunque la cola genérica esté vacía o su dispatch se haya perdido. Un job Laravel opcional solo lleva IDs de lote/ámbito y llama a la misma acción idempotente; un barrido durable acotado asegura recuperación. No insertar manualmente payloads en las tablas internas `jobs` para eludir su contrato.

El ledger de ingesta puede tener una sola etapa `normalize_and_invalidate` al principio. Añadir etapas solo si hacen falta puntos de recuperación distintos. No llamar «procesado» a un lote solo porque se publicó otro job: su etapa termina al **persistir sus efectos y la obligación siguiente**.

### 6.1 Claims, leases y fencing

1. Reclamar un conjunto pequeño de pendientes mediante `FOR UPDATE SKIP LOCKED`, actualizar estado, incrementar `lease_token`, fijar `leased_until` con reloj PG y registrar intento; commit inmediato. `SKIP LOCKED` sirve para cola, no para consultas sanitarias completas [PG-L].
2. Leer entradas inmutables y calcular fuera del lock largo. Cada etapa tiene presupuesto de tiempo y tamaño. Renovar lease solo si el token sigue perteneciendo al worker; pausas no implican propiedad perpetua.
3. Antes de publicar efectos, abrir transacción, bloquear fila de trabajo y comprobar **token y vigencia**. Inserciones/versiones tienen claves idempotentes o CAS. Escribir normalizaciones, invalidaciones y `completed_at` juntos.
4. Si el proceso cae antes de ese commit, no hay efecto publicado o el retry lo reconoce por clave. Si cae después, el ledger ya está completo; repetir no duplica efectos.
5. Si un worker lento pierde lease y otro lo recupera, el antiguo no puede publicar aunque siga ejecutándose. El token es la valla de exclusión. Leases sin comprobación final **no** garantizan exclusión.

No basta con un `INSERT ... ON CONFLICT DO NOTHING` en resultados seguido de `done`: también hay que verificar que el resultado existente pertenece a la misma entrada/algoritmo. Normalización y corrección manual del mismo reporte se serializan sobre `observation_heads` con revisión esperada; un normalizador viejo no puede borrar una decisión humana posterior. Claims/bloqueos se hacen sobre cabeceras mutables con permisos apropiados; no conceder UPDATE sobre evidencia solo para poder reclamar trabajo.

Los intentos repetidos con error permanente pasan a estado visible bloqueado/revisión, conservando entrada y causa. El barrido no debe reintentar cada segundo un lote venenoso. Reintentos técnicos acotados con backoff/jitter, presupuesto por fuente y métricas de edad. Captura sigue recibiendo otros lotes.

## 7. Recálculo coalescido sin perder invalidaciones

### 7.1 Propagación durable y generaciones

La recepción solo crea `ingestion_work`; no toca locks de cámaras/lotes/planes. El procesador de lote agrupa las observaciones por entidad/rango y crea invalidaciones por ámbitos afectados. `change_work` hace lo mismo por mapping/movimiento/plan/corrección, considerando **ubicaciones/periodos anteriores y nuevos**, no solo el destino actual. Si todavía no hay mapping, conserva estado sin atribuir; una asignación posterior dispara su recálculo.

`dirty_windows` coalescea por ámbito y bucket técnico (p. ej. día UTC como candidato a medir): `dirty_from=min`, `dirty_to=max`, `generation=generación+1`. El bucket no decide la regla sanitaria ni hace que cada día sea un episodio separado. Los upserts ocurren en workers y por conjunto, no uno por lectura en recepción.

Un evaluador toma un lease del ámbito y captura las generaciones que va a atender. Después de fijar inputs y calcular, publica únicamente con el token vigente. **Limpia una ventana solo si su generación sigue siendo la capturada**; si llegó una invalidación durante el trabajo, la fila permanece pendiente. Una alternativa equivalente es separar solicitudes append-only y confirmaciones de rangos, más costosa al inicio. No basta con borrar `dirty=true` al terminar.

Hay espera de coalescing breve y **edad máxima** para que una entrada continua no retrase indefinidamente el cálculo. Live y backfill disponen de ámbitos/propósitos y presupuestos distintos. No imponer «reiniciar siempre si apareció un dato nuevo»: bajo tráfico continuo jamás publicaría. Se permite publicar una revisión coherente de un conjunto fijado, mostrando atraso e invalidaciones posteriores pendientes.

**El silencio también debe activar evaluación.** Al publicar estado live se persiste `next_due_at` para caducidad de cobertura, persistencia, recuperación o transición de fase conocida. Un barrido de deadlines vencidos crea/coalescea la invalidación y avanza el deadline en la misma transacción; valida versión/token para no ejecutar un plazo obsoleto. Tras reinicio procesa vencidos sin esperar una nueva lectura. Si no existen lecturas, el contexto/expectativa configurada permite producir estado desconocido; no suponer que la ausencia de eventos mantiene indefinidamente el último estado conforme. El plazo expresa lógica versionada de aplicación, no una alarma automática del ORM.

Un manifiesto debe incluir también evidencia en cuarentena/conflicto y avance de normalización pertinente: no llamar «corte completo hasta T» a una evaluación cuando existen recibos anteriores aún sin interpretar. Puede emitirse un informe parcial si la política lo permite y lo declara, o esperar esas etapas. No cerrar un watermark con `MAX(observed_at)`.

### 7.2 Entradas fijadas y commit fuera de orden

En el primer incremento, cada run acotado fija `evaluation_inputs` y versiones de dominio mediante una transacción **`REPEATABLE READ`** sobre el primario; después libera conexión/snapshot y calcula desde esas referencias inmutables. Se guarda el conjunto exacto, su orden/criterios, el algoritmo y la política. Un corte por `received_at <= T` solamente no basta: puede incluir mañana una transacción que estaba pendiente al emitir hoy.

Fijar todos los IDs cuesta O(n) referencias por run. Es deliberado para demostrar reproducibilidad, no una afirmación de escalado infinito. Para periodos grandes, componer runs acotados y conservar el manifiesto de composición. Si sus snapshots difieren, declararlo: la emisión fija esa composición exacta, **no afirma un único instante global de conocimiento**. Optimización O: manifiestos comprimidos por chunks/recibos sellados y digest, manteniendo posibilidad de recuperar cada entrada; un digest aislado no basta.

Consultar «estado actual corregido» usa punteros actuales. Consultar «lo utilizado al emitir R» usa `report_revision` y sus inputs/versiones, sin depender de punteros. Una consulta histórica de revisiones por `recorded_at` muestra hechos registrados hasta esa fecha, pero el reloj de escritura no prueba visibilidad exacta de commit. Si se exige «todo lo visible exactamente a las 10:00:00» para cualquier fecha no emitida, hace falta un protocolo adicional de checkpoints de conocimiento/commit, no prometerlo a partir de `created_at`. Esta ampliación se debe acordar; los informes emitidos sí tienen conjunto exacto conservado.

### 7.3 Lecturas tardías, merge/split y bordes

Una lectura de ayer puede cerrar un hueco, alargar un tramo, dividir una desviación o unir dos. Una corrección de movimiento cambia qué porciones se exponen. No actualizar el mismo `deviation_id` a otro significado.

- Recalcular desde el predecesor que influye en la cobertura hasta el sucesor/contexto que restablezca el mismo estado. Incorporar ventana móvil, frescura, histéresis y transiciones según política aprobada.
- Un halo fijo de cinco minutos no demuestra corrección si un episodio continúa durante días. Extender por chunks hasta un punto de estabilización demostrable, o hasta el final del ámbito solicitado; marcar `boundary_status=open/truncated` cuando no pueda cerrarse. El trabajo no acotado se divide durablemente, no retiene una transacción infinita.
- Publicar una nueva composición atómicamente: reemplazar solo las partes cubiertas, comprobar que no deja huecos/solapamientos artificiales y conservar publicaciones previas. Serializar publicación por ámbito impide dos resultados actuales contradictorios; la captura no participa en ese lock.
- Guardar relaciones muchos-a-muchos `deviation_links`. Incidencias, actuaciones y avisos anteriores siguen apuntando al resultado que motivó la decisión, junto con enlaces a revisiones posteriores.
- El backfill no dispara por sí solo todos los avisos que se habrían enviado ayer. Una revisión histórica genera decisión de supresión/revisión; la política de avisar ahora por un hallazgo histórico sigue pendiente. Tampoco una nueva UUID de resultado equivale a «nuevo episodio live».

Intervalos de movimientos, mappings, fases, evaluación e informes usan `[inicio,fin)`. Un traslado A→B exactamente a las 10:00 atribuye el reporte de las 10:00 a B si su reloj/precisión lo permiten; valores simultáneos sin orden se muestran como tales. Límites inclusivos de temperatura/humedad son otra decisión, separada del cierre temporal.

## 8. Captura, buffers y saturación: garantías finitas

### 8.1 Independencia real del histórico

En el adaptador, captura live, persistencia local, sender live y recuperación Recorder son tareas separadas. La captura se instala con configuración verificada y disponible localmente; **no espera terminar el histórico ni descargarlo entero al arrancar**. El backfill puede detenerse y reanudarse sin quitar listeners live. El spool conserva IDs/sobre antes de enviar y solo elimina tras recibo validado.

Reservar independientemente:

- RAM de captura y almacenamiento durable live; el importador no puede gastar esa reserva.
- Espacio y número de items de histórico/cuarentena, con límites también en bytes.
- Concurrencia/red live; un único POST histórico lento no puede monopolizar todos los turnos.
- Presupuesto de CPU/I/O del adaptador: leer Recorder en páginas y persistir segmentos acotados; no reconstruir/reescribir toda la cola al capturar cada reporte.
- Procesos/pools y concurrencia de recepción live, recepción histórica, recálculo e informes en servidor. Nombres de cola distintos sin estos presupuestos no dan aislamiento.

En presión, reducir/parar primero nuevas páginas de histórico y sus envíos; preservar avance ya durable. Si live también supera capacidad durante demasiado tiempo, registrar inicio/fin de pausa, contador mínimo conocido y pérdida indeterminada, y mostrar degradación. Ningún esquema permite conservar eventos ilimitados en disco finito. Si la fuente permite backpressure real se aprovecha; un bus de estados HA no demuestra que el dispositivo retenga todos los reportes.

Una caída antes de persistir el callback puede perder el evento y su ID. La garantía comienza después de la persistencia local comprobada; reducir ventana y exponerla. Tras un crash, un hueco entre último checkpoint de captura y reinicio queda incierto aunque no haya un evento «pausa» escrito. Heartbeat ausente no determina si falló red, proceso o sensor; registrar evidencia y desconocimiento.

### 8.2 Cursores de recuperación tipados

Separar al menos: **consultado en fuente → persistido en spool → confirmado por servidor → normalizado → evaluado**. Una página solo adelanta el cursor local junto con su contenido durable. La frontera confirmada remota avanza por páginas contiguas confirmadas, no hasta el último ACK fuera de orden. Los cursores deben incluir desempate estable (`timestamp,source_row_id` u opaco del API); si hay empate sin paginación segura, la ventana queda incompleta y se informa, no se salta.

Recorder puede haber purgado/excluido datos o no guardar reportes iguales. «Página vacía» y «recorrido hasta hoy» no equivalen a continuidad física demostrada. Conservar periodo solicitado, método/versiones, límites de retención conocidos, estado de cobertura y errores por entidad. Nunca fabricar muestras para cubrir silencio.

### 8.3 Panel operacional mínimo

Por fuente/entidad: última observación declarada, última captura conocida, última recepción PG, último ACK informado por adaptador, última normalización/evaluación; cantidad/bytes/edad de cola por carril; conflictos/cuarentenas; heartbeat y versión; pausas/reinicios; fronteras de cada recuperación; cobertura conocida/desconocida; conexión PG/pool y edad del trabajo pendiente. No usar una luz «HTTP conectado» como prueba de captura sana. La aplicación puede conocer su commit, pero solo el adaptador puede confirmar que recibió el ACK.

## 9. Escalado: hipótesis medibles, no benchmarks inventados

Los informes anteriores observaron 36 asociaciones/reportes live en un episodio y 8.457 filas en otra consulta; no establecen frecuencia real, picos ni crecimiento anual. Antes de fijar capacidad: censar entidades por magnitud, distribución de intervalos entre reportes (incluidos repetidos), bytes p50/p95/máximo, años recuperables, concurrencia de informes y autonomía offline deseada.

### 9.1 Escenarios de dimensionamiento propuestos

Son **cargas sintéticas para acordar y medir**, no rendimientos logrados ni recomendaciones de hardware:

| Hipótesis | Entrada | Volumen derivado |
|---|---|---|
| A: 36 entidades, un reporte/60 s | 0,6 reportes/s | 51.840/día; 18.921.600/año de 365 días. |
| B: 100 entidades, un reporte/10 s | 10 reportes/s | 864.000/día; 315.360.000/año. |
| Ráfaga B×10 durante 10 min | 100 reportes/s | 60.000 reportes en la ráfaga; no equivale a media sostenida. |
| Autonomía B durante 24 h sin ACK | 10 reportes/s | Al menos 864.000 entradas live, más margen y bytes de metadatos. |

Si una entrada durable ocupase **1 KiB** antes de réplicas/WAL/índices, B requeriría aproximadamente 844 MiB por 24 h solo de contenido. Es una hipótesis ilustrativa; medir tamaño real de spool y `pg_total_relation_size`, incluidos variantes, recibos, índices, manifests, WAL y backups. A 10/s, una reserva de 50.000 entradas cubre solo 5.000 s (≈83 min) sin drenaje. No heredar el límite antiguo como dimensionamiento aprobado.

Fórmulas: `autonomía ≈ reserva_bytes / (tasa_entrada × bytes_por_evento)`; si llegan `λ` y se confirman `μ`, el atraso crece a `λ−μ`; para drenar backlog `H` con entrada continua, `T≈H/(μ−λ)` si `μ>λ`. Distinguir servicio live, importación y recálculo: no sumar como si fueran etapas intercambiables.

### 9.2 Medición y objetivos candidatos

- Ensayar lotes de 100, 250 y 500 reportes y límite de bytes; comenzar con 100 es una hipótesis conservadora, **no un óptimo demostrado**. En live, flush por tiempo además de tamaño para no esperar minutos con pocos sensores. Framework documenta 65.535 parámetros por sentencia PG; el número de columnas limita filas [F-D].
- Medir RTT externo, espera de pool, espera de lock, duración de transacción y p50/p95/p99 ACK; throughput de reportes nuevos y repetidos; WAL/bytes por reporte, CPU, I/O, autovacuum, tamaño de índices y backlog derivado.
- Ensayo de coexistencia candidato: B durante 2 h con histórico suficiente para mantener el importador ocupado (p. ej. 10 millones de filas sintéticas), más ráfaga de diez minutos. Objetivo de aceptación **a acordar**: p99 de custodia live <2 s en red nominal, ninguna pausa causada por importación dentro de capacidad prevista, todo ID durable confirmado o identificado pendiente, y drenaje medido positivo. No afirmar que hoy se cumple.
- Repetir con latencia/red degradada, PG inaccesible, worker parado, disco local cerca de umbral y conflictos permanentes. Medir cuánto tarda en recuperarse cada etapa; un test de Store con ACK instantáneo no valida este recorrido.
- El histórico debe progresar con un cupo mínimo cuando live está dentro de su presupuesto; si live excede lo acordado, suspender histórico explícitamente. Prioridad estricta sin cuota puede hambrientar el backfill; repartir 50/50 sin considerar latencia puede perjudicar live.

### 9.3 PostgreSQL externo y procesos

Presupuesto de conexiones: `Σ(instancias_por_rol × pools_por_instancia × máximo_pool) + conexiones_operativas ≤ límite_disponible`, incluyendo rolling deploy con procesos viejos y nuevos, scheduler, CLI, colas, cache/sesiones y posibles lectores. El default documentado es 10 por conexión/pool, con apertura perezosa y timeout de adquisición de 30 s [F-D]; multiplicarlo sin pensar puede agotar el externo.

Ejemplo **solo presupuestario** si se concedieran 60 conexiones útiles: 2 procesos de recepción×6 =12; 1 procesador live×4 =4; 1 importador×2 =2; 1 evaluador×4 =4; 1 emisor×2 =2; total 24 antes de web/administración/despliegue. No es configuración recomendada ni ejecutada. Una reserva que no se incorpora al presupuesto global no existe realmente. Más conexiones no implica más capacidad de disco/WAL.

Roles/procesos separados con límites de concurrencia y timeouts por función; cancelar/throttlear backfill si se deteriora el SLO live. Locks de inventario y evaluación no participan en recepción. No usar una transacción histórica de millones de filas; commits acotados. No mantener cursores PG abiertos durante renderizado: retienen una conexión [F-D].

ACKs, leases, detección de duplicados y fijación de manifiestos consultan el **primario**. Réplicas atrasadas sirven para otras lecturas con atraso visible, no para confirmar ausencia de un recibo. Si hay pooler externo en modo transacción, verificar compatibilidad y evitar depender de estado de sesión/locks de sesión; usar transacciones explícitas. El readiness de ingesta debe consultar PG: que el proceso arranque no demuestra accesibilidad porque el pool es lazy.

Un fallo compartido de CPU/disco/PG puede detener ambos carriles pese a pools distintos. El compromiso defendible es **backfill acotado sin bloqueos de diseño sobre captura**, demostrado bajo carga objetivo; no aislamiento físico absoluto en un mismo servidor.

## 10. Índices, particiones y conservación

### 10.1 Primer incremento sin particiones

Mantener índices de identidad y acceso imprescindibles. Consultas de cámara resuelven entidades/mappings y sus intervalos; la proyección normalizada puede incorporar `entity_id` derivado y FK coherente para índice `(entity_id,effective_observed_at,report_id,revision)` si evita un join caro. No almacenar una cámara actual como autoridad en la lectura cruda. Cualquier desnormalización de ubicación identifica la versión de mapping y es reconstruible.

Los índices parciales de pendientes evitan barrer todo el historial del ledger. Tablas de trabajo con updates frecuentes necesitan vigilancia de bloat/autovacuum; separarlas de evidencia append-only ayuda. BRIN sobre tiempo de recepción es candidato O si hay correlación física; `observed_at` con backfill muy desordenado puede correlacionar mal. No crear GIN sobre todo JSON ni índices para cada columna por anticipación. Agregados/downsampling para gráficos son O y no reemplazan originales.

### 10.2 Particionamiento nativo: coste de integridad

La documentación PG fija que una PK/UNIQUE del padre particionado debe incluir todas las columnas de partición [PG-P]. Por tanto:

1. Particionar `source_reports` por `observed_at` y declarar `UNIQUE(epoch,entity,event_id,observed_at)` **cambia la garantía**: el mismo evento con timestamp contradictorio puede aparecer en dos particiones. Tampoco se tiene PK global `id` sola. No es una deduplicación equivalente.
2. Mantener `source_reports` como registro global no particionado de identidad y particionar, si se justifica, cuerpos voluminosos/series derivadas. Una FK desde la parte particionada al registro global es viable, pero no prueba por sí sola «solo un cuerpo en todas las particiones».
3. Alternativa correcta para cuerpos: registro global de evidencia con `evidence_id` y clave de localización temporal inmutable; cuerpo particionado con PK `(partition_time,evidence_id)`. Las referencias al cuerpo incluyen ambas columnas; la consistencia entre registro y cuerpo y la obligación de cuerpo existente se verifican transaccionalmente/mediante FK apropiada. La unicidad de la localización se mantiene en el registro global. No confiar solo en un trigger que busca otras particiones sin coordinación.
4. Las FK hacia tablas particionadas no están universalmente prohibidas en PG moderno, pero deben referenciar una clave única válida, por ejemplo `(partition_time,id)`, y se deben verificar las operaciones exactas en la versión elegida. Más columnas se propagan a manifests y vínculos; no eliminar esas FK para facilitar `DROP PARTITION`.
5. Partición por tiempo **de recepción** no depende de un reloj sensor defectuoso y separa escritura actual, pero las consultas por tiempo observado pueden recorrer muchas particiones. Partición por tiempo observado mejora pruning temporal, pero importaciones escriben particiones antiguas y timestamps inválidos necesitan otra ruta. No hay una opción universal óptima.
6. Hash por entidad/clave de identidad puede mantener unicidad si incluye el ámbito particionado, pero no facilita conservación por mes. Particionar por cámara es especialmente inadecuado: una corrección de mapping no debe mover la identidad original.
7. Crear/adjuntar/quitar particiones tiene locks y requisitos de validación. Índices concurrentes sobre un padre particionado requieren estrategia específica, no asumir que `.online()` resuelve todo. Falta de partición futura/antigua puede rechazar ingesta; preparar particiones y monitorizar desbordes/default es obligación operativa [PG-P].

Activar particiones solo si mediciones de volumen/índices/mantenimiento, planes de consulta y objetivos de conservación justifican la complejidad, con pruebas de claves duplicadas entre particiones, FK, backfill, restore y consulta documental. No fijar un umbral mágico de filas. La tabla global de identidad sigue creciendo: separar payload no elimina su coste.

**Archivar no es borrar.** Retirar cámara/sensor/usuario/plan del uso conserva referencias, versiones y snapshots. Una partición con evidencia de un informe no se puede descartar porque «ya es vieja». La conservación de claves idempotentes debe cubrir el horizonte de reintentos e importación; si se purgan, un reenvío antiguo puede duplicar originales. Una política de archivo requiere catálogo, acceso verificable, manifests, bytes y restauración; no elegir plazo legal aquí.

## 11. Avisos y recuperación: el efecto externo no es transaccional

Crear decisión y `notification_deliveries(pending)` en la transacción que acepta la decisión. Si se usa la cola Laravel para despertar envío, el barrido encuentra pendientes aunque se pierda el dispatch. Content/destino/canal/versiones quedan congelados antes del primer intento. No renderizar otra vez desde valores actuales al reintentar.

Reclamar entrega y persistir intento **antes** de red; después registrar resultado. Si el proveedor soporta idempotencia fiable, repetir la misma clave para el mismo contenido/destino y consultar estado cuando proceda. El alcance y caducidad de esa deduplicación deben comprobarse en el transporte elegido; aquí no se elige uno.

Si acepta y se pierde la respuesta, o el worker muere después del envío antes de guardarlo, el intento vence a **`unknown`**, no vuelve ciegamente a `pending`. Un lease/fencing SQL impide sobrescribir estados desde un worker viejo, pero **no puede deshacer ni cercar por sí solo un envío externo**. No iniciar otro envío potencial mientras el anterior pueda seguir ejecutándose salvo garantía idempotente externa o decisión explícita documentada. Una aceptación tardía debe registrarse como evidencia del intento y conciliarse, aunque el token del worker haya caducado.

`accepted` significa qué endpoint/proveedor aceptó, con ID/respuesta si existe; `delivered` y `acknowledged` requieren comprobantes específicos. Conciliación manual registra persona/motivo y no se presenta como respuesta automática. Una revisión que une/separa episodios no crea automáticamente otra entrega con un UUID nuevo. La política de repetición/recuperación y la identidad del aviso de negocio debe estar definida y fijada en `decision_key`.

## 12. Matriz de requisitos → persistencia → operación → evidencia

| Requisito de referencia | Datos y operación transaccional | Evidencia consultable / verificación |
|---|---|---|
| Sensores/cámaras, REQ 15 | Entidades y versiones/intervalos de mapping; cambio + `change_work` | Lectura tardía atribuida con mapping histórico o marcada sin ubicación. |
| Observación y llegada separadas, 17 | Evidencia cruda + recepción HTTP real persistida + hora PG/etapa | Mostrar atraso y calidad del reloj, conservando timestamp exacto declarado. |
| Cada reporte distinto; reintento sin duplicado, 19 | UQ de identidad fuente; recibo y items + ledger atómicos | Dos IDs iguales en valor/tiempo siguen siendo dos; mismo ID/payload en otro lote se reutiliza. |
| Válido/desconocido/silencio, 21,69 | Literal original, interpretación versionada, eventos de captura e intervalos unknown | `unknown`, `unavailable`, `NaN`, vacío y ausencia distinguidos; no rellenar silencio con conformidad. |
| Recorrido por cámaras y fronteras, 25–29,71 | Versión íntegra del lote, movimientos, porciones y estancias | Informe recorta por `[entrada,salida)`; división condicional sin unicidad accidental por lote. |
| Plan/fase aplicables y versiones, 33–37,70 | Publicaciones, bindings, ocurrencias y política fijada | Nuevo plan no modifica evaluación/documento anterior; conflicto de precedencia explícito. |
| Desviación, duración/extremos/afectados, 41–43,72 | Run sellado + intervalos + resultados/exposiciones | Tiempo conocido malo separado de desconocido y duración calendario; lotes/porciones identificables. |
| Informes cámara/lote/periodo, 45,65–76 | Emisión con runs/actuaciones/avisos y bytes + manifest retenidos | Descarga exacta y gráfica/límites/huecos/recorrido del documento emitido. |
| Recalcular y distinguir revisiones, 47,78 | Corrección + trabajo; generations; publicación y revisión documental nuevas | Consulta original frente a corregida, autor/motivo/cadena merge/split. |
| Actuaciones/responsables/fechas, 73 | Versiones de actuación y adjuntos retenidos | Actor registrador, ejecutor, responsable y verificador diferenciados; resultado corregible con rastro. |
| Reglas/envíos separados de desviación, 51–55,74 | Regla inmutable; decisión/entrega/intent; creación pendiente atómica | Pendiente/aceptado/fallido/desconocido con contenido y destinatario efectivo, sin inferir recepción humana. |
| Visibilidad recepción/recuperación/errores, 59 | Heartbeats/eventos, recibos, páginas, ledgers y generaciones | Dashboard por etapa; completitud no se deduce de máximo timestamp ni conexión verde. |
| Historia completa y corrección trazable, 67–78 | Originales, versiones, manifests, restricciones y backups | Restaurar informe y bytes junto con sus entradas; impedir borrado de entidades referidas. |

## 13. Compatibilidad con Laravel Rust 0.2.0

Se cargaron `writing-laravel-rust-apps`, `database-and-models` y `queues-and-workflows`. Se leyeron las guías instaladas antes de atribuir capacidades. Raíz exacta **F**: `/home/hugo/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/laravel-rust-0.2.0/docs`.

| Tema | Nativo/documentado | Trabajo específico de la propuesta |
|---|---|---|
| PG, transacciones y bulk [F-D] | SQLx/feature PostgreSQL; `db::transaction`, parámetros, inserts bulk/RETURNING, UUID, Decimal, JSON | Protocolo idempotente, comparación de contenido y recibo + ledger en una transacción son lógica propia. No asumir retry automático de todos los `40001`: guía distingue deadlocks y otros errores. |
| Tipos temporales [F-D], [F-S] | `Timestamp` acepta `TIMESTAMPTZ`/`TIMESTAMP`; precisión por defecto 6. `table.timestamp()` genera `timestamp` PG con convención UTC | DDL explícito PG para `timestamptz(6)` y rangos/exclusiones; no llamar a un método inexistente ni confundir UTC convencional con tipo SQL. |
| Claves/índices/checks [F-S] | Constructor documenta FK simples/compuestas, restrict, deferrable, checks, índices compuestos y `.online()` | Exclusiones GiST/rangos, índices parciales de trabajo, `SKIP LOCKED`, fencing/claims y restricciones cruzadas pueden requerir SQL PG parametrizado. Extensión `btree_gist` si se usan sus operadores; verificar disponibilidad externa. |
| Modelos/bulk [F-M] | `insert/upsert` bulk, sin hooks/eventos por fila | Invariantes y pending-work explícitos dentro de acción/transacción. Nunca confiar en hook `Created` para garantizar invalidación de inserts bulk. |
| Jobs [F-Q] | Cola database, jobs/batches, debounce, retry/backoff, concurrencia y recuperación de interrupciones | `dispatch` post-commit no hace outbox atómico. El ledger/fencing y su supervisión son código propio. Debounce usa cache y supersede jobs; no sustituye generaciones de intervalos ni prueba ausencia de invalidaciones perdidas. |
| Prioridad [F-Q] | `--queue=high,default` drena primero alta; `--concurrency`, default 1 | Cuotas/fairness y pools separados para no hambrientar histórico ni bloquear live no vienen garantizados por nombrar dos colas. |
| Notificaciones [F-N] | `send` espera aceptación; `queue` genera job por destinatario/canal y difiere dispatch tras commit | Estado sanitario, snapshots, intentos ambiguos, idempotencia externa y conciliación son dominio propio; verificar transporte antes de usar reintentos automáticos. |
| Migraciones [F-G] | Forward-only, `AnyTransaction`, macros de tablas del framework; concurrent index requiere migración no transaccional | No escribir migraciones en esta fase. Posteriormente usar SQL PG específico donde proceda, no editar migraciones desplegadas ni crear tablas workflow sin necesidad real. |

**No se necesitan workflows durables para cada lectura, brokers nuevos ni una autoridad remota por reporte.** Un worker/acción de dominio sobre PG y, si conviene, jobs Laravel de despertar por lote/ámbito bastan como propuesta inicial. Esto reduce coordinación, pero obliga a probar el ledger propio; no es soporte automático del framework.

Referencias instaladas:

- **[F-D]** `database.md:38–70,93–145,181–202,304–329,411–461,541–625,630–644,722–830,1004–1017,1079–1110`: drivers/pools/lazy, precisión, binding/bulk, tipos, transacciones/post-commit, lectura primaria y SQLx.
- **[F-Q]** `queues.md:80–115,491–512,525–584,587–622,899–900,974–1007,1169–1181,1208–1267`: driver database, post-commit, bulk/debounce, intentos, cadenas, batches, pruning y workers. No usar pruning de batches del framework como política de conservación sanitaria.
- **[F-M]** `models.md:1133–1189,1650–1660`: inserts/upserts bulk y ausencia de hooks/eventos.
- **[F-S]** `schema.md:140–176,308–348,369–444,471–488`: tipos, índices, FK/checks y concurrencia de índices.
- **[F-G]** `migrations.md:63–95,110–138`: atomicidad/macro tablas, forward-only y migraciones no transaccionales.
- **[F-N]** `notifications.md:179–214`: aceptación, un job por destinatario/canal, dispatch tras commit.
- **[PG-P]** [PostgreSQL 18, Table Partitioning, §§5.12.2.2–5.12.2.3 y 5.12.6](https://www.postgresql.org/docs/18/ddl-partitioning.html): mantenimiento, claves/particiones y compromisos.
- **[PG-L]** [PostgreSQL 18, SELECT, The Locking Clause](https://www.postgresql.org/docs/18/sql-select.html#SQL-FOR-UPDATE-SHARE): `SKIP LOCKED` es apropiado para colas, no ofrece vista completa; no elimina locks de tabla.
- **[PG-I]** [PostgreSQL 18, Transaction Isolation, §§13.2.1–13.2.3](https://www.postgresql.org/docs/18/transaction-iso.html): snapshots, conflicto de insert no visible en la misma sentencia, secuencias no transaccionales, repeatable read y retries.

## 14. Ataques contra mi propuesta y escenarios verificadores

Son pruebas de aceptación propuestas para un entorno aislado con PG real y procesos independientes. No se han escrito scripts ni ejecutado estos ataques. Las pruebas dentro de una única transacción revertida o con cola sync no bastan para demostrar crashes/commit/red.

| Ataque / límite de la propuesta | Escenario verificable y resultado exigido |
|---|---|
| **1. Colapso por contenido.** Una optimización de dedup usa tiempo/valor. | Enviar A y B con el mismo microsegundo y 4 °C; A se reenvía en otro lote. Deben existir dos reportes, tres recibos/items según transporte y una sola evidencia de A reutilizada. Ningún UQ incluye valor/tiempo como sustituto del evento. |
| **2. Falsa equivalencia live/Recorder.** No hay ID común. | Importar fila R con tiempo/valor idéntico a L. Mantener ambas evidencias y ambigüedad; no afirmar dos reportes físicos ni una equivalencia probada. Resolver manualmente y rectificar después sin perder originales ni informe previo. |
| **3. Envenenamiento por identidad.** Mismo ID, temperaturas/tiempos incompatibles. | Dos POST simultáneos con E=4 y E=14, y otro evento sano. Ambas variantes de E quedan retenidas/disputadas; el sano progresa. Ningún informe silenciosamente cambia a 14 ni queda la cola completa bloqueada. Repetir mismo batch con cuerpo distinto conserva conflicto y devuelve rechazo contractual. |
| **4. Reinicio/restore de fuente.** Secuencia vuelve a 1. | Reiniciar sender conservando spool y época; reintentos no duplican. Recrear Recorder, abrir época nueva; el nuevo evento 1 no colisiona con el antiguo. Si falta evidencia para reconocer frontera, bloquear equivalencia automática y exponer incertidumbre. |
| **5. Relojes falsos y empates.** Orden por ID induce duración falsa. | `unknown`, `unavailable`, vacío, `NaN`, hora futura, reloj que retrocede y dos valores simultáneos contradictorios. Literales preservados; hora de recepción tomada antes de espera de pool; estados no utilizables/ambiguos explícitos, sin duración negativa ni reescritura del observado. |
| **6. Commit fuera de orden.** El ledger intenta usar máximo ID. | T1 reserva ID menor y pausa; T2 confirma y se procesa; T1 confirma después. El barrido por estado procesa T1. Un informe fijado antes del commit T1 sigue excluyéndolo al reconstruirse por manifest. |
| **7. ACK perdido y encolado ausente.** Crash en la frontera HTTP. | Cortar antes de commit, después de commit y antes de dispatch/respuesta. En primer caso no hay recibo válido; en segundo el reintento devuelve el original y `ingestion_work` sigue descubrible aunque no exista job. |
| **8. Worker zombi.** Lease vencido pero sigue calculando. | W1 reclama token 8; vence; W2 token 9 publica. W1 intenta publicar: CAS falla. Ni cambia versión actual ni borra invalidaciones. Si crash ocurre tras efectos SQL, el done pertenece al mismo commit y retry no los duplica. |
| **9. Coalescing pierde trabajo o no termina nunca.** Entrada continua. | Durante evaluación generación 20, añadir 21; al publicar 20, 21 sigue pendiente. Mantener flujo continuo: hay publicaciones con edad máxima acotada y backlog visible, no starvation por debounce perpetuo. |
| **10. Halo insuficiente.** Tardío une episodios a través de varios buckets. | Crear dos desviaciones separadas por hueco; una lectura tardía lo cubre y las une; otra corrección introduce tramo conforme y las divide. Recalcular hasta estabilización, relaciones muchos-a-muchos y duración conocida correcta; un informe emitido previamente conserva bytes/inputs. |
| **11. Corrección de ubicación/inventario.** Se invalida solo destino nuevo. | Sensor cambia A→B a las 10:00; llega reporte de 09:00 y otro de 10:00. Corregir también un movimiento de lote a las 09:30. Deben actualizarse ambas cámaras y exposición del lote/porciones, con versiones viejas consultables y sin duplicar reportes. |
| **12. Doble gasto de porción.** Dos operarios mueven el mismo saldo. | Dos comandos con la misma revisión y consumo de porción. Solo uno avanza la cabecera; el otro falla revisión. Una división válida produce destino/remanente conservando cantidad; una corrección que vuelve negativo un saldo posterior se rechaza. |
| **13. Saturación disimulada.** Histórico usa disco y sender compartidos. | Backfill B y tráfico live objetivo, luego histórico venenoso/POST colgado. Live mantiene sus reservas/cupo y el histórico queda pendiente aislado. Agotar toda la reserva live bajo corte más largo que autonomía: registrar pausa y cobertura incierta; no decir pérdida cero. |
| **14. PG externo agotado.** Los procesos nuevos duplican pools. | Rolling deploy con máximos de conexiones y generación de informe grande. Confirmar reserva de recepción y timeouts; medir pool/latencia. Detener evaluador y arrancarlo sin reiniciar captura; todo pending se recupera. |
| **15. Particiones rompen dedup/FK.** Mismo ID con otro mes. | En diseño particionado candidato, enviar mismo evento con tiempo cambiado de mes. Registro global debe impedir segunda identidad y conservar conflicto. Probar FK y eliminación/archivo de partición con documento referenciado; nunca dejar manifest irrecuperable. |
| **16. Notificación aceptada sin respuesta.** Retry duplica efecto externo. | Simular proveedor que acepta y pierde respuesta, y crash justo después de llamar. Estado unknown; misma clave si el proveedor garantiza idempotencia, o conciliación explícita. Worker viejo que termina tarde aporta evidencia sin provocar un segundo envío. |
| **17. Inmutabilidad meramente nominal.** Cuenta de aplicación puede editar evidencia. | Intentar UPDATE/DELETE de originales/publicaciones/bytes emitidos con el rol de ejecución: debe fallar. Archivar cámara/usuario no elimina vínculos. Restaurar backup de PG y activos, verificar hashes y descargar revisión original y revisada. |
| **18. Snapshot gigantesco.** Mi manifest O(n) perjudica vacuum/pool. | Emitir periodo máximo candidato mientras entra live. Medir duración snapshot/conexión, WAL y número de inputs; si incumple objetivo, acotar runs y manifestar composición o introducir chunks, sin degradar a `MAX(id)` como falso snapshot. |
| **19. No llega nada y el detector nunca despierta.** Solo se recalcula al recibir. | Última lectura válida, después silencio y reinicio del evaluador antes de su caducidad. El deadline durable vencido produce unknown con el límite aprobado, sin otra lectura ni recuperación ficticia del episodio; el informe distingue el tiempo conocido del desconocido. |

### Riesgos residuales que las restricciones no eliminan

- El ledger especializado reduce piezas externas, pero implica código propio de planificación/fairness/fencing. Una implementación incompleta puede ser peor que una outbox sencilla bien probada. Mantener una sola acción reutilizada por worker y recuperación.
- Un único PG es autoridad y cuello compartido; pools no aíslan I/O, locks de DDL ni caída del proveedor. El spool local define autonomía, no la cola del framework.
- Revisión íntegra de lotes/mappings y manifiestos de inputs consumen espacio. Es un compromiso inicial de claridad/reproducibilidad, no autorización para copiar millones de lecturas cada vez que cambia un nombre.
- Perfiles de clocks y ausencia de identidad común pueden impedir una conclusión sanitaria exacta aun con base íntegra. La interfaz debe mostrar límites de evidencia.
- No se puede recomponer desde Recorder lo que nunca conservó. Una restauración del servidor a un punto anterior puede perder ACKs ya recibidos por el adaptador: si éste purgó todos los originales confirmados, no hay replay completo. Acordar ventana de conservación de recibos/spool confirmados, RPO y restauración; esa ventana no garantiza retención eterna.
- Un administrador con control de PG/almacenamiento puede alterar datos pese a restricciones del rol de app. Auditar permisos/operaciones y verificar copias externas; no prometer inmutabilidad absoluta ni firma jurídica por usar hashes.

## 15. Decisiones pendientes y recomendación final

### Reglas imprescindibles antes de cerrar invariantes sanitarios

1. División/simultaneidad, unidad/cantidad, selección de procedencia, mezcla, mermas y terminales. El esquema por porciones admite elección; no habilitar operaciones por herencia del sistema anterior.
2. Precisión de movimientos y tratamiento de fechas sin hora; relojes dudosos y reportes simultáneos; ubicación histórica del sensor confirmada/estimada/desconocida.
3. Precedencia entre exigencia de lote, cámara y consigna/manual; qué ocurre en conflictos. Fases automáticas/manuales/mixtas y su tiempo de inicio.
4. Cobertura temporal de una muestra, límites inclusivos, interpolación o mantenimiento, frescura/huecos; selección/combinación de sensores y discrepancias. Sin esto se conserva evidencia, pero no se calcula una duración sanitaria verdadera por decreto técnico.
5. Identidad y compatibilidad real del adaptador HA/Recorder: qué eventos conserva cada vía, cómo detectar épocas, qué hacer con duplicados candidatos y unidades tardías.
6. Autonomía offline, carga máxima/picos, latencia live, ritmo de recuperación, tamaño de informes y RPO/RTO. Son parámetros medibles acordados, no propiedades de «usar Rust».
7. Destinatarios/canales, política de persistencia/repetición/recuperación y avisos por hallazgo histórico; tratamiento de envíos unknown. No escoger transporte en esta revisión.
8. Emisión/validación/anulación/revisión de informes, responsables/ejecutores/verificación de actuaciones y política de conservación/archivo/rectificación. No se ha especificado régimen legal ni certificación.

### Qué adoptar primero y qué posponer

**Adoptar en el primer incremento:** identidad/épocas y originales completos; custodia atómica con ledger de lotes; reservas live y recuperación por etapas; versiones históricas de mapping/inventario/planes; recálculo recuperable con generations e inputs fijados; registros de actuaciones; emisiones con bytes/manifiestos retenidos; decisiones y estados de entrega explícitos. Sin estas piezas no se satisface la descripción sanitaria aunque el dashboard funcione.

**Condicionar al negocio:** división/mezcla avanzada, precedencia/consignas/propuestas, política de equivalencias no demostradas y validación formal. **Posponer por evidencia de carga:** particiones, COPY/staging especializado, compresión de manifests, agregados para gráficos, réplicas de lectura, broker/outbox genérico multi-consumidor, workflows de larga duración. No confundir posponer una optimización con posponer conservación histórica.

**Conclusión:** el cambio decisivo no es trasladar el antiguo JSON a PostgreSQL. Es fijar una frontera de custodia corta y demostrable, desacoplar la captura del trabajo derivado y conservar por separado originales, correcciones, cálculos, actuaciones y documentos emitidos. Recomiendo el ledger durable por lote frente a un job por lectura y frente a una outbox genérica sin consumidor externo concreto. La propuesta sigue siendo vulnerable a fuentes sin identidad, agotamiento finito, errores de implementación y restauraciones incoherentes; los escenarios anteriores son la condición para aceptar sus garantías, no un adorno posterior.
