# Revisor 4 — Integridad temporal, evidencia y reproducción de registros emitidos

## 1. Dictamen y alcance

**Recomiendo hechos originales inmutables, correcciones tipadas, calendarios versionados completos y cálculos/emisiones sellados con entradas y salidas identificadas.** Una tabla mutable de desviaciones, un `received_at <= corte`, un `plan_id` o un diario genérico `before/after` no resuelven por sí solos la descripción acordada. El coste adicional debe concentrarse en las fronteras de evidencia, no en una autoridad distribuida por lectura.

Decisiones técnicas respetadas: Laravel Rust **0.2.0**, PostgreSQL externo y empaquetado futuro en Docker; sin Alchemy ni elección de proveedor. Se verificaron `Cargo.lock:2154–2158` y `Cargo.toml:12–18`. Esta revisión propone un diseño, **no acredita implementación ni cumplimiento/certificación sanitaria**. No fija plazos de conservación. No se consultaron secretos ni producción; no se ejecutaron migraciones, pruebas que escriban, cambios de infraestructura ni Beads. El único archivo escrito es este informe.

Se leyeron primero `AGENTS.md`, la descripción, el plan, los criterios comunes y los tres informes completos de fase 1. Las conclusiones sobre el sistema anterior proceden de esos informes: no son nuevas verificaciones independientes del despliegue. Se cargaron las habilidades `writing-laravel-rust-apps` y `database-and-models` y se consultaron las guías instaladas antes de afirmar capacidades del framework.

### Decisiones que cuestionaría en una propuesta inicial simplificada

1. **`deviations(id, started_at, ended_at, status)` actualizable:** confunde resultado retrospectivo, episodio de alarma y expediente humano. Un recálculo puede cambiar la cardinalidad de episodios.
2. **Asignaciones con `starts_at/ends_at` que se editan:** conservan vigencia efectiva, pero no lo conocido antes de la edición; una asignación futura cancelada también debe seguir visible históricamente.
3. **Informe = consulta + fecha de corte:** no fija las versiones de movimientos, normalización, sensores, algoritmo ni los hechos que realmente estaban confirmados.
4. **Auditoría exclusivamente en JSON:** útil como envoltura, insuficiente para FK, consultas temporales y referencias exactas de cada límite, actuación y resultado.
5. **Un único plan aplicable:** la consigna confirmada de cámara y la exigencia teórica del lote pueden discrepar legítimamente. Deben poder compararse por separado sin decidir su precedencia por accidente.
6. **Inmutabilidad solo en modelos Rust:** las inserciones masivas omiten hooks; SQL y permisos deben respaldar la conservación.

## 2. Evidencias y sus consecuencias

Abreviaturas: **REQ** = `docs/research/requirements.es.md`; **R1**, **R2**, **R3** = informes `01-live-model-history.md`, `02-live-ingestion.md`, `03-live-sanitary-records.md` del mismo directorio. **F** = `/home/hugo/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/laravel-rust-0.2.0/docs/`.

| Evidencia leída | Consecuencia de diseño, sin convertir el antiguo en requisito |
|---|---|
| REQ:15–21,67–78: originales, dos tiempos, reportes repetidos distintos y correcciones trazadas | Identidad fuente separada del contenido; original literal conservado; corrección y atribución independientes. |
| R1:75–95,197–203: división por porciones, movimientos diarios a 23:59:59 y `asOf` sobre historia corregida | No imponer exclusividad por lote; distinguir fecha declarada, instante convencional e instante físico conocido; ofrecer dos ejes temporales. |
| R1:99–124,205–215: fase teórica, ideal agregado, confirmación y manual diferentes; mismo `automaticId` con distinto contexto | Fijar versiones de contexto completas, no solo IDs de consigna. No tratar manual como exención del requisito del lote. |
| R1:136–150,158–189: proyecciones reemplazables y protecciones SQL desiguales | Las filas de evidencia nuevas no serán proyecciones destructivas; las vistas actuales sí pueden ser reconstruibles. |
| R2:67–107,156–169: identidad por asociación; pérdida del literal no numérico; primera cámara retroactiva | Reporte independiente del mapping; literal y tiempo fuente exactos; asignación desconocida explícita. |
| R2:109–148,171–189: pausas, cursor Recorder no equivalente a cobertura y recursos compartidos | Persistir estados/cobertura por etapa; backfill por lotes y trabajo derivado durable. |
| R3:46–61: lecturas reales pero condiciones/reglas vacías en la observación efectuada | No inferir conformidad porque no haya alarmas, ni asumir reglas operativas ya aprobadas. |
| R3:95–110,166–187: detector live no es cálculo histórico, ni adjunto PDF es emisión | Crear resultados retrospectivos y emisiones como capacidades propias. Duración mala ≠ duración de expediente. |
| R3:124–135,147–164: registrador, ejecutor y responsable distintos; entrega incierta | Actuaciones estructuradas corregibles; contenido de avisos y resultados de intentos congelados. |

La referencia de autoridad sigue siendo REQ:84–94. El diseño no hereda Salado obligatorio, cantidades enteras, intersección de planes, reglas de siete días, límite live de 30 segundos, cierre diario ni precedencia manual del antiguo.

## 3. Contrato temporal propuesto

### 3.1 Cinco conceptos que no deben compartir una columna

- **Tiempo observado/efectivo:** cuándo mide el sensor o cuándo se afirma que ocurrió un movimiento, fase o actuación.
- **Tiempo de recepción:** cuándo una petición llegó al servicio; se conserva aunque contenga mediciones antiguas.
- **Tiempo de registro:** cuándo el servidor registró la afirmación/corrección en su transacción; no se acepta del cliente como autoridad de auditoría.
- **Revisión de conocimiento `K`:** prefijo confirmado de cambios de un centro, explicado abajo. Permite reconstrucción estable aunque el reloj se corrija.
- **Tiempo de emisión:** cuándo se publicó un documento con sus entradas y resultado congelados. No implica que sus datos estuvieran completos.

Tipos: instantes `timestamptz(6)`; fechas civiles `date`; zona IANA `text` separada. PostgreSQL no conserva en `timestamptz` el nombre original de zona. Se guardan también literal del timestamp fuente, precisión y secuencia fuente si existe. El ID no se deduce de la precisión del reloj. Valores normalizados `numeric`, con escala/intervalo admitidos por contrato de magnitud; no se redondean silenciosamente antes de evaluar límites.

Intervalos efectivos **`[inicio, fin)`**, fin nulo = sin final conocido. Lectura exactamente a la salida no pertenece a la estancia anterior. Una lectura puntual no representa por sí sola un intervalo de cumplimiento: su soporte temporal depende de una política versionada. Un movimiento simultáneo puede tener orden causal declarado, pero ordenar UUID no demuestra orden físico. Si ese orden afecta a exposición y no se conoce, se muestra incertidumbre.

Una fecha diaria heredada se conserva como `declared_date`, `timezone`, `time_basis=legacy_day_end`, límites de incertidumbre y, si se importa, `legacy_nominal_at`. El instante nominal antiguo es evidencia de su cálculo, **no precisión física recuperada**. Una consulta compatible con el antiguo y una exposición con hora física tienen etiquetas distintas. Cambiar la zona actual de una ficha no reinterpreta automáticamente todos los instantes antiguos; hacerlo exige una corrección explícita de la historia dependiente.

### 3.2 Corte estable: no usar `MAX(id)` ni reloj como orden de commit

Propuesta inicial deliberadamente conservadora: `knowledge_heads(site_id, last_k)` es una fila por centro. Cada transacción que publica datos de negocio toma su bloqueo, asigna `last_k+1`, escribe `change_sets` y sus filas, actualiza el contador y confirma todo junto. El bloqueo se mantiene hasta commit. **No es una secuencia PostgreSQL:** reservar `nextval()` no asegura orden de confirmación ni continuidad visible. Todos los escritores de evidencia deben seguir este protocolo.

Así, leer un `K` confirmado del primario permite consultar después `change_sets.k <= K` sin que mañana aparezca una transacción rezagada con `k` menor. El contador se incrementa por lote/transacción, no por lectura. Decodificación, cálculos, PDF y red ocurren fuera del bloqueo; publicación corta, con tamaño de lote acotado. Se adquiere primero el bloqueo del centro y después los de dominio en orden fijo, con comprobación de revisión esperada. No debe mantenerse mientras se reconstruye un lote grande: se prepara contra un `K` y se valida su vigencia al publicar.

**Compromiso real:** esto serializa la publicación de negocio de un centro y puede limitar la ingesta. Es una elección para simplificar una primera garantía auditable, pendiente de medir, no una arquitectura óptima demostrada. Si el coste es excesivo, sustituir por cortes vectoriales por flujo y manifiestos capturados en una instantánea MVCC consistente; esa alternativa exige demostrar cierre de dependencias entre flujos. No reemplazarlo por un `bigserial` manteniendo la misma promesa.

`recorded_at` sigue siendo útil para personas, pero se fija antes de commit y no acredita su instante exacto. Consultar «registrado antes de las 12:00» tiene esa convención; consultar **«lo conocido al emitir R» utiliza `K`/manifiesto de R**. Para una fecha arbitraria sin checkpoint no se promete reconstruir el microsegundo real en que un commit fue visible. Si se exige esa propiedad, debe diseñarse captura específica de checkpoints/orden de publicación, no falsificar un `committed_at=now()`.

### 3.3 Versiones completas pequeñas; filas originales grandes

Para mappings, historia de lote y calendarios de planes/consignas propongo **cabecera de versión + conjunto completo de filas**. Toda versión tiene propietario, predecesora, cambio, motivo y sello. Corregir, cerrar, cancelar una asignación futura o dividir un intervalo publica una nueva versión completa; la anterior no cambia. Evita actualizar `system_to` y aplicar exclusiones entre filas históricas que son incompatibles solo porque representan conocimientos distintos.

Ejemplo: mapping v1 «A desde enero sin fin»; v2 «A hasta marzo, B desde marzo»; v3 corrige el traslado a febrero. Seleccionar v1 a su `K` sigue mostrando A; seleccionar v3 y una lectura de febrero la asigna a B. No se borra ni duplica la lectura. Los huecos en un calendario significan **desconocido/no declarado**, nunca asignación retroactiva automática a la cámara actual.

Para millones de lecturas se conservan originales y revisiones puntuales; no se copia todo el histórico en cada cambio. Para entradas de informes se enumeran versiones de lectura y configuraciones seleccionadas y se guarda un paquete de entrada canónico. El JSON del paquete tiene esquema/versionado y se apoya en FK tipadas: no es un diario arbitrario como única evidencia.

## 4. Esquema completo propuesto

### Convenciones y entregas

- `id uuid PK` salvo claves compuestas indicadas; `→ tabla` significa FK; `?` nullable. Todas las FK de evidencia son `ON DELETE RESTRICT`, sin cascadas destructivas. Índices B-tree en FK de consulta/búsqueda inversa; índices adicionales se indican.
- `C` significa `change_id uuid → change_sets`, obligatorio en toda afirmación/versionado aceptado. El cambio aporta actor, motivo, registro y `K`. `V` significa además `number bigint`, `previous_id uuid?` a la misma familia y propietario, `sealed_at timestamptz?`; `UNIQUE(owner,number)`, `UNIQUE(previous_id)` no nulo para impedir bifurcación accidental. Un cambio no puede publicar dos versiones del mismo propietario/familia. El sello solo es nulo durante la construcción: un constraint trigger diferido impide confirmar una versión publicada sin sellar. La única transición técnica permitida es sellar una vez en esa transacción; después se prohíbe modificarla.
- Los hijos de un conjunto sellado son inmutables incluso frente a **inserciones posteriores**; proteger solo UPDATE/DELETE del padre no basta. Se insertan y sellan en una única transacción; triggers comprueban que no se amplíe luego. Los números/tiempos no son permisos para editar.
- Los estados son `text` con CHECK del vocabulario, no un permiso para interpretar valores desconocidos como normales. UUID es identidad, no orden.
- **I1:** originales, temporalidad y planes; **I2:** primer circuito sanitario completo — cálculo, actuaciones, emisiones y revisiones; **I3:** avisos automáticos y gestión operativa ampliada; **O:** opción dependiente del negocio/escala. No presentar I1 aislado como aplicación sanitaria terminada.

### 4.1 Identidad, responsabilidad y revisiones

| Tabla / incremento | Columnas principales y propósito | Restricciones/índices particulares |
|---|---|---|
| `sites` — I1 | `id`, `name text`, `timezone text`; unidad de corte de conocimiento, inicialmente puede haber una | No presupone múltiples centros operativos. |
| `actors` — I1 | `id`, `kind text` (`person`, `integration`, `system`), `user_id?` FK al usuario autenticable, `display_name text`, `retired_at timestamptz?` | Actor histórico estable, distinto de credenciales. Retirar acceso no borra el actor. |
| `knowledge_heads` — I1 | `site_id PK/FK`, `last_k bigint` | CHECK `last_k>=0`; única fila bloqueada por publicación de ese centro. |
| `change_sets` — I1 | `id`, `site_id`, `k bigint`, `recorded_at`, `actor_id`, `actor_label text`, `reason text`, `kind text`, `command_key text`, `request_digest bytea`, `caused_by_change_id?`, `publication_xid xid8` | UNIQUE `(site_id,k)`, `(site_id,command_key)`; digest de 32 bytes; motivo obligatorio en correcciones. Inserción inmutable; identificador de transacción PostgreSQL fijado por DB, no cliente, para impedir añadir evidencia a un cambio ya confirmado. |
| `chambers` — I1 | `id`, `site_id`, `code text`, `created_change_id` | Identidad de ubicación; nombre/tipo/archivo no se confunden con ID. UNIQUE `(site_id,code)` solo como propuesta para código técnico nuevo, no código de lote antiguo. |
| `chamber_versions` — I1 | `id`, `chamber_id`, V+C, `name text`, `kind text`, `archived bool` | Archivo es retirada operativa; las referencias e historia siguen accesibles. |
| `sensors` — I1 | `id`, `site_id`, `technical_key text`, `magnitude text`, `retired_at?` | No incluye «cámara actual» como autoridad histórica. Cambiar magnitud incompatible crea otra identidad. Nombre visible congelado en paquetes. |
| `source_instances` — I1 | `id`, `site_id`, `kind text`, `installation_key text`, `incarnation text`, C | UNIQUE `(installation_key,incarnation)`; reinicio que reutiliza IDs necesita nueva encarnación, no rotación por cada token. |
| `source_streams` — I1 | `id`, `source_instance_id`, `entity_key text`, `sensor_id`, C | UNIQUE `(source_instance_id,entity_key)`; cambio real de sensor bajo mismo entity requiere nuevo flujo/encarnación. |

Las tablas de autenticación/sesiones y colas del starter no se redefinen aquí; son infraestructura del framework, no archivo sanitario (`F/migrations.md:72–90`). Identidades visibles en hechos/emisiones se congelan; corregir el nombre actual no cambia «quién figuraba» en un documento. La política sobre datos personales/retirada de usuarios queda pendiente y no habilita cascadas sobre evidencia.

### 4.2 Ingesta y atribución de sensores

| Tabla / incremento | Columnas principales y propósito | Restricciones/índices particulares |
|---|---|---|
| `ingest_submissions` — I1 | `id`, `source_instance_id`, `batch_key text`, `received_at`, `payload bytea`, `payload_hash bytea`, `format_version text`, `transport_mode text`, C | Conserva intentos con contenido diferente, incluidos conflictos; UNIQUE `(source_instance_id,batch_key,payload_hash)` para no duplicar el mismo contenido reenviado. No guardar secretos/cabeceras de autenticación. |
| `ingest_receipts` — I1 | `id`, `source_instance_id`, `batch_key`, `submission_id`, `outcome text`, `response jsonb`, C | UNIQUE `(source_instance_id,batch_key)`; recibo del contenido original aceptado o rechazado, retornable tras ACK perdido. Contradicción posterior se registra aparte, no se sustituye el recibo. |
| `source_reports` — I1 | `id`, `stream_id`, `source_event_key text`, `observed_at timestamptz?`, `source_time_literal text`, `source_order text?`, `precision text`, `raw_state text`, `raw_value text?`, `raw_unit text?`, `raw_payload bytea`, `received_at`, `persisted_at`, C | UNIQUE `(stream_id,source_event_key)`; índice `(stream_id,observed_at,id)`. Sin unicidad por valor/tiempo. Tiempo ilegible admite NULL y calidad explícita. No contiene cámara como identidad. |
| `submission_reports` — I1 | `submission_id`, `position integer`, `report_id?`, `outcome text`, `conflict_id?` | PK `(submission_id,position)`; FK a original si compatible, a conflicto si contradictorio. Conserva procedencia live/history de cada llegada. |
| `ingest_conflicts` — I1 | `id`, `submission_id`, `position`, `existing_report_id?`, `existing_receipt_id?`, `kind text`, `detail text`, C | El payload contradictorio está en la submission; no hace upsert del original. Índices de pendientes por fecha/tipo mediante vista de resoluciones. |
| `conflict_resolutions` — I1 | `id`, `conflict_id`, `decision text`, `report_revision_id?`, `previous_resolution_id?`, C | Aceptar/rechazar/enlazar explícitamente, con motivo y actor; historial append-only. Una corrección no inventa otro reporte físico. |
| `report_revisions` — I1 | `id`, `report_id`, V+C, `value numeric?`, `unit text?`, `quality text`, `effective_observed_at?`, `normalizer_build_id`, `excluded bool`, `explanation text` | UNIQUE `(report_id,number)`; estado válido exige valor finito/unidad y tiempo utilizable. Estados `unknown/unavailable/invalid/conflict` conservan significado; el original no desaparece. |
| `report_equivalences` — I1, uso excepcional | `id`, `left_report_id`, `right_report_id`, `decision text`, `previous_id?`, C | Sin auto-fusión por hash/valor/hora; identidad compartida demostrada o decisión motivada. Pares ordenados, distintos y mismo dominio físico; una versión posterior puede revocar. |
| `sensor_mapping_versions` — I1 | `id`, `sensor_id`, V+C | Versión completa de localización conocida del sensor. Índice `(sensor_id,change_id)`. |
| `sensor_mapping_entries` — I1 | `id`, `mapping_version_id`, `chamber_id?`, `valid_from`, `valid_to?`, `location_quality text`, `evidence text`, `slot text?` | CHECK intervalo no vacío; exclusión GiST por `(mapping_version_id =, periodo &&)` si un sensor mide una sola ubicación. NULL cámara significa ubicación desconocida. |
| `capture_events` — I1 | `id`, `stream_id`, `effective_at`, `kind text`, `source_sequence text?`, `details jsonb`, C | Hechos de pausa/reinicio/error/heartbeat; índices `(stream_id,effective_at,id)`. Distingue evento declarado por adaptador de observación del servidor. |
| `recovery_checkpoints` — I1 | `id`, `stream_id`, `stage text`, `from_at`, `until_at`, `cursor_payload jsonb`, `coverage_claim text`, `source_revision text?`, C | Append-only; índices `(stream_id,stage,until_at)`. Etapas: consultado, persistido adaptador, confirmado servidor, calculado. «Consultado vacío» ≠ mediciones completas. |

Cada FK entre centro/flujo/sensor debe comprobar pertenencia al mismo centro mediante claves compuestas o trigger de consistencia. No se dejan como pares `subject_type/subject_id` sin FK. La exclusión de ranura entre sensores diferentes, si el usuario la exige, necesita validar **el conjunto vigente de mappings** bajo el bloqueo de publicación; una exclusión por versión de un solo sensor no cubre esa regla cruzada.

Para directo e histórico se exige al adaptador identidad estable común cuando la fuente la ofrece. Sin ella se preservan ambas observaciones y se informa posible equivalencia; no es posible demostrar simultáneamente multiplicidad perfecta y deduplicación perfecta usando solo valor+timestamp. Las equivalencias seleccionadas forman parte del manifiesto del cálculo. Un conflicto recién detectado puede marcar una entrada como disputada mediante nueva revisión; no cambia retroactivamente la calidad que vio un informe anterior.

### 4.3 Lotes, movimientos y porciones

| Tabla / incremento | Columnas principales y propósito | Restricciones/índices particulares |
|---|---|---|
| `lots` — I1 | `id`, `site_id`, `created_change_id` | Identidad estable independiente del código visible. |
| `lot_versions` — I1 | `id`, `lot_id`, V+C, `code text`, `quantity numeric`, `quantity_unit text`, `started_on date?`, `started_at?`, `timezone text`, `archived bool`, `reconstruction_build_id` | Cantidad positiva y finita; índice de búsqueda por código, sin unicidad heredada supuesta. Cada versión contiene ficha y recorrido completo coherente. |
| `movement_rows` — I1 | `id`, `lot_version_id`, `operation_key uuid`, `kind text`, `state text`, `effective_at?`, `declared_date?`, `timezone`, `time_basis`, `earliest_at?`, `latest_at?`, `legacy_nominal_at?`, `causal_order bigint?`, `original_change_id`, `last_change_id` | UNIQUE `(lot_version_id,operation_key)`; anulados siguen presentes. CHECK coherencia de precisión/ventana; fecha exacta solo cuando declarada o acreditada. |
| `portion_rows` — I1 raíz; división O | `id`, `lot_version_id`, `portion_key uuid`, `quantity numeric`, `unit`, `origin_quality text`, `created_by_movement_id?`, `consumed_by_movement_id?` | UNIQUE `(lot_version_id,portion_key)`; FK compuestas para mismo lote/versión. Una porción no puede consumirse dos veces. |
| `movement_flows` — I1 básico; división O | `id`, `movement_row_id`, `from_portion_id?`, `to_portion_id?`, `from_chamber_id?`, `to_chamber_id?`, `quantity numeric`, `unit` | Positiva; origen/destino fuera del seguimiento solo con tipo explícito de entrada/salida. Comprobaciones de conservación y DAG descritas abajo. |
| `stay_rows` — I1 | `id`, `lot_version_id`, `portion_id`, `chamber_id`, `valid_from`, `valid_to?`, `entry_movement_id`, `exit_movement_id?`, `time_quality text` | Proyección **sellada por versión**, no fuente editable; exclusión `(lot_version_id =, portion_id =, periodo &&)` para ubicación física única de cada porción. Índices `(chamber_id,valid_from)`, `(lot_version_id,portion_id)`. |

Una versión de lote es una instantánea relacional pequeña de ficha, operaciones, procedencias y estancias derivadas, con versión del reconstructor. El cambio que corrige zona, cantidad o movimiento identifica las filas/operaciones afectadas por comparación de versiones y `last_change_id`; no requiere encontrar el efecto escondido en un evento de otro recurso. Se distingue autor original de autor de la corrección.

**División pendiente:** una porción raíz permite empezar con lotes enteros, pero no instalar una exclusión «un lote, una cámara» mientras REQ:29 no esté resuelto. La UI de división solo se habilitaría tras decidir unidades, mermas, procedencia y mezcla. Si se aprueba, dividir consume una porción y crea hijas con suma de cantidades; un traslado parcial crea también el remanente. Reunir no borra procedencias. Mezclar requiere una operación explícita y calidad de origen, nunca FIFO implícito. Mezcla entre lotes requeriría ampliar la genealogía; no está incluida como regla aceptada.

Conservación por operación, ausencia de ciclos, saldo no negativo en **todos los instantes**, coherencia de unidades y dependencia de operaciones posteriores son validaciones del replay completo bajo revisión esperada, reforzables mediante constraint triggers. No se anuncian como un simple CHECK SQL por fila. Una corrección retroactiva imposible se rechaza con explicación; si su verdad física exige corregir también descendientes, se presenta una corrección conjunta coherente, no se inventa inventario negativo.

### 4.4 Definiciones, asignaciones, fases y consigna efectiva

| Tabla / incremento | Columnas principales y propósito | Restricciones/índices particulares |
|---|---|---|
| `plans` — I1 | `id`, `site_id`, `catalogue_key text`, `retired_at?` | Catálogo estable; publicación nueva no reasigna lotes automáticamente. |
| `plan_versions` — I1 | `id`, `plan_id`, V+C, `title text`, `base_version_id?`, `calendar_basis text`, `phase_mode text`, `definition_schema integer`, `phase_policy jsonb` | Solo versiones publicadas/selladas constituyen autoridad. Borrador editable separado de ellas si hace falta UI. Adaptación privada puede ser nueva versión basada en otra, sin motor paralelo. |
| `plan_phases` — I1 | `id`, `plan_version_id`, `phase_key text`, `ordinal integer`, `name text`, `start_offset numeric?`, `duration numeric?`, `time_unit text?` | UNIQUE `(plan_version_id,phase_key)` y ordinal; offsets no implican por sí solos avance automático aprobado. |
| `phase_limits` — I1 | `id`, `phase_id`, `magnitude text`, `minimum numeric?`, `maximum numeric?`, `unit text`, `lower_inclusive bool`, `upper_inclusive bool`, `chamber_id?` | Rango ordenado si ambos existen; `no_requirement` se declara expresamente en política, no se confunde NULL con plan desconocido. Evitar duplicados de magnitud/ámbito con índices parciales. |
| `plan_schedule_versions` — I1 | `id`, `lot_id?`, `chamber_id?`, V+C | CHECK exactamente un propietario; unicidad de versión/predecesora por ese propietario. Asignaciones completas, incluidas futuras y canceladas en versiones anteriores. |
| `plan_schedule_entries` — I1 | `id`, `schedule_version_id`, `valid_from`, `valid_to?`, `plan_version_id?`, `role text`, `assignment_state text` | Exclusión por `(schedule_version_id,role,periodo)` si rol único; NULL plan requiere razón explícita. No exclusión entre plan de lote y cámara: son sujetos distintos. |
| `phase_execution_entries` — I1 | `id`, `schedule_version_id`, `assignment_entry_id`, `phase_id`, `valid_from`, `valid_to?`, `mode text`, `confirmed_by_actor_id?`, `confirmed_at?`, `decision_basis jsonb` | FK fase a la versión asignada; intervalo contenido en asignación. Exclusión por asignación para fases efectivas incompatibles. Automática identifica regla/algoritmo; manual identifica confirmación. |
| `setpoint_schedule_versions` — I1 si hay consignas | `id`, `chamber_id`, V+C | Historia completa de consignas operativas, separada del catálogo/asignación de requisitos. |
| `setpoint_entries` — I1 si hay consignas | `id`, `schedule_version_id`, `valid_from`, `valid_to?`, `origin text`, `confirmed_by_actor_id?`, `confirmed_at?`, `proposal_id?`, `context_snapshot jsonb` | Exclusión por versión e intervalo de consigna efectiva. Confirmar un objetivo no prueba aplicación física del controlador. |
| `setpoint_limits` — I1 si hay consignas | `id`, `setpoint_entry_id`, `magnitude`, `minimum?`, `maximum?`, `unit`, `lower_inclusive`, `upper_inclusive` | UNIQUE `(setpoint_entry_id,magnitude)`; límites válidos. |
| `setpoint_proposals` — O | `id`, `chamber_id`, `input_k bigint`, `algorithm_build_id`, `proposal_snapshot jsonb`, `expires_at?`, C | Propuesta inmutable; vencimiento no implica aplicación. |
| `setpoint_decisions` — O | `id`, `proposal_id`, `kind text`, `resulting_schedule_version_id?`, C | Confirmación/rechazo/cancelación trazados. Política de aprobación todavía pendiente. |

Si una aplicación futura calcula fases automáticas sin persistir cada transición, debe congelar calendario, fecha base, zona, versión de base de zonas horarias, algoritmo y tramos resueltos en el cálculo. Para el primer circuito recomiendo persistir el calendario resuelto utilizado. Cambios futuros/cancelaciones generan nueva versión completa. Un `previous_id` lineal no pretende afirmar que la nueva asignación solo sustituya un intervalo: la nueva versión puede retirar, dividir o reubicar varios tramos a la vez.

**No se elige precedencia.** El motor admite bases de evaluación diferenciadas: `lot_requirement`, `chamber_requirement`, `confirmed_setpoint`. Ideal propuesto y consigna manual se identifican como contexto distinto. Una lectura de 7 °C, exigencia de lote 8–12 y consigna confirmada 2–6 produce dos comparaciones distintas; no se esconde una bajo un campo genérico «correcto». La interfaz y política final deben decidir qué preguntas se presentan y cuál activa avisos.

### 4.5 Cálculos, entradas inmutables, segmentos y desviaciones

| Tabla / incremento | Columnas principales y propósito | Restricciones/índices particulares |
|---|---|---|
| `algorithm_builds` — I1 para normalización/replay; I2 evaluación | `id`, `purpose text`, `version text`, `source_digest bytea`, `binary_digest bytea?`, `artifact_id?`, `input_schema integer`, `output_schema integer`, `runtime_manifest jsonb`, C | UNIQUE `(purpose,version,source_digest)`; guardar artefacto cuando se promete volver a ejecutar. Versión humana sola es insuficiente. |
| `evaluation_policy_versions` — I2 | `id`, `site_id`, V+C, `policy_key text`, `coverage_method text`, `max_support_us bigint?`, `sensor_selection text`, `boundary_policy text`, `tie_policy text`, `config jsonb` | Configuración validada/sellada. Sin política aprobada no se emite conclusión de conformidad; puede emitirse historial descriptivo con carencias. |
| `calculation_scopes` — I2 | `id`, `chamber_id?`, `lot_id?`, `period_from`, `period_to`, `evaluation_basis text` | XOR propietario; periodo finito no vacío. Porción se acota en entradas/resultado con identidad de su versión. |
| `calculation_runs` — I2 | `id`, `scope_id`, `knowledge_k bigint`, `algorithm_build_id`, `policy_version_id`, `cause_change_id?`, `input_package_id`, `input_hash bytea`, `parent_run_id?`, `started_at`, C | UNIQUE `(scope_id,knowledge_k,algorithm_build_id,policy_version_id,input_hash)`; padre indica comparación solicitada, no identidad de episodios. |
| `run_inputs` — I2 | `run_id`, `ordinal bigint`, exactamente una FK a `report_revision`, `lot_version`, `mapping_version`, `plan_schedule_version`, `setpoint_schedule_version`, `equivalence`, `capture_event` o `recovery_checkpoint`; `role text`, `content_hash bytea` | PK `(run_id,ordinal)`; CHECK exactamente una referencia; índices inversos por FK. Cada FK implica sus hijos sellados/planes; paquete enumera transitivamente sus IDs/hashes. Incluye datos rechazados por el evaluador y motivos. |
| `run_input_seals` — I2 | `run_id PK/FK`, `input_count bigint`, `input_hash bytea`, `sealed_at`, C | Sello único de entradas, anterior al cálculo; debe coincidir con paquete/hash del run. Prohíbe añadir, retirar o sustituir entradas mientras se calcula. Distinto del sello posterior de resultados. |
| `evaluation_segments` — I2 | `id`, `run_id`, `chamber_id`, `stay_row_id?`, `magnitude`, `from_at`, `to_at`, `classification text`, `reason text?`, `value_min numeric?`, `value_max numeric?`, `lower_limit?`, `upper_limit?`, `unit`, `phase_limit_id?`, `setpoint_limit_id?` | Tramos atómicos, no solapados por serie de evaluación; clasificación distingue conforme, fuera, desconocido y sin requisito. CHECK longitud positiva; referencias al límite concreto o motivo de ausencia. |
| `segment_inputs` — I2 | `run_id`, `segment_id`, `run_input_ordinal`, `role text` | PK `(segment_id,run_input_ordinal,role)`; FK `(run_id,run_input_ordinal)` a entradas y `(run_id,segment_id)` a segmentos. Documenta qué muestras/mapping/estancia sustentan cada tramo, incluyendo muestra anterior al inicio. |
| `deviation_results` — I2 | `id`, `run_id`, `magnitude`, `direction text`, `from_at`, `to_at`, `end_kind text`, `known_bad_us bigint`, `unknown_us bigint`, `observed_min numeric?`, `observed_max numeric?` | ID nuevo por resultado/run; `end_kind` distingue recuperación, cambio de contexto y censura por fin de informe. Duraciones >=0, nunca inferidas de estado de incidencia. |
| `deviation_segments` — I2 | `deviation_id`, `segment_id` | PK compuesta; mismo run y magnitud mediante FK compuestas/trigger. Lotes/porciones afectados se obtienen de las estancias precisas de los segmentos, no de ocupantes actuales. |
| `run_seals` — I2 | `run_id PK/FK`, `output_package_id`, `output_hash bytea`, `segment_count bigint`, `deviation_count bigint`, `completed_at`, C | Sello único e inmutable; prohíbe posteriores inserciones/modificaciones de entradas y resultados. Error/intento no es run completo. |
| `result_correspondences` — I2 | `id`, `old_result_id`, `new_result_id`, `relation text`, `method_build_id?`, `confidence text`, C | Relación muchos-a-muchos: solapa, candidato a continuidad, división, fusión. No equipara identidad física con solapamiento temporal. |

El paquete de entrada incorpora **todo lo necesario para repetir** la selección/evaluación: originales y revisiones escogidas, incluso observaciones inválidas o excluidas; look-back/look-ahead requerido por la política; ausencias y cobertura declarada; unidades; orden de empates; equivalencias; estancias/porciones; mappings; asignaciones/fases/consignas; configuración y algoritmo. No basta guardar únicamente las lecturas que causaron desviaciones. Se conserva el conjunto completo de resultados —incluidos conformidad, desconocido y ausencia de requisito— y un paquete canónico de salida.

La construcción asíncrona de un run es la excepción explícita al conjunto publicado en una sola transacción: cabecera/entradas se publican con `run_input_seals`; los resultados se publican después con `run_seals`. Los hijos de salida heredan el cambio del **sello de salida**, no el cambio antiguo de la cabecera. Los triggers diferidos verifican esa transacción de publicación y que cada FK de entrada pertenezca al corte K. Un staging grande usa tablas técnicas sin autoridad sanitaria y se publica bajo estos sellos; no obtiene permiso de añadir evidencia bajo un K antiguo.

`evaluation_segments` debe segmentar en todas las fronteras que cambian interpretación: lectura/caducidad, entrada/salida, fase, límite, mapping, pérdida de cobertura e inicio/fin de informe. Las duraciones se guardan como microsegundos enteros; resúmenes separados por magnitud, porción y base de evaluación. **No sumar exposición de porciones simultáneas como duración calendario del lote**, ni deducir masa afectada sin procedencia/cantidades acreditadas. Los extremos son extremos de valores observados, no máximos físicos garantizados durante silencios.

La identidad de serie se materializa con los campos de sujeto/porción, magnitud y base; la clave/exclusión no debe usar una nullable sin normalizar que permita duplicados. Para tramos desconocidos sin estancia puede existir serie de cámara, pero no inventar exposición de lote.

### 4.6 Incidencias, actuaciones, avisos y emisiones

| Tabla / incremento | Columnas principales y propósito | Restricciones/índices particulares |
|---|---|---|
| `incidents` — I2 | `id`, `site_id`, `created_change_id` | Identidad humana estable, independiente de episodios recalculados. |
| `incident_versions` — I2 | `id`, `incident_id`, V+C, `title text`, `state text`, `responsible_actor_id?`, `resolution text?`, `effective_at` | Resolver exige motivo; reabrir añade versión. No altera mediciones ni resultados. |
| `incident_links` — I2 | `id`, `incident_id`, `deviation_result_id?`, `chamber_id?`, `lot_id?`, `operation text`, `previous_link_id?`, C | CHECK una referencia objetivo; vincular/desvincular crea hechos, no borra relación histórica. Resultados antiguos siguen referenciables tras split/merge. |
| `actions` — I2 | `id`, `incident_id?`, `chamber_id?`, `lot_id?`, `created_change_id` | Actuación/observación puede existir sin desviación detectada; requiere algún ámbito válido. |
| `action_versions` — I2 | `id`, `action_id`, V+C, `kind text`, `description text`, `effective_at?`, `due_at?`, `executed_by_actor_id?`, `responsible_actor_id?`, `state text`, `result text?`, `verified_by_actor_id?`, `verified_at?` | Registrador en C, ejecutor y responsable separados. Rectificar una acción completada conserva la anterior. Verificación opcional hasta acordar procedimiento. |
| `notification_rule_versions` — I3 | `id`, `site_id`, V+C, `rule_key text`, `trigger_kind`, `evaluation_basis`, `policy jsonb`, `template text`, `destinations jsonb` | Destinos/configuración sin secretos; persistencia, repetición y recuperación no cambian definición de desviación. |
| `notification_intents` — I3 | `id`, `rule_version_id`, `incident_id?`, `deviation_result_id?`, `trigger_key text`, `rendered_content jsonb`, `created_at`, C | UNIQUE `(rule_version_id,trigger_key)`; contenido inmutable. Trigger estable de decisión operativa, no hash de límites de episodio retrospectivo. |
| `notification_deliveries` — I3 | `id`, `intent_id`, `destination_key text`, `destination_snapshot jsonb`, `channel text`, `scheduled_at`, `repeat_index integer`, `provider_idempotency_key text?`, C | UNIQUE `(intent_id,channel,destination_key,repeat_index)`. Servicio HA no acredita destinatario humano final si no se conoce. |
| `delivery_events` — I3 | `id`, `delivery_id`, `attempt_no integer`, `kind text`, `occurred_at`, `provider_message_id?`, `provider_code?`, `receipt_payload jsonb?`, `reconciliation_origin text?`, C | Append-only; iniciado, aceptado, fallido, incierto, entregado/acusado solo con evidencia. Una vista actual es reconstruible. Un worker reclama ejecución en tabla operativa, no borrando eventos. |
| `sanitary_documents` — I2 | `id`, `site_id`, `document_key text`, `scope_id`, `created_change_id` | Identidad documental; UNIQUE `(site_id,document_key)` si se adopta numeración. No se requiere numeración legal inventada. |
| `document_revisions` — I2 | `id`, `document_id`, `revision_no integer`, `previous_revision_id?`, `relation text`, `run_id`, `presentation_package_id`, `template_build_id`, `renderer_build_id`, `locale text`, `timezone text`, `issued_by_actor_id`, `validated_by_actor_id?`, `issued_at`, `artifact_id`, `sealed_at?`, C | UNIQUE `(document_id,revision_no)` y predecesora lineal si política de revisión única; FK al run sellado. Mismo protocolo de sello de V para documento/evidencias; ninguna emisión confirmada sin sello. La revisión previa y sus bytes permanecen. |
| `document_evidence` — I2 | `document_revision_id`, `ordinal integer`, una FK a `action_version`, `incident_version`, `notification_intent`, `delivery_event` o `artifact` | PK compuesta, CHECK una referencia; fija qué actuaciones/avisos figuraban, no «estado actual de la incidencia». El paquete de presentación congela también nombres y textos. |
| `document_status_events` — I2 | `id`, `document_revision_id`, `kind text`, `related_revision_id?`, `effective_at`, C | Sustituido, complementado, anulado, revisión requerida. No UPDATE destructivo de una emisión ni eliminación de archivo. |
| `evidence_artifacts` — I2 | `id`, `media_type text`, `size_bytes bigint`, `sha256 bytea`, `storage_kind text`, `content bytea?`, `object_key text?`, `object_version text?`, `created_at`, C | Exactamente bytes PG o localizador externo versionado; tamaño >=0 y digest 32 bytes. Clave de objeto inmutable y no reutilizable. Incluye PDF, paquetes canónicos, adjuntos y ejecutables archivados si se decide. |
| `action_attachments` — I2 | `action_version_id`, `artifact_id`, `caption text` | PK compuesta; adjunto ligado a versión exacta. Retirar de versión posterior no borra archivo referenciado. |
| `artifact_verification_events` — I2 | `id`, `artifact_id`, `checked_at`, `result text`, `detail text`, C | Distingue hash correcto, objeto ausente/corrupto y restauración; hash sin bytes no permite recuperarlos. |
| `work_items` — I1 | `id`, `site_id`, `cause_change_id`, `kind text`, `payload jsonb`, `dedupe_key text`, `state text`, `available_at`, `lease_until?`, `lease_token uuid?`, `attempts integer`, `last_error text?` | UNIQUE `dedupe_key`; índice parcial de pendientes por disponibilidad. Outbox/trabajo durable, estado técnico mutable; no es la autoridad de evidencia sanitaria. |

Para el primer incremento de emisión recomiendo **bytes de documentos y paquetes pequeños en PostgreSQL**: permite publicación y archivo en la misma transacción y una restauración conjunta más simple. No guardar cada lectura duplicada como PDF ni mantener blobs ilimitados sin medir. Cuando el volumen justifique objetos externos, cargar bajo clave inmutable, verificar tamaño/hash/versión y solo después publicar FK; un crash puede dejar un objeto huérfano, nunca una emisión considerada completa con objeto aún pendiente. La conservación de objetos vinculados debe distinguirse del ciclo de limpieza de cargas provisionales.

Una emisión requiere run y paquetes sellados, artefacto disponible y emisor identificado. Validación humana, firma, número correlativo y envío externo son **decisiones pendientes**, no requisitos implícitos. Los archivos externos deben tener copia recuperable; ni Object Lock ni un hash se presentan como certificación. Conservar permanentemente el histórico funcional no autoriza a inventar una fecha de purga por defecto.

### 4.7 Relaciones principales

```mermaid
erDiagram
    SITES ||--|| KNOWLEDGE_HEADS : ordena
    SITES ||--o{ CHANGE_SETS : publica
    ACTORS ||--o{ CHANGE_SETS : registra
    SOURCE_INSTANCES ||--o{ SOURCE_STREAMS : contiene
    SOURCE_STREAMS ||--o{ SOURCE_REPORTS : identifica
    SOURCE_REPORTS ||--|{ REPORT_REVISIONS : interpreta
    SENSORS ||--o{ SOURCE_STREAMS : mide
    SENSORS ||--o{ SENSOR_MAPPING_VERSIONS : localiza
    SENSOR_MAPPING_VERSIONS ||--o{ SENSOR_MAPPING_ENTRIES : fija
    CHAMBERS ||--o{ SENSOR_MAPPING_ENTRIES : recibe
    LOTS ||--|{ LOT_VERSIONS : conserva
    LOT_VERSIONS ||--o{ MOVEMENT_ROWS : declara
    LOT_VERSIONS ||--o{ PORTION_ROWS : distingue
    MOVEMENT_ROWS ||--o{ MOVEMENT_FLOWS : reparte
    PORTION_ROWS ||--o{ STAY_ROWS : experimenta
    CHAMBERS ||--o{ STAY_ROWS : alberga
    PLANS ||--|{ PLAN_VERSIONS : publica
    PLAN_VERSIONS ||--|{ PLAN_PHASES : define
    PLAN_PHASES ||--o{ PHASE_LIMITS : exige
    PLAN_SCHEDULE_VERSIONS ||--o{ PLAN_SCHEDULE_ENTRIES : asigna
    PLAN_VERSIONS ||--o{ PLAN_SCHEDULE_ENTRIES : referencia
    PLAN_SCHEDULE_ENTRIES ||--o{ PHASE_EXECUTION_ENTRIES : aplica
    SETPOINT_SCHEDULE_VERSIONS ||--o{ SETPOINT_ENTRIES : confirma
    CALCULATION_SCOPES ||--o{ CALCULATION_RUNS : calcula
    CALCULATION_RUNS ||--|{ RUN_INPUTS : congela
    CALCULATION_RUNS ||--o| RUN_INPUT_SEALS : fija_entradas
    REPORT_REVISIONS ||--o{ RUN_INPUTS : fundamenta
    CALCULATION_RUNS ||--o{ EVALUATION_SEGMENTS : produce
    CALCULATION_RUNS ||--o| RUN_SEALS : sella
    CALCULATION_RUNS ||--o{ DEVIATION_RESULTS : detecta
    DEVIATION_RESULTS ||--o{ RESULT_CORRESPONDENCES : relaciona
    INCIDENTS ||--o{ INCIDENT_LINKS : agrupa
    DEVIATION_RESULTS ||--o{ INCIDENT_LINKS : explica
    INCIDENTS ||--o{ ACTIONS : gestiona
    ACTIONS ||--|{ ACTION_VERSIONS : conserva
    NOTIFICATION_INTENTS ||--o{ NOTIFICATION_DELIVERIES : solicita
    NOTIFICATION_DELIVERIES ||--o{ DELIVERY_EVENTS : acredita
    SANITARY_DOCUMENTS ||--|{ DOCUMENT_REVISIONS : emite
    RUN_SEALS ||--o{ DOCUMENT_REVISIONS : sustenta
    DOCUMENT_REVISIONS ||--o{ DOCUMENT_EVIDENCE : incluye
    EVIDENCE_ARTIFACTS ||--o{ DOCUMENT_REVISIONS : archiva
```

Diagrama resumido: las tablas de detalle/FK y restricciones XOR están en las tablas anteriores; el vínculo de `RUN_INPUTS` con una sola familia de entrada se valida expresamente. No todas las relaciones están dibujadas, para evitar confundir legibilidad con ausencia de FK.

## 5. Cómo se consulta y reproduce

### 5.1 Historia efectiva frente a historia conocida

Consulta conceptual de mapping para sensor S, instante T y conocimiento K:

1. Seleccionar la última `sensor_mapping_version` de S cuyo cambio tenga `k <= K`.
2. Dentro de **esa versión completa**, buscar `valid_from <= T AND (valid_to IS NULL OR T < valid_to)`.
3. Si no hay fila o su localización es desconocida, no atribuir cámara. No buscar una fila de versiones anteriores «para rellenar».

Para lote/plan/consigna se selecciona primero la versión conocida a K y después la vigencia efectiva. Una asignación futura cancelada desaparece del calendario corregido, pero sigue en la versión anterior. Para una lectura, original `k <= K` y última interpretación conocida `k <= K`; las equivalencias también se resuelven a K. Filtrar solo `observed_at` y unir con «último plan» es incorrecto.

Tres consultas explícitas en interfaz/exportación:

- **Historia corregida actual:** T dentro del periodo y K actual.
- **Historia conocida en revisión K:** mismo T, configuraciones/hechos a ese K.
- **Documento emitido R:** sus bytes originales y paquete sellado; no ejecutar una consulta actual para «reconstruirlo» al descargar.

SQL de selección temporal, meramente ilustrativo de diseño:

```sql
WITH selected AS (
  SELECT v.id
  FROM sensor_mapping_versions v
  JOIN change_sets c ON c.id = v.change_id
  WHERE v.sensor_id = :sensor AND c.k <= :knowledge_k
  ORDER BY c.k DESC
  LIMIT 1
)
SELECT e.*
FROM sensor_mapping_entries e
JOIN selected s ON s.id = e.mapping_version_id
WHERE e.valid_from <= :observed_at
  AND (e.valid_to IS NULL OR :observed_at < e.valid_to);
```

Los parámetros se enlazan, no se interpolan. Se filtra también centro en la consulta real. Una cámara archivada no se excluye de esta consulta histórica; solo de nuevas selecciones operativas según política acordada.

### 5.2 Tres garantías diferentes de reproducción

1. **Recuperar exactamente lo emitido:** bytes archivados, identidad/revisión y hash. Incluso si ya no puede ejecutarse el renderizador.
2. **Explicar el resultado:** paquete canónico de entradas/salidas, FK tipadas, versiones y criterio de cobertura; permite saber qué se comparó y qué faltaba.
3. **Volver a ejecutar el cálculo:** además, binario/código y dependencias disponibles, algoritmo determinista, reglas de orden/redondeo, zona/tzdb y esquema de serialización. Guardar solo `algorithm_version="1"` no lo garantiza.

Recrear un PDF puede cambiar metadatos/compresión/fuentes aunque el resultado semántico coincida. Por eso se conserva el PDF exacto y no se promete regeneración byte a byte solo por archivar datos. Los hashes se calculan sobre bytes definidos y versionados, no sobre un JSON reserializado arbitrariamente. La salida sellada incluye parámetros de gráfico, límites, huecos, advertencias, unidades y textos visibles.

### 5.3 Datos atrasados y correcciones

Una nueva lectura/corrección inserta un `work_item` en su misma transacción. La afectación comprende ambos tiempos si se corrige timestamp, ambas cámaras si se mueve mapping, estancias anteriores y nuevas si se corrige movimiento y las dependencias futuras si cambia fase/calendario. No basta invalidar «el día que llegó».

El trabajador amplía el intervalo según soporte temporal/ventana del algoritmo, recupera muestra previa y, si hace falta, posterior. Para continuidad con estado prolongado, parte de checkpoint reproducible o recalcula hasta una frontera cuyo estado converja; no asume una ventana fija universal. Al principio es preferible recalcular el periodo completo solicitado por el informe, con sus entradas de borde, antes que introducir mantenimiento incremental difícil de probar.

Una ejecución vieja puede terminar después de otra nueva: ambas se conservan, pero solo una publicación con comparación de generación puede actualizar la vista «resultado actual». No se toma `completed_at` como autoridad de frescura. Un documento emitido sobre K antiguo no se modifica; se añade evento «revisión requerida» y se propone nueva emisión según procedimiento pendiente. Si el usuario permite emitir con backlog, la carencia queda explícita; no se imprime «completo» por tener un máximo timestamp reciente.

## 6. Identidad de desviaciones: el adversario más peligroso

Ejemplo: run A tiene D1 de 10:00–11:00 y D2 de 11:10–12:00; el hueco intermedio era desconocido. Una lectura tardía puede unirlos. Otra lectura normal intermedia puede dividir un D único en dos. Una corrección de movimiento puede quitar un lote de parte de D sin cambiar la cámara.

**No reutilizar D1 como si fuera el mismo objeto corregido ni elegir continuidad por cercanía.** Cada run publica nuevos resultados con IDs propios y sus segmentos. `result_correspondences` expresa relaciones muchos-a-muchos y su justificación. La vista puede decir «el nuevo cálculo reemplaza la interpretación anterior» sin afirmar identidad de un episodio físico que los datos no permiten demostrar.

El expediente `incident_id` sí permanece estable: sus medidas, notas y avisos se registraron frente a un resultado concreto y siguen unidos a él. Añadir vínculos a los nuevos resultados requiere una decisión de política/humana trazada; no mover automáticamente la actuación correctora al hijo «más parecido». Si un antiguo resultado desaparece, se explica por nueva evidencia, no se elimina ni se borra el aviso ya enviado.

Los avisos live tienen una identidad de decisión operativa propia. Su deduplicación no debe depender del ID de resultado de cada recálculo. Un backfill no reproduce alarmas en cadena por defecto: cualquier aviso retrospectivo requiere regla explícita. Se conserva «qué se avisó entonces» aunque hoy el cálculo concluya algo distinto.

## 7. Transacciones y garantías exigibles

### T1 — Ingesta y ACK

Preparar/validar sintaxis fuera de la transacción; bloquear publicación del centro; comprobar comando/identidades; guardar submission, reportes nuevos, primeras interpretaciones, conflictos/recibo y trabajo derivado; avanzar K y commit. ACK solo después de commit. Dos reportes idénticos con claves distintas producen dos filas; mismo ID y mismo contenido devuelve el recibo, mismo ID contradictorio conserva el conflicto.

La política recomendada es lote válido atómico: si contiene un conflicto contractual, se conserva submission/conflicto y recibo de rechazo, sin aceptar silenciosamente un prefijo. Para reintentar una versión corregida se usa nuevo batch key, referenciando la causa. Si se decide aceptación parcial, el recibo debe enumerar resultados por fila; esa decisión no se mezcla con reintento opaco. La captura debe aislar lotes rechazados sin detener otros flujos.

### T2 — Corrección de movimiento/mapping/plan

Preparar versión candidata contra revisión esperada; publicación breve con bloqueo, validación de dependencias aún vigentes, inserción de nuevo conjunto, restricciones/sello, cambio atribuido y outbox. Si otra corrección ganó, revalidar contra esa historia; no último escritor silencioso. Se conserva motivo y vínculo causal incluso si el cambio no altera finalmente un resultado.

### T3 — Congelar y publicar cálculo

Seleccionar K confirmado; obtener entradas solo de ese prefijo y conjuntos sellados. Usar `REPEATABLE READ` durante la captura si se consultan varias tablas, o consultas estrictamente filtradas por K sobre datos inmutables; no mantener la transacción durante el cálculo/renderizado. Insertar manifestaciones y paquete de entradas, sellarlos; calcular fuera de locks; publicar resultados y `run_seal` juntos. Para volúmenes grandes, staging recuperable con sello final: nunca mostrar un run parcial como terminado.

Dos trabajadores pueden calcular lo mismo: unicidad de solicitud/manifiesto y publicación con revisión esperada deciden cuál es la ejecución publicada; el perdedor no modifica los resultados del ganador. Reclamos en `work_items` con `FOR UPDATE SKIP LOCKED`, lease y token de fencing. Un worker con lease vencido no puede publicar usando un token anterior. Reencolar después de un crash debe ser seguro.

### T4 — Emisión/revisión

Preparar artefactos contra run sellado y paquete de presentación con versiones exactas de actuaciones/avisos; bajo bloqueo de documento/centro validar predecesora, decisión de emisión y estado de entradas; insertar revisión, vínculos, bytes o objeto ya verificado y evento de emisión atómicamente. No necesita bloquear toda ingesta mientras se genera PDF. Un dato que llega durante renderizado puede dejar K antiguo; se informa ese corte y se marca revisión pendiente conforme a política, no se sustituye el PDF bajo el mismo ID.

### T5 — Actuación y aviso

Una corrección de actuación añade versión y trabajo de revisión documental en la misma transacción. Un aviso crea intent y entregas con contenido/destino congelados junto al trabajo durable. La llamada de red está fuera. Persistir «intento iniciado» antes y su respuesta después; timeout tras posible aceptación = **incierto**, no fallido seguro ni entrega acreditada. Idempotencia del proveedor cuando exista; si no, conciliación antes de repetir según política. No se promete entrega externa exactamente una vez.

### Invariantes de almacenamiento

- FK restrictivas; propiedad de centro/lote/versión verificada mediante FK compuestas o triggers.
- CHECK de rangos, cantidades, valores finitos, un solo tipo de referencia y estados válidos. Un CHECK no consulta saldo de otras filas.
- Exclusiones GiST con `tstzrange(valid_from,valid_to,'[)')` y `btree_gist` para igualdad de UUID donde corresponda. Se aplican **dentro de la versión**; aplicarlas globalmente a toda historia impediría registrar correcciones legítimas. Si el proveedor no ofrece extensión, alternativa es validación bajo bloqueo de propietario mediante SQL/trigger; se pierde comodidad, no se omite la garantía.
- Padre/hijos sellados: UPDATE/DELETE prohibidos, INSERT de hijos posteriores prohibido. Catálogos actuales y leases pueden ser mutables; hechos y versiones publicados no.
- Ningún escritor puede añadir filas nuevas con un `change_id` confirmado anteriormente: trigger verifica que el identificador de transacción de la publicación sea el de la escritura actual. De lo contrario, una FK válida permitiría introducir mañana evidencia bajo un K antiguo y romper todo el contrato. `publication_xid` es un guard técnico de la transacción, no el corte de negocio ni una hora de commit. Debe comprobarse disponibilidad del tipo/API PostgreSQL en la versión elegida; una función de publicación con permisos exclusivos puede imponer la misma frontera.
- Rol de aplicación sin permisos de borrado/alteración de evidencia; rol de migración separado. Triggers/permisos no detienen a un superusuario; respaldo verificable y administración auditada son parte de la operación pendiente.
- Un `audit_log` adicional puede facilitar búsquedas, pero originales, revisiones tipadas, vínculos y artefactos son la evidencia primaria.

## 8. Compatibilidad comprobada con Laravel Rust 0.2.0

| Necesidad | Capacidad leída | Qué requiere SQL PostgreSQL/código propio |
|---|---|---|
| PostgreSQL externo y pool | `F/database.md:38–70,113–121`: SQLx, feature `database-postgres`, pool configurable y apertura perezosa. Feature presente en Cargo. | Dimensionar total de conexiones de web/workers; boot no prueba conexión sana. No se eligió proveedor. |
| Transacciones de publicación | `F/database.md:722–778`: `db::transaction`, participación de consultas de la misma conexión, savepoints. | Protocolo de K, validación de revisión y publicación/sellado son de aplicación/SQL, no bitemporalidad incorporada. |
| Locks y reclamos | `F/queries.md:927–966`: `lock_for_update`, `shared_lock`, `skip_locked`, `no_wait`. | Tokens de fencing, orden de locks y prevención de escritor obsoleto propios. |
| Instantánea y serialización | Guía PG §13.2: READ COMMITTED puede cambiar entre SELECT; REPEATABLE READ fija snapshot; SERIALIZABLE puede abortar. | `SET TRANSACTION ISOLATION LEVEL ...` antes de consultas vía SQL en misma transacción; manejar SQLSTATE `40001` explícitamente. No afirmar que helper del framework cubra todo. |
| Reintentos | `F/database.md:780–800`: `transaction_with_attempts` documenta deadlocks/lock timeout; sin efectos externos dentro. | Política de reintento para `40001` debe comprobarse/implementarse; la documentación citada no promete cobertura general de serialización. |
| Trabajo después de guardar | `F/queues.md:491–512`: dispatch después de commit puede fallar; `F/database.md:803–830`: callbacks en memoria. | Outbox `work_items` escrito dentro de transacción; no suponer atomicidad de dispatch y datos ni confiar solo en after-commit. |
| Bulk ingesta | `F/models.md:1132–1189`: insert/upsert masivos; omiten hooks/eventos. `F/database.md:304–329`: expansión bulk y límites de parámetros. | Inmutabilidad en DB y escritura explícita del trabajo; no upsert que reemplace originales contradictorios. Chunks acotados. |
| FK/check/índices | `F/schema.md:308–444`: índices compuestos, FK y checks; `:425` menciona FK deferrables. | Exclusiones, funciones/triggers de sellado, índices parciales/expresiones y protocolo temporal en SQL propio; no se encontró API de alto nivel que implemente el modelo propuesto. |
| Tiempo exacto | `F/schema.md:146–149`: `timestamp()` genera TIMESTAMP; `F/database.md:125–145,560–625` admite `Timestamp` con TIMESTAMPTZ y `Decimal`; `F/time.md:268–270`. | Declarar `timestamptz(6)` explícitamente mediante SQL si el builder no lo expone; literal/precisión fuente aparte. No llamar timezone-aware al DDL estándar por convención UTC. |
| SQL específico | `F/database.md:181–202,1079–1110`: SQL con bindings y acceso nativo SQLx. | Usar misma transacción; si se necesita nativo, `tx.native()` según guía. Consulta en otra conexión rompería atomicidad. SQL raw no se valida contra esquema al compilar. |
| Evolución | `F/migrations.md:66–68,92–110,115–138,237`: migraciones transaccionales/forward-only, no lock distribuido. `F/schema.md:474–486`: `.online()`. | No editar desplegadas; SQL específico dentro de migración transaccional; índices concurrentes fuera y despliegue único coordinado. Nada de ello se ejecutó en esta revisión. |

Referencias PostgreSQL consultadas: [rangos, inclusividad, índices y exclusiones §8.17](https://www.postgresql.org/docs/18/rangetypes.html), [aislamiento, secuencias y conflictos §13.2](https://www.postgresql.org/docs/18/transaction-iso.html). Se usa documentación versionada como evidencia de capacidades; **la versión mayor del PostgreSQL externo todavía debe confirmarse**. No se exige PostgreSQL 18 ni se basa el diseño en funciones temporales nuevas exclusivas de esa versión.

## 9. Contraejemplos contra mi propia propuesta y salvaguardas

Estas son pruebas de aceptación propuestas, no resultados ejecutados.

| # | Ataque concreto | Fallo posible incluso con este esquema | Salvaguarda y demostración exigida |
|---|---|---|---|
| 1 | T1 reserva ID 100 y tarda; T2 confirma 101; se emite corte 101; luego confirma T1 | `MAX(id)` o timestamp introduciría datos nuevos bajo corte antiguo | K bloqueado por publicación, no secuencia; prueba con dos conexiones y commit invertido. Verificar que todas las escrituras relevantes respetan protocolo. |
| 2 | Sensor pasa A→B a las 12:00; llega mañana dato de las 11:00; se corrige traslado a 10:00 | Un mapping versionado sirve de poco si un lector usa «último chamber_id» | Consulta a K antiguo asigna A; nueva a K corregido B; documento anterior conserva A y razón original. Probar frontera exacta y ubicación desconocida previa al alta. |
| 3 | Una asignación futura P2 se cancela antes de comenzar | Seleccionar máximo `valid_from` entre todas las versiones resucita P2 | Seleccionar cabecera completa primero; prueba antes/después de cancelación y a K anterior. FK de documento al calendario exacto. |
| 4 | D1/D2 se fusionan por dato tardío y una nota pertenecía solo a D2 | Correspondencia por solapamiento mueve nota o duplica aviso | IDs por run, vínculos muchos-a-muchos, expediente estable; prueba fusión/división/desaparición sin mover evidencia ni enviar alarmas por defecto. |
| 5 | PDF tiene hash, pero se perdió objeto y backup solo tenía PostgreSQL | Integridad comprobable no equivale a recuperación | Primer incremento bytes PG; después backup conjunto/inventario/restore y verificación de bytes. Simular ausencia y sustitución; descarga no regenera silenciosamente. |
| 6 | Se inserta un límite hijo después de publicar plan inmutable | Padre inmutable no protege ampliaciones de su contenido | Sello de conjuntos y trigger que bloquea INSERT tardío además de UPDATE/DELETE; intento SQL directo con rol de app debe fallar. |
| 7 | Informe comienza 10:00, última lectura válida 09:59; política la sostiene dos minutos | Manifiesto solo `[10:00,11:00)` omite entrada determinante | Capturar halo de soporte y metadatos de ausencia; reproducir 10:00–10:01 tras editar política actual. También probar look-ahead si se aprueba interpolación. |
| 8 | Dos workers publican A(K=90) y B(K=91); A termina último | Vista «último completado» vuelve a resultado antiguo | CAS/generación y lease fencing; ambos runs conservados, vista actual apunta a generación vigente. Probar worker pausado hasta caducar. |
| 9 | Reconstrucción de lote diaria atribuye a A una lectura de 15:00, pero traslado real pudo ser a las 10:00 | Una estancia con timestamps exactos fabrica precisión | `time_basis` y ventana de incertidumbre; exposición desconocida/condicional durante intervalo ambiguo. Pedir hora o aprobación de semántica diaria. |
| 10 | Dos porciones del mismo lote permanecen 1 h en cámaras distintas | Sumar horas imprime 2 h de producción o asigna mismo pico a todo el lote | Informe por porción y unión temporal para resumen calendario; cantidades solo según procedencia. No exclusión por lote ni promedio por cantidad implícitos. |
| 11 | Proveedor aceptó aviso, proceso muere antes de guardar respuesta | Reintento automático duplica; marcar fallido falsifica evidencia | Intento iniciado durable, timeout/lease vencido incierto, clave idempotente si existe y conciliación trazada. No afirmar recepción humana. |
| 12 | El reloj retrocede, o una transacción se queda abierta 40 s | `recorded_at` no ordena commits ni reproduce exactamente una fecha de pared | K para corte fiable; nombres temporales explícitos; prueba de reloj/commit tardío. Fechas de auditoría muestran convención y revisión. |
| 13 | Backfill de millones de filas monopoliza el bloqueo `knowledge_heads` | Mi propuesta íntegra podría parar captura y acabar perdiendo reportes en HA | Lotes cortos, planificación live/backfill con cuotas, medir latencia/drenaje. Si no alcanza, migrar a cortes vectoriales/manifiestos, preservando semántica histórica. No prometer capacidad sin carga objetivo. |
| 14 | Misma identidad con dos payloads, o dos identidades sin prueba de equivalencia | Elegir «primero gana» puede producir conclusiones indebidas; deduplicar por hash pierde multiplicidad | Conflicto conservado y calidad disputada; equivalencia versionada con razón. Pruebas de mismo valor/mismo timestamp/mismo ID y doble vía. |
| 15 | Nueva biblioteca/tzdb cambia límites diarios o redondeo del algoritmo «v1» | Reejecución cambia aunque las FK sean correctas | Build con digest, runtime/tzdb, entradas/salidas canónicas y bytes finales. Comparación semántica; no sobrescribir la salida anterior ante discrepancia. |
| 16 | Dos sensores ocupan misma ranura usando cada uno una versión válida | Exclusión dentro de cada mapping no detecta colisión cruzada | Si ranuras exclusivas se aprueban, validar unión de mappings vigentes bajo lock de centro/ranura o proyección activa con exclusión; prueba simultánea desde dos sesiones. |

Ninguna de estas salvaguardas demuestra que una observación sea verdadera o que un operador no se equivoque. Sí permite identificar qué se afirmó, su incertidumbre, su autor y cómo cambió la interpretación.

## 10. Matriz de cobertura de requisitos

| Requisito | Datos persistidos | Operación/garantía | Evidencia verificable |
|---|---|---|---|
| Sensores/cámaras y evolución, REQ:15 | Reportes, revisiones, mappings por versión | T1 + consulta temporal | Serie histórica con atribución a la cámara conocida entonces. |
| Observación frente a llegada, REQ:17 | Tiempo fuente/literal, recepción, persistencia, K | Sin sobrescribir por atraso | Lectura tardía aparece en tiempo efectivo y conserva su llegada posterior. |
| Reportes distintos/reintentos, REQ:19 | Clave de flujo/evento, submissions, recibos | UNIQUE + contenido compatible, T1 | Dos idénticos distintos conservados; ACK perdido no duplica; conflicto queda consultable. |
| Válido/desconocido/silencio, REQ:21,69 | Literal, calidad, eventos de captura, checkpoints, segmentos | Política de cobertura versionada | Tramos desconocidos y motivo; sin aviso no implica conformidad. |
| Recorrido y exposición acotada, REQ:25–29,71 | Versiones de lote, movimientos, porciones y estancias | T2 + clipping `[entrada,salida)` | Lecturas antes/después excluidas; fronteras e incertidumbre diaria visibles. |
| Fases/planes/versiones, REQ:33–37,70 | Definiciones, calendarios, ejecuciones y consignas separados | Publicaciones selladas y asignación explícita | Límites exactos por segmento, historia conocida/corregida; sin precedencia inventada. |
| Desviación, duración/extremos/afectados, REQ:41–43,72 | Segmentos, resultados, vínculos a estancias/límites | T3 y política aprobada | Tiempo malo, tiempo desconocido y censura separados; extremos observados. |
| Informe cámara/lote/periodo, REQ:45 | Scope, run, entradas/salidas, recorrido, emisión | T3–T4 | Documento consultable con evolución/límites/huecos y porciones. |
| Atrasados y revisión conservada, REQ:47,78 | Cambios, outbox, runs, correspondencias y revisiones documentales | Invalidación dependencias + nueva emisión | Original y revisión diferentes, causa visible; bytes anteriores idénticos. |
| Avisos separados de desviación, REQ:51–55 | Reglas, intents, destinos, eventos de entrega | T5; dedupe de decisión | Qué, a quién/canal conocido, cuándo y evidencia de aceptación/fallo/incertidumbre. |
| Visibilidad, REQ:59 | Captura/checkpoints, recibos, trabajo pendiente | Avances por etapa, métricas derivadas | Última observación y recepción por sensor, antigüedad de pendientes, errores y backfill incompleto. |
| Actuaciones/responsables, REQ:73 | Acciones versionadas, actores diferenciados, adjuntos | T5 | Original/corrección, ejecutor, registrador, fecha efectiva/registrada y motivo. |
| Histórico permanente y documentos identificables, REQ:65–82 | Originales/versiones/sellos/FK/artefactos | Sin purga ni cascadas por defecto; protección/restore | Consulta de recursos retirados y restauración de bytes + manifestaciones + historia. |

Las garantías de la matriz son **criterios del diseño propuesto**, no pruebas ya superadas. Las reglas pendientes pueden bloquear conclusiones de conformidad, pero no deben bloquear la conservación de originales.

## 11. Incrementos, coste y opciones posteriores

### I1 — Capturar sin hipotecar historia

Identidades y actores, K/cambios, originales/submissions/recibos/conflictos, interpretaciones, mappings completos, catálogo e historia de lotes, planes/asignaciones, cronología explícita, captura/checkpoints y outbox. Una porción raíz por lote sirve para probar recorrido entero; aprobación de división precede a su uso real. Puede aplazarse UI de propuestas/manuales si aún no se usa esa operativa, manteniendo separación conceptual de bases.

Resultado verificable: preservar reportes y correcciones, consultar historia efectiva y conocida, demostrar reintento/atribución/archivo. **Todavía no cumple por sí solo el objetivo sanitario central.**

### I2 — Primer incremento sanitario utilizable

Políticas aprobadas, normalización/replay/evaluador identificados, manifiesto y paquetes canónicos, segmentos/desviaciones inmutables, incidencias/actuaciones corregibles y emisión/revisión con bytes conservados. Debe incluir desde el principio lectura tardía, corrección de movimiento, split/merge de resultados y restauración de una emisión. Un PDF de la vista actual sin entradas congeladas no es una etapa aceptable de este incremento.

Para limitar tablas/operación inicial: un formato documental, un evaluador, un centro, paquetes pequeños en PG, cálculo completo del periodo solicitado, sin event sourcing generalizado ni workflows durables adicionales. Los registros de desarrollo/borradores no necesitan el mismo contrato que una emisión; la frontera de publicación sí.

### I3 — Avisos y automatización operativa

Reglas versionadas, intents, destinos, intentos y conciliación; política de persistencia/repetición/recuperación y avisos retrospectivos. Automatizar revisiones solo después de decidir qué significa validar/emisión. I3 sigue siendo parte de la descripción final, aunque se entregue después del primer circuito sanitario.

### Opciones justificadas por evidencia futura

- **Porciones/mezcla avanzada**, propuestas/confirmaciones de cámara, fases híbridas, firmas y aprobación multinivel: dependen de respuestas del usuario, no de preferencia técnica.
- **Optimización temporal:** sustituir copias completas de calendarios por intervalos bitemporales con cierres controlados cuando su tamaño lo justifique. Es más compacto, pero exige gestionar splits/cancelaciones y exclusiones en dos dimensiones; no comenzar por ello sin necesidad.
- **Escala de originales:** índices B-tree `(stream_id,observed_at,id)` y FK inversas primero; BRIN/particiones por periodo de observación solo tras medir. Una medición muy antigua debe seguir entrando. Particionar requiere resolver unicidad global `(stream,event_key)` y FK: habitualmente índice/registro de identidad no particionado separado, porque una clave única en partición temporal no puede ignorar alegremente la clave de partición. No crear particiones con TTL que borren histórico por defecto.
- **Archivar** no significa purgar: preservar identidad, manifiestos, datos accesibles y checksums, mantener índice de deduplicación y poder restaurar dependencias. Agregados/downsampling no sustituyen cada reporte distinto.
- **Cortes vectoriales, contenido direccionado por hash y paquetes por chunks** pueden reducir bloqueo/duplicación; su mayor complejidad necesita medidas. Un hash de conjunto sin sus miembros/bytes no reemplaza el conjunto.
- **Almacenamiento externo de artefactos** solo con recuperación probada y clave/versionado inmutables. Docker no aporta persistencia histórica por sí solo; no colocar la única copia en su filesystem efímero.

El esquema es deliberadamente más explícito que una CRUD de cinco tablas. A cambio, las consultas no dependen de reconstruir todo un journal genérico. Su mayor coste está en copias de calendarios/historias pequeñas y manifiestos de ejecuciones; medir número de filas/bytes por informe antes de multiplicar emisiones automáticas. Ninguna optimización debe convertir un informe ya emitido en una consulta a estado mutable.

## 12. Preguntas que el usuario debe resolver

### Antes de calcular conformidad sanitaria

1. ¿Qué representa cada lectura en el tiempo: retención hasta la siguiente con máximo, interpolación, solo muestra puntual? ¿Cómo se tratan empates contradictorios, inválidos y caducidad? ¿Un límite exacto es inclusivo?
2. ¿Se compara cada lote con su plan teórico, cada cámara con su plan/consigna confirmada, o se muestran ambas evaluaciones? ¿Puede una consigna manual alterar el requisito de un lote o solo el objetivo operativo? ¿Qué significa confirmar: intención humana o verificación del controlador?
3. ¿Fases por edad global del lote, estancia en cámara, evento manual o combinación? ¿Qué zona/calendario gobierna? ¿Se permiten correcciones retroactivas de exigencias y cómo distinguirlas de un cambio decidido hoy que empieza hoy?
4. ¿Qué sensor o combinación representa la magnitud? ¿Qué hacer si discrepan o si uno no comunica? ¿Puede un sensor representar más de una ubicación?
5. ¿Se necesitan horas reales de movimientos nuevos? ¿Cómo se describirá la incertidumbre de los antiguos diarios y su entrada inicial al día siguiente? No es posible recuperar horas que nunca se capturaron.

### Antes de fijar inventario y emisiones

6. ¿Se divide un lote entre cámaras? ¿Unidades, fracciones, mermas, mezcla dentro de lote o entre lotes? ¿Hay que seguir procedencias o basta exposición potencial del conjunto? ¿Qué códigos son únicos realmente?
7. ¿Qué es emisión formal y quién la autoriza/valida? ¿Una revisión sustituye, complementa o anula? ¿Se puede emitir con huecos/conflictos/backfill pendiente, y cómo se muestra? ¿Debe avisarse al receptor del documento anterior?
8. ¿Qué campos de actuación son obligatorios: ejecutor, responsable, fecha efectiva, verificación/eficacia? ¿Puede rectificarse una actuación completada? ¿Cómo se conserva identidad de personas retiradas?
9. ¿Canales/destinatarios humanos y escalados? ¿Basta aceptación del endpoint HA o se exige evidencia del proveedor final/acuse? ¿Qué debe suceder con resultados retrospectivos nuevos?
10. ¿Política de acceso, conservación permanente operativa, exportación, rectificación, eventual eliminación autorizada y respaldo/restauración? ¿Existe un marco jurídico concreto o exigencia de firma? No se supone ninguno ni se propone plazo por defecto.
11. ¿Número de sensores, frecuencia máxima, histórico a recuperar y autonomía offline deseada? Necesario para aceptar el coste del contador K, dimensionar paquetes y demostrar progreso simultáneo live/backfill.

Puede diseñarse y probarse ya identidad, originales, dos tiempos, versiones, FK, motivos, cortes estables, sellos, emisión inmutable y outbox. Las respuestas anteriores determinan el **significado** de sus datos y resultados; no se deben ocultar en un valor por defecto de migración.

## 13. Recomendación para la síntesis de los seis revisores

Adoptar como núcleo irreducible: **original → interpretación versionada → contexto temporal versionado → ejecución sellada → documento emitido inmutable**, con incidencias/actuaciones/avisos referenciando las versiones que realmente conocieron. Mantener separación entre exigencia de lote y consigna de cámara; mantener identidad de expediente distinta de identidad de resultado; exigir manifiesto y artefacto, no solamente corte y auditoría JSON.

El punto más discutible de mi propuesta es el contador K serializado por centro: ofrece una semántica verificable y sencilla de conocimiento, pero debe competir con la propuesta de ingesta del revisor 5 mediante medidas de carga. El punto que no negociaría para simplificar es la recuperación exacta del documento original y la selección inequívoca de sus entradas/resultado. Si una alternativa reduce tablas conservando esas garantías, debe demostrarlo con los contraejemplos anteriores, no con la afirmación de que «todo queda en el log».
