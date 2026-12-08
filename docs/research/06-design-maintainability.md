# Revisor 6 — Sencillez, mantenibilidad y compatibilidad real con Laravel Rust

## 1. Dictamen y alcance

**Recomiendo una base relacional con originales inmutables, revisiones completas de los recursos pequeños y resultados/documentos identificados por ejecución. No recomiendo trasladar el event sourcing anterior, reconstruir todas las tablas mediante replay ni introducir workflows por defecto.** La ingesta debe ser una operación masiva PostgreSQL con recibo durable; el cálculo y los avisos deben progresar independientemente.

La simplificación no consiste en reducir todo a `readings`, `lots` y un JSON de auditoría. Eso eliminaría precisamente las garantías sanitarias solicitadas. Tampoco consiste en crear una tabla por cada estado, transición, tipo de alarma o instante. Propongo **36 tablas de dominio en el diseño completo, agrupadas en recursos concretos**, y **13 en el primer incremento de captura trazable**. Explico por qué existen, qué se puede posponer y qué complejidad no compraría. El primer incremento no se presenta como producto sanitario completo.

El texto que manda es `requirements.es.md:7-94`, en particular `:65-78`: originales, versiones de planes, recorrido, desviaciones, actuaciones, avisos e informes, incluyendo correcciones atribuibles y documentos originales recuperables. Las reglas antiguas son evidencia, no aprobación del usuario. PostgreSQL externo y Laravel Rust están confirmados; Docker es el empaquetado previsto, **sin Alchemy**, sin seleccionar proveedor ni atribuir un régimen legal.

### Método y fuentes

- Se leyeron primero `AGENTS.md`, `requirements.es.md`, `review-plan.md`, `design-review-criteria.md` y los **tres informes completos de fase 1**. No se leyeron informes de otros diseñadores para construir esta propuesta independiente.
- **R1** = `docs/research/01-live-model-history.md`; **R2** = `02-live-ingestion.md`; **R3** = `03-live-sanitary-records.md`; **REQ** = `requirements.es.md`, todos en este proyecto. Sus citas de producción son evidencia de aquellos revisores, no nuevas verificaciones mías.
- **FW** = `/home/hugo/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/laravel-rust-0.2.0/docs/`. Se ejecutó solamente el localizador de documentación `.agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh`, que devolvió esa ruta. Se cargaron los skills `writing-laravel-rust-apps`, `database-and-models` y `queues-and-workflows` y se consultaron las guías indicadas abajo.
- Versión instalada: `Cargo.lock:2154-2158` fija **0.2.0**. `Cargo.toml:12-19` habilita `database-postgres`, `redis` y `sqs`; habilitar features no demuestra que esos servicios estén configurados o deban usarse.
- Se inspeccionaron exclusivamente fuentes/documentación locales y migraciones del starter. **No se leyeron secretos ni bases, no se hicieron escrituras de producción, no se ejecutaron migraciones, pruebas, infraestructura o Beads, ni se delegó trabajo.** La única escritura es este informe. Las garantías propuestas requieren las verificaciones de §12.

## 2. Qué conservar y qué no heredar

| Hallazgo contrastado | Consecuencia para el diseño nuevo |
|---|---|
| El antiguo conserva publicaciones, correcciones y diarios; sus movimientos SQL se borran/reconstruyen (R1:128-150). | Conservar trazabilidad, pero almacenar directamente revisiones relacionales consultables. No exigir replay de un diario general para contestar una pregunta sanitaria. |
| Los movimientos antiguos solo tienen día y se convierten al fin del día; `asOf` aplica la historia corregida (R1:83-95,199-203). | Capturar el instante real y su precisión declarada; distinguir fecha efectiva, fecha de registro y conjunto de versiones usado en una emisión. |
| Plan teórico, intersección, consigna confirmada y manual son conceptos diferentes (R1:99-124). | No copiar esa precedencia. Una aplicación de plan debe apuntar a una fase/version concreta; resolver cámara frente a lote sigue pendiente. |
| La identidad estable y el ACK durable son aciertos; la captura puede pausarse y Recorder no recrea todos los reportes repetidos (R2:67-97,109-148). | Identidad independiente del valor y de la ubicación, originales con literal no numérico, diagnóstico persistido; ninguna promesa de captura física ilimitada. |
| La primera asociación atribuía histórico desde epoch a la cámara actual (R2:156-169). | Un histórico sin ubicación acreditada permanece sin atribuir. Nunca convertir el alta del sensor en prueba de su ubicación anterior. |
| No se encontró emisión/revisión sanitaria retrospectiva; el detector live no procesa histórico (R3:83-110,166-187). | Diseñar cálculo histórico y documentos como capacidades nuevas. No imprimir episodios live como si fueran exposición sanitaria completa. |
| Aviso, incidencia y entrega están separados; `sent` puede preceder a una entrega fallida (R3:112-164). | Mantener separación, congelar mensaje/destino y conservar aceptación, fallo e incertidumbre con procedencia. |
| Inmutabilidad desigual y restauración conjunta no acreditada (R1:158-191; R3:189-205). | Explicitar permisos/triggers y prueba de recuperación. Un hash o una tabla append-only no prueba autenticidad, exhaustividad ni certificación. |

## 3. Decisiones de diseño firmes

1. **Una autoridad: PostgreSQL.** Las filas originales y revisiones son la autoridad. Caché, colas y pantallas no lo son. No añadir una autoridad remota por lectura.
2. **Revisiones completas solo de agregados pequeños:** mapa de un sensor, ficha/itinerario de un lote, definición de un plan y calendario de aplicación de fases de un sujeto. Se insertan nuevas filas y sus hijos; no se modifican las versiones anteriores. El original de una medición no se copia en cada recálculo: las correcciones de lectura son escasas y separadas.
3. **Sin `current_*` persistidos inicialmente.** La versión vigente registrada es la de mayor número de revisión de ese recurso; su contenido describe la historia efectiva corregida. No guardar además cámara actual del lote, plan actual, límites actuales, última lectura y una tabla de transiciones de cada uno. Las consultas SQL y, posteriormente, cachés descartables sirven esas vistas.
4. **No almacenar a la vez movimientos y estancias derivadas como dos autoridades.** La primera autoridad del recorrido son estancias explícitas dentro de una revisión del itinerario. Un traslado modifica dos estancias en una sola revisión. La interfaz puede mostrar movimientos a partir de sus fronteras. Si se aprueban cantidades/porciones/procedencias, se ampliará ese modelo antes de admitir operaciones que requieran esas garantías.
5. **Original, corrección, cálculo y documento no comparten tabla.** Una desviación recalculada es otro resultado; no una edición del hecho original. Una incidencia es un expediente humano que puede referenciar varios resultados. Una notificación no es la desviación.
6. **Tiempo efectivo `[inicio, fin)`**, con fin nulo únicamente donde se admite intervalo abierto. Las fechas originales y su precisión se conservan. Los instantes son `TIMESTAMPTZ(6)`; no usar la hora de recepción como hora observada ni fabricar una hora exacta a partir de un día.
7. **SQL PostgreSQL específico donde aporta claridad**, identificado como tal. No fingir portabilidad SQLite ni inventar `timestamp_tz()`, exclusiones o hooks de entrega inexistentes en la documentación instalada.
8. **Los bytes de cada informe emitido se guardan inicialmente en PostgreSQL.** Esto evita coordinar transacción y almacenamiento externo para el primer producto. Es una elección técnica revisable con medidas de tamaño, no una política de retención legal. No se crea un subsistema general de adjuntos si no se solicita.
9. **Trabajo durable por recurso, no outbox universal de eventos.** `work_requests`, los imports y las entregas pendientes son recuperables mediante consultas. Las colas despiertan trabajadores; la posibilidad de recuperar no depende de que un callback en memoria llegue a ejecutarse.

### Alternativas descartadas o acotadas

| Alternativa | Resolución y coste aceptado |
|---|---|
| Un ledger `entity_type/entity_id/event/payload` para todo | Rechazado como autoridad: no hay FK real al sujeto, dificulta consultas, obliga a conservar todos los decodificadores/replayers y mezcla retención de lecturas con decisiones humanas. Un log técnico no sustituye las tablas de negocio. |
| Bitemporalidad universal con `valid_from/to`, `system_from/to`, flags `current` y snapshots duplicados | Rechazada inicialmente. Solo se versiona lo que modifica interpretación histórica; las revisiones pequeñas contienen intervalos efectivos. El fin de conocimiento se deriva de la siguiente revisión, no se mantiene en cada fila. |
| Una tabla independiente por fase aplicada, asignación de plan, consigna, cambio de consigna, override y transición | No crear todas antes de resolver qué conceptos necesita el usuario. `requirement_intervals` representa el criterio realmente declarado para evaluar; no afirma representar control automático de equipos. |
| Copia privada de todas las reglas por cada lote | No por defecto: referencias a versiones inmutables. Una adaptación requerida produce una versión explícita distinta y una aplicación nueva, no modifica la publicación base. |
| Todo en JSON para evolucionar sin migraciones | Rechazado para identidades, relaciones, intervalos, límites y resultados. JSON se limita a contenido de fuente, parámetros tipados/versionados de algoritmos o transporte; no contiene la única referencia a un lote/plan/usuario. |
| Cinco tablas de inputs por tipo, más tres tablas de contexto documental | Se admite una **unión cerrada con columnas FK tipadas y CHECK de exclusividad** en dos tablas (`calculation_inputs`, `report_context`). No es `type/id` ni JSON polimórfico. El coste son columnas nulas y validación de variantes; si aparecen muchas clases nuevas se dividirán sin cambiar las identidades. |
| `EXCLUDE` y extensión `btree_gist` para todo | No requisito inicial. Validar intervalos al construir una revisión completa bajo bloqueo de su raíz. Si se exige garantizar no-solapamiento incluso a escritores SQL ajenos al servicio, añadir exclusión por revisión donde la regla ya esté aprobada. No imponerla por lote mientras la división esté abierta. |
| Workflows durables para ingesta/recálculo/avisos | No inicialmente: jobs idempotentes, estados acotados y recuperación de filas pendientes bastan. Workflows tienen su propio replay, cinco tablas y recuperación; no resuelven por sí solos efectos externos exactamente una vez. |

## 4. Convenciones del esquema

Este es un **esquema propuesto**, no DDL ejecutado ni migración lista para desplegar.

- `I` = `BIGINT`, PK autoincremental de tabla cuando se indica `id`; FK del mismo tipo. `U` = UUID; `T` = `TIMESTAMPTZ(6)`; `S` = TEXT; `J` = JSONB; `B` = BYTEA; `N` = DOUBLE PRECISION finito. `?` indica nullable; lo demás es NOT NULL. Números originales conservan además su literal en el payload: el `N` normalizado no pretende identidad decimal exacta del equipo. No aceptar NaN/Infinity como valor válido; almacenar su literal y calidad inválida. El CHECK de finitud es SQL PG, por ejemplo `value > '-Infinity'::float8 AND value < 'Infinity'::float8` para valores no nulos, además de validación de aplicación.
- Estados y magnitudes son TEXT con CHECK/enum Rust, no enums PostgreSQL difíciles de ampliar. Magnitudes iniciales: temperatura/humedad; unidades normalizadas explícitas, no inferidas de un número. No añadir humedad 0–100 ni otros límites físicos como causa de pérdida del original: los valores imposibles se conservan y se califican.
- **M** (metadatos de cambio): `recorded_at T`, `actor_id I FK actors`, `reason S`, `command_id U`. Motivo no vacío para correcciones/anulaciones/revisiones y código de causa comprensible para acciones automáticas. UNIQUE de `command_id` en cada recurso de escritura; los hijos no repiten M. Para comandos que crean varios recursos, solo la cabecera recibe esa unicidad.
- **V** (cadena de revisión): `revision INTEGER > 0`, `previous_id I? FK a la misma tabla`, `sealed_at T?`, M. UNIQUE `(propietario, revision)` y UNIQUE `previous_id` cuando no nulo; CHECK `(revision=1 AND previous_id IS NULL) OR (revision>1 AND previous_id IS NOT NULL)`. Un trigger o validación transaccional comprueba mismo propietario y `revision = anterior+1`; la FK por sí sola no prueba eso. Las cadenas sin tabla raíz usan su UUID de grupo como propietario y la unicidad arbitra carreras. `sealed_at` es una puerta técnica de publicación, no otro historial efectivo: insertar cabecera sin sellar, hijos y sello en la misma transacción; las consultas de negocio solo seleccionan revisiones selladas.
- Intervalos: `starts_at T`, `ends_at T?`, CHECK `ends_at IS NULL OR ends_at > starts_at`; para resultados cerrados fin obligatorio. Orden de páginas `(instante,id)`, nunca únicamente timestamp. Índices B-tree salvo indicación expresa.
- **Todas las FK históricas usan RESTRICT/NO ACTION**, no CASCADE ni SET NULL. Para muchas FK, PostgreSQL no crea índice del lado hijo: se indican índices de acceso; añadir un índice de FK faltante según consultas/borrados, no uno redundante si ya existe un prefijo compuesto útil.
- `archived_at` retira un catálogo del uso ordinario; no borra evidencia. La política de corrección/archivo de metadatos de catálogo debe quedar clara en la UI. Los nombres impresos en documentos se congelan; cambiar el nombre visible de una cámara no reescribe documentos ni su identidad.
- Immutable significa que el rol de aplicación carece de UPDATE/DELETE de contenido en originales y revisiones. Para V, autorizar únicamente la transición de sello NULL→fecha; triggers PG bloquean posteriores UPDATE/DELETE y nuevas inserciones de hijos en un padre sellado. La comprobación de inserción de hijos bloquea la cabecera para serializarse con su sellado, no hace un SELECT sin lock vulnerable a carreras. Un constraint trigger diferido comprueba que la revisión quedó sellada al commit; así no quedan borradores parciales escondidos indefinidamente. Los propietarios de la base pueden eludir esas protecciones: no se afirma inmutabilidad frente a cualquier administrador. Las tablas operativas admiten transiciones explícitas; no reciben ese privilegio append-only indiscriminadamente. Identificadores de fuente/serie y magnitud de `sensors` son inmutables: renombrar presentación no cambia identidad.

## 5. Tablas y relaciones del diseño completo

### 5.1 Catálogos, captura y operación — primer incremento (13 tablas)

| # / tabla | Columnas principales, claves y restricciones | Índices / propósito |
|---|---|---|
| 1 `sources` | `id I PK`, `installation_key U UNIQUE`, `name S`, `adapter_kind S`, `created_at T`, `archived_at T?`. Una instalación nueva tiene identidad nueva; rotar una credencial no cambia la instalación. No guardar secretos en estas filas de evidencia. | PK/UNIQUE; fuente estable del reporte. |
| 2 `actors` | `id I PK`, `kind S` (`person/integration/system`), `user_id I? FK users`, `source_id I? FK sources`, `label S`, `created_at T`. CHECK coherencia de kind y referencias; person puede ser responsable sin login, integration requiere source, system no suplanta un usuario. Identidad/label conservados; cambios de presentación en usuarios no borran actores. | Índices `user_id`, `source_id`. Distingue quien registra de quien ejecuta y del destinatario. |
| 3 `chambers` | `id I PK`, `code S UNIQUE`, `name S`, `time_zone S` (IANA validada en aplicación), `created_at T`, `archived_at T?`. | Código técnico nuevo; no presupone número/centro/lista de ubicaciones antiguos. Archivar no cancela estancias históricas. |
| 4 `sensors` | `id I PK`, `source_id I FK`, `entity_key S`, `metric S`, `name S`, `created_at T`, `archived_at T?`; UNIQUE `(source_id,entity_key)`. La magnitud forma parte del contrato de esta entidad; reutilización física/lógica de un identificador exige identidad o evidencia explícita nueva. | UNIQUE e índice de catálogo. Un sensor aquí es una serie de una magnitud, no un dispositivo multisensor. |
| 5 `sensor_mapping_revisions` | `id I PK`, `sensor_id I FK`, V. Una revisión contiene **todo** el mapa histórico conocido de esa serie. Puede ser vacío. | UNIQUE `(sensor_id,revision)`, índice `(sensor_id,recorded_at,id)`. Bloquear `sensors.id` al corregir. |
| 6 `sensor_mapping_intervals` | `id I PK`, `mapping_revision_id I FK`, `chamber_id I FK`, intervalo, `evidence_note S`, `location_quality S` (`confirmed/uncertain`). No atribuir incertidumbre como ubicación confirmada. | `(mapping_revision_id,starts_at,id)`, `(chamber_id,starts_at)`. Validar no-solapamiento de ubicación confirmada de una serie dentro de esa revisión; sin EXCLUDE inicial, es garantía del escritor validado, no de un CHECK SQL. |
| 7 `ingest_batches` | `id I PK`, `source_id I FK`, `batch_key S`, `canonical_hash S`, `canonicalization_version S`, `actor_id I FK`, `received_at T`, `stored_at T`, `mode S` (`live/history`), `status S` (`building/accepted/accepted_with_conflicts`), `response J`, `sealed_at T?`, contadores INTEGER no negativos; UNIQUE `(source_id,batch_key)`. Solo se permite construir respuesta/contadores/estado antes del sello dentro de la transacción; trigger diferido exige sello y estado final al commit, después inmutable. | Identidad del comando distinta de identidad del reporte. `stored_at` se escribe en la transacción, **no es timestamp exacto del commit**. La fila building reserva identidad y permite las FK de originales; jamás se confirma así. |
| 8 `readings` | `id I PK`, `sensor_id I FK`, `source_event_key S`, `identity_kind S` (`source_event/adapter_durable/import_row`), `first_batch_id I FK`, `observed_at T?`, `source_timestamp S`, `source_precision S`, `received_at T`, `raw_state S`, `raw_unit S?`, `raw_payload B`, `payload_hash S`, `parser_version S`, `quality S` (`valid/unknown/unavailable/invalid`), `value N?`, `unit S?`, `invalid_reason S?`; UNIQUE `(sensor_id,source_event_key)`. CHECK calidad válida implica observed_at/value/unit presentes; otras no inventan valor. | `(sensor_id,observed_at,id)` para historia; `first_batch_id`. Original independiente de cámara. Timestamp imposible permanece original con observed_at NULL y motivo, no desaparece. |
| 9 `batch_readings` | `id I PK`, `batch_id I FK`, `ordinal INTEGER >=0`, `reading_id I FK`, `disposition S` (`inserted/duplicate/identity_conflict`), `conflict_id I? FK ingest_conflicts`; UNIQUE `(batch_id,ordinal)`. CHECK conflicto requiere conflict_id, el resto lo prohíbe. | `reading_id`; conserva procedencia de un reporte visto en directo y en otra recuperación. No UNIQUE `(batch,reading)` que elimine repeticiones dentro del transporte. |
| 10 `reading_corrections` | `id I PK`, `reading_id I FK`, V, `effective_sensor_id I FK sensors`, `observed_at T?`, `quality S`, `value N?`, `unit S?`, `excluded BOOLEAN`, `interpretation_note S`. Mismos CHECK de calidad/valor/unidad que readings. Es una interpretación completa sustitutiva; el original sigue intacto. | UNIQUE `(reading_id,revision)`, `(effective_sensor_id,observed_at,reading_id)`. La selección temporal debe considerar también correcciones que desplazan fecha/serie, no filtrar únicamente la fecha original. |
| 11 `ingest_conflicts` | `id I PK`, `batch_id I FK`, `reading_id I? FK`, `kind S` (`batch_identity/report_identity`), `incoming_hash S`, `incoming_payload B`, `received_at T`, `actor_id I FK`; UNIQUE `(batch_id,kind,incoming_hash)` como deduplicación del conflicto concreto. | `(reading_id,received_at)`. Contradicción de batch_key apunta al recibo original; contradicción de reporte al original aceptado. No sobrescribe ninguno. Resolver es una corrección/decisión motivada, no UPDATE del conflicto. |
| 12 `source_health` | `id I PK`, `source_id I FK`, `sensor_id I? FK`, `source_event_key S`, `reported_at T`, `received_at T`, `kind S` (`heartbeat/capture_paused/capture_resumed/storage_error/history_limitation`), `details J` con contrato/version, `adapter_version S`; UNIQUE `(source_id,source_event_key)`. Si sensor no nulo debe pertenecer a source (FK compuesta o validación). | `(source_id,reported_at,id)`, `(sensor_id,reported_at,id)`. details conserva cola/edad/capacidad/etapas de cursor y causa cuando el adaptador las informa. Ausencia de heartbeat no prueba sensor averiado. |
| 13 `history_imports` | `id I PK`, `source_id I FK`, `sensor_id I FK`, `requested_from T`, `requested_to T`, `source_cursor S?`, `source_cursor_schema S`, `server_confirmed_cursor S?`, `status S` (`pending/running/blocked/completed/failed`), `last_batch_id I? FK`, `last_error S?`, `created_at T`, `updated_at T`, `lease_token U?`, `leased_until T?`. CHECK periodo positivo; contador/reintentos si se necesita. | `(status,updated_at,id)`, `(sensor_id,requested_from)`. Estado de trabajo, no evidencia de cobertura. `source_cursor` y confirmación remota son etapas distintas; avance confirmado en la misma transacción del recibo correspondiente. |

**Contrato indispensable:** el adaptador debe producir una identidad durable para cada reporte distinto. Si no puede demostrar correspondencia live/Recorder, se conservan ambas observaciones con identidad de su vía, indicando ambigüedad; no se deduplican por hash de valor/tiempo. Una clave `import_row` es estable únicamente dentro de la identidad real de esa fuente/importación. No se promete deduplicación física universal. El hash detecta contenido contradictorio bajo una identidad, no determina identidad.

Los payloads de conflicto no contienen credenciales ni cabeceras de autenticación. La restricción de tamaño del transporte debe tratarse como rechazo explícito recuperable en el adaptador, nunca como truncamiento silencioso de evidencia. Los mensajes no parseables antes de identificar fuente/reporte requieren un error de protocolo; no se presentan como reportes confirmados.

### 5.2 Lotes, planes y criterio temporal (8 tablas adicionales)

| # / tabla | Columnas principales, claves y restricciones | Índices / propósito |
|---|---|---|
| 14 `lots` | `id I PK`, `created_at T`, `archived_at T?`. Raíz estable que se bloquea para cambios de itinerario/ficha. | PK. No `current_chamber_id`. |
| 15 `lot_revisions` | `id I PK`, `lot_id I FK`, V, `code S`, `production_started_at T?`, `production_date DATE?`, `time_zone S`, `time_precision S`, `note S`. Conservar día sin hora cuando eso sea lo conocido; no convertirlo automáticamente en medianoche. | UNIQUE `(lot_id,revision)`, `(lot_id,recorded_at,id)`, `code` **no único** hasta decisión del usuario. Cantidad/unidad no se inventan: no son requisito acordado de este primer modelo de exposición. |
| 16 `lot_stays` | `id I PK`, `lot_revision_id I FK`, `stay_key U`, `chamber_id I FK`, intervalo, `time_precision S`, `note S`; UNIQUE `(lot_revision_id,stay_key)`. stay_key conserva identidad de la estancia entre revisiones; id identifica su versión. | `(lot_revision_id,starts_at,id)`, `(chamber_id,starts_at)`. Sin exclusión por lote ni unicidad de estancia abierta: la simultaneidad no está decidida. |
| 17 `plans` | `id I PK`, `code S UNIQUE`, `name S`, `created_at T`, `archived_at T?`. | Catálogo estable, no autoridad de límites actuales. |
| 18 `plan_versions` | `id I PK`, `plan_id I FK`, V, `title S`, `published_at T`, `description S`. Publicar inserta versión y fases completas en la misma transacción. | UNIQUE `(plan_id,revision)`. Todas las versiones guardadas aquí son publicaciones inmutables; no introducir borradores persistidos y su auditoría antes de necesitarlos. Un editor puede preparar una publicación sin alterar la anterior. |
| 19 `plan_phases` | `id I PK`, `plan_version_id I FK`, `position INTEGER >=0`, `name S`, `temperature_min/max N?`, `humidity_min/max N?`, `description S`; UNIQUE `(plan_version_id,position)`. CHECK mínimos <= máximos cuando existen; al menos un límite o explicación de fase sin criterio. | `plan_version_id`. Nulo significa límite no definido, no conformidad automática. `position` ordena la definición; no decide duración ni avance. |
| 20 `requirement_revisions` | `id I PK`, `chamber_id I? FK`, `lot_id I? FK`, V, `declaration_note S`; CHECK exactamente uno de chamber/lot. UNIQUE `(chamber_id,revision)` y `(lot_id,revision)`; comprobar predecesor del mismo sujeto. | `(chamber_id,recorded_at,id)`, `(lot_id,recorded_at,id)`. Snapshot del calendario conocido del criterio de un sujeto; se bloquea su cámara/lote raíz. |
| 21 `requirement_intervals` | `id I PK`, `requirement_revision_id I FK`, `phase_id I FK plan_phases`, intervalo, `application_origin S`, `evidence_note S`. | `(requirement_revision_id,starts_at,id)`. No duplicar plan_version_id: phase_id lo determina. Validar fronteras y detectar aplicaciones solapadas; conservar conflicto sin elegir una prioridad implícita. La precedencia dentro de un sujeto o entre sujetos no la decide esta tabla. |

**Límites deliberados:**

- La captura de estancias simultáneas conserva el dato, pero **no certifica** reparto, cantidad conservada ni exposición de cada porción. Hasta decidirlo, el cálculo de lote marca ese tramo como ambiguo y muestra cámaras/estancias, sin adjudicar al lote completo las dos exposiciones como si se conociera su reparto. Si se aprueban porciones se añaden identidades/cantidades/procedencias y nuevas revisiones; las antiguas quedan con su precisión declarada. No migrar estancias antiguas a porciones ficticias.
- `requirement_intervals` registra una declaración efectiva de criterio/ fase. Manual, automático o mixto son procedencias posibles a concretar; no implementa avance por edad, duración fija, intersección de ocupantes ni prevalencia manual. Sin criterio resoluble el cálculo dice `unknown/unresolved_plan`, no elige el último plan publicado.
- Una corrección de límites pasados exige **nueva versión y nueva revisión de aplicación**, con motivo. La publicación nueva por sí sola no cambia ninguna aplicación anterior.
- Guardar snapshots de un itinerario pequeño duplica algunas estancias. Es un intercambio consciente: lectura simple y FK a una versión concreta frente a deltas y replay. Si un lote llegara a decenas de miles de estancias, medir antes de abandonar este patrón.

### 5.3 Trabajo derivado y resultados reproducibles (4 tablas)

| # / tabla | Columnas principales, claves y restricciones | Índices / propósito |
|---|---|---|
| 22 `work_requests` | `id I PK`, `request_key U UNIQUE`, `reading_batch_id I? FK ingest_batches`, `reading_correction_id I? FK`, `mapping_revision_id I? FK`, `lot_revision_id I? FK`, `requirement_revision_id I? FK`, `health_id I? FK source_health`, `requested_by I FK actors`, `reason S`, `created_at T`, `status S` (`pending/running/completed/failed`), `lease_token U?`, `leased_until T?`, `attempts INTEGER >=0`, `last_error S?`, `completed_at T?`. CHECK exactamente una causa tipada. | `(status,created_at,id)`. No JSON de eventos. Una causa puede invalidar varios ámbitos; no se marca completada hasta que sus runs requeridos estén creados de forma durable. Una evidencia nueva de pausa/cobertura también puede requerir recálculo. |
| 23 `calculation_runs` | `id I PK`, `work_request_id I? FK`, `chamber_id I? FK`, `lot_id I? FK`, `starts_at T`, `ends_at T`, `algorithm_version S`, `policy_schema S`, `policy J`, `input_digest S?`, `inputs_sealed_at T?`, `status S` (`pending/running/completed/failed`), `lease_token U?`, `leased_until T?`, `created_at T`, `completed_at T?`, `supersedes_run_id I? FK`, `cause S`, `requested_by I FK`. CHECK XOR sujeto y periodo positivo. Clave de solicitud estable `request_key U UNIQUE`; UNIQUE `(work_request_id,chamber_id,starts_at,ends_at,algorithm_version)` y equivalente de lote para deduplicar expansión. | `(chamber_id,starts_at,id)`, `(lot_id,starts_at,id)`, `(status,created_at,id)`. policy contiene decisiones efectivamente aprobadas de cobertura, límites inclusivos, selección de sensores y precedencia, no IDs sin FK. Ausentes => resultado no resoluble. |
| 24 `calculation_inputs` | PK `(run_id I FK, ordinal BIGINT)`, `reading_id I? FK`, `correction_id I?`, `mapping_revision_id I? FK`, `lot_revision_id I? FK`, `requirement_revision_id I? FK`, `health_id I? FK source_health`. CHECK exactamente uno de reading/mapping/lot/requirement/health; correction solo con reading. FK compuesta `(reading_id,correction_id)` → `reading_corrections(reading_id,id)` con UNIQUE destino; NULL correction significa interpretación original. UNIQUE `(run_id,reading_id)` y equivalente para las otras cuatro variantes. | Índices inversos de cada FK relevante. Unión cerrada **con FK reales**, no registro polimórfico libre. Incluye revisiones vacías cuando se conoce el recurso pero no tiene intervalos. |
| 25 `evaluation_intervals` | `id I PK`, `run_id I FK`, `ordinal BIGINT`, `chamber_id I? FK`, `stay_id I? FK lot_stays`, `mapping_interval_id I? FK`, `requirement_interval_id I? FK`, `metric S`, `starts_at/ends_at T`, `assessment S` (`within/outside/unknown`), `reason_code S`, `lower_limit/upper_limit N?`, `min_value/max_value N?`, `known_duration_us BIGINT >=0`, `outside_duration_us BIGINT >=0`, `sample_count BIGINT >=0`; UNIQUE `(run_id,ordinal)`. CHECK periodo positivo; outside <= known <= duración y extremos ordenados cuando presentes. | `(run_id,starts_at,ordinal)`, `(chamber_id,starts_at)`, `stay_id`. Un tramo fuera de rango es desviación; una vista agrupa tramos en episodios sin crear otro ledger de episodios. |

La unión cerrada reduce tablas, pero no evita validar que `stay_id`, mapping y criterio pertenecen al manifiesto de ese run y son coherentes temporalmente. **Estas condiciones entre varias tablas se comprueban al sellar/publicar el cálculo; no se atribuyen a CHECK locales.** Si requieren defensa frente a SQL directo, usar trigger diferido específico. No confiar en un hook de modelo.

Se cortan resultados en cada frontera relevante de estancia, asignación y criterio. Si una política combina varios sensores, `mapping_interval_id` individual queda nulo y las entradas exactas están en el manifiesto; el resultado conserva política/version y límites resueltos. No se inventa una combinación. Los huecos se calculan sobre un universo de cámaras/sensores/periodos conocido y se almacenan como `unknown`; no se fabrican lecturas nulas por cada segundo ausente.

**Desviaciones y episodios:** guardar tramos atómicos identificables es suficiente para extremos, duración y afectados. Una agrupación de varios tramos puede aparecer en un informe, cuyo contenido queda congelado. No asignar una identidad eterna al «mismo episodio» cuando datos tardíos lo unen o separan. Los expedientes y mensajes apuntan a los resultados concretos que los originaron; la continuidad entre resultados nuevos necesita decisión explícita, no matching heurístico que reescriba historia.

### 5.4 Gestión sanitaria y documentos (6 tablas)

| # / tabla | Columnas principales, claves y restricciones | Índices / propósito |
|---|---|---|
| 26 `incidents` | `id I PK`, `created_at T`, `created_by I FK actors`. | Raíz estable de expediente, independiente de desaparición/recalculado de una desviación. |
| 27 `incident_revisions` | `id I PK`, `incident_id I FK`, V, `title S`, `status S` (`open/resolved/dismissed`), `responsible_actor_id I? FK`, `summary S`, `effective_at T`. | UNIQUE `(incident_id,revision)`, `(incident_id,recorded_at,id)`. Reabrir crea revisión open; no borra actuaciones. Estado actual se deriva de última revisión. |
| 28 `incident_findings` | PK `(incident_revision_id I FK, evaluation_interval_id I FK)`, `note S`. | Índice inverso de resultado. Cada revisión del expediente contiene el conjunto explícito de resultados vinculados; desvincular deja historia en revisión anterior. |
| 29 `action_revisions` | `id I PK`, `action_key U`, V, `incident_id I? FK`, `chamber_id I? FK`, `lot_id I? FK`, `kind S` (`observation/corrective_measure`), `text S`, `effective_at T`, `responsible_actor_id I? FK`, `performed_by I? FK actors`, `performed_at T?`, `result S?`, `voided BOOLEAN`; UNIQUE `(action_key,revision)`. CHECK al menos un contexto; consistencia de ejecutor/fecha cuando se declara ejecución. | `(incident_id,effective_at,id)`, `(lot_id,effective_at,id)`, `(chamber_id,effective_at,id)`. Motivo/registrador M no se confunden con ejecutor. Corrección conserva action_key y crea revisión. No añade aprobación/eficacia reglada sin decisión. |
| 30 `report_documents` | `id I PK`, `report_key U`, V, `run_id I FK calculation_runs`, `issued_at T`, `issued_by I FK actors`, `title S`, `display_time_zone S`, `template_version S`, `mime_type S`, `file_name S`, `document B`, `sha256 S`, `byte_length BIGINT >0`, `revision_kind S` (`original/correction/withdrawal`); UNIQUE `(report_key,revision)`, CHECK `octet_length(document)=byte_length`. | `run_id`, `(report_key,issued_at,id)`. Bytes inmutables; hash calculado/verificado por aplicación, no una firma. Withdrawal conserva su propio documento/motivo y no borra el retirado. Qué constituye emisión/validación formal requiere acuerdo. |
| 31 `report_context` | PK `(report_document_id I FK, ordinal INTEGER)`, `incident_revision_id I? FK`, `action_revision_id I? FK`, `notification_id I? FK`; CHECK exactamente una referencia. UNIQUE de cada referencia por documento. | Índices inversos según consulta. Fija las revisiones humanas y avisos incluidos, además del manifiesto ambiental del run. El documento congela la interpretación/estado de entrega observado al emitirlo. |

`report_context.notification_id` fija mensaje/destinos, pero los intentos pueden completarse después. Por eso el documento conserva su resultado de entrega tal como fue emitido; consultar intentos nuevos no altera esos bytes. Si se requiere reconstrucción relacional exacta de cada estado de envío mostrado, ampliar el contexto con FK al último intento observado y su resultado, antes de ofrecer esa promesa. La consulta del documento original **ya** es exacta; regenerarlo desde una vista actual no lo es.

No se añaden lotes hijos, mezclas, certificados, firmas, tareas automáticas de plan ni adjuntos genéricos por tener equivalentes parciales en el sistema antiguo. Las actuaciones acordadas caben como recursos corregibles. Una futura necesidad de adjuntos crea un recurso de archivo retenido con FK explícitas a actuaciones/documentos, no convierte `source_health.details` en almacén de evidencias.

### 5.5 Reglas de aviso y transporte (5 tablas)

| # / tabla | Columnas principales, claves y restricciones | Índices / propósito |
|---|---|---|
| 32 `notification_rule_revisions` | `id I PK`, `rule_key U`, V, `chamber_id I? FK`, `lot_id I? FK`, `name S`, `enabled BOOLEAN`, `policy_schema S`, `policy J`, `title_template S`, `body_template S`; UNIQUE `(rule_key,revision)`; CHECK no más de un sujeto (ninguno puede significar ámbito general explícito). | Índices de sujeto y `(rule_key,recorded_at,id)`. policy es un contrato tipado del evaluador: no DSL ni expresiones SQL. Persistencia/repetición/recuperación y retroactividad siguen por acordar. |
| 33 `notification_rule_targets` | `id I PK`, `rule_revision_id I FK`, `ordinal INTEGER`, `recipient_actor_id I? FK`, `recipient_label S`, `channel S`, `destination S`; UNIQUE `(rule_revision_id,ordinal)`. | `rule_revision_id`. Destino de ruta visible no contiene tokens; mecanismo secreto por configuración independiente. No afirmar que servicio HA identifica personas finales. |
| 34 `notifications` | `id I PK`, `decision_key S UNIQUE`, `rule_revision_id I FK`, `evaluation_interval_id I? FK`, `incident_revision_id I? FK`, `previous_notification_id I? FK`, `created_at T`, `title S`, `body S`, `decision_reason S`. CHECK al menos una causa. | Índices de causa. Mensaje congelado; no estado `sent` que suplante entregas. Revisión/complemento crea nuevo aviso explícito. |
| 35 `notification_deliveries` | `id I PK`, `notification_id I FK`, `target_id I FK notification_rule_targets`, `occurrence_key S`, `channel S`, `destination S`, `recipient_label S`, `recipient_actor_id I? FK`, `scheduled_at T`, `status S` (`pending/running/accepted/failed/unknown/cancelled`), `lease_token U?`, `leased_until T?`, `provider_message_id S?`, `last_error S?`; UNIQUE `(notification_id,target_id,occurrence_key)`. | `(status,scheduled_at,id)`. Destino congelado; targets pertenecen a la versión de regla del aviso mediante validación/trigger. Una repetición aprobada tiene occurrence_key propia. |
| 36 `delivery_attempts` | `id I PK`, `delivery_id I FK`, `attempt_no INTEGER >0`, `claim_token U UNIQUE`, `kind S` (`dispatch/reconciliation/cancellation`), `started_at T`, `finished_at T?`, `outcome S` (`running/accepted/rejected/unknown/cancelled`), `response_code S?`, `provider_message_id S?`, `response_evidence J?`, `reconciles_attempt_id I? FK`, `actor_id I? FK`, `reason S?`; UNIQUE `(delivery_id,attempt_no)`. CHECK decisiones de conciliación/cancelación exigen actor, motivo y resultado cerrado. | `(delivery_id,attempt_no)`. Inicio se guarda antes de red; única transición running→resultado, después inmutable. Conciliación manual crea otro registro vinculado a intento de la misma entrega, no reescribe evidencia del timeout. |

Las reglas/targets son inmutables por revisión; el enable/disable produce otra revisión. El estado operativo de una entrega es una **excepción justificada** al rechazo de derivados actuales: sirve para reclamar trabajo con una consulta barata; se deriva/verifica contra intentos y puede repararse. No se usa como única prueba sanitaria. Cancelaciones y conciliaciones registran actor/motivo en el tipo de intento correspondiente, sin fingir respuesta de proveedor. Cancelar trabajo pendiente no acredita que un intento de red incierto no se haya entregado.

No hay canales seleccionados en este informe. El adaptador de transporte debe distinguir aceptación del endpoint intermediario, del proveedor final y recepción humana si existiese evidencia de ella. `accepted` exige procedencia en el intento; un timeout después de una aceptación posible es `unknown`. No se promete entrega exactamente una vez.

## 6. Diagrama de relaciones principales

```mermaid
erDiagram
    users o|--o{ actors : identifica
    sources ||--o{ sensors : publica
    sources ||--o{ ingest_batches : recibe
    sources ||--o{ source_health : declara
    sensors ||--o{ readings : origina
    sensors ||--o{ sensor_mapping_revisions : revisa
    sensor_mapping_revisions ||--o{ sensor_mapping_intervals : contiene
    chambers ||--o{ sensor_mapping_intervals : ubica
    ingest_batches ||--o{ batch_readings : confirma
    readings ||--o{ batch_readings : aparece
    readings ||--o{ reading_corrections : interpreta
    ingest_batches ||--o{ ingest_conflicts : conserva
    lots ||--o{ lot_revisions : revisa
    lot_revisions ||--o{ lot_stays : contiene
    chambers ||--o{ lot_stays : recibe
    plans ||--o{ plan_versions : publica
    plan_versions ||--o{ plan_phases : define
    chambers o|--o{ requirement_revisions : sujeto
    lots o|--o{ requirement_revisions : sujeto
    requirement_revisions ||--o{ requirement_intervals : contiene
    plan_phases ||--o{ requirement_intervals : aplica
    work_requests o|--o{ calculation_runs : solicita
    calculation_runs ||--o{ calculation_inputs : fija
    readings o|--o{ calculation_inputs : original
    reading_corrections o|--o{ calculation_inputs : correccion
    sensor_mapping_revisions o|--o{ calculation_inputs : mapa
    lot_revisions o|--o{ calculation_inputs : recorrido
    requirement_revisions o|--o{ calculation_inputs : criterio
    source_health o|--o{ calculation_inputs : cobertura
    calculation_runs ||--o{ evaluation_intervals : produce
    incidents ||--o{ incident_revisions : revisa
    incident_revisions ||--o{ incident_findings : vincula
    evaluation_intervals ||--o{ incident_findings : explica
    incidents o|--o{ action_revisions : gestiona
    calculation_runs ||--o{ report_documents : documenta
    report_documents ||--o{ report_context : fija
    action_revisions o|--o{ report_context : incluye
    incident_revisions o|--o{ report_context : incluye
    notifications o|--o{ report_context : incluye
    notification_rule_revisions ||--o{ notification_rule_targets : destina
    notification_rule_revisions ||--o{ notifications : decide
    evaluation_intervals o|--o{ notifications : origina
    notifications ||--o{ notification_deliveries : solicita
    notification_deliveries ||--o{ delivery_attempts : intenta
```

Las relaciones opcionales de `calculation_inputs`, `report_context` y los sujetos no son combinaciones libres: las gobiernan los CHECK de unión cerrada. Se omiten del dibujo muchas FK de actor, predecesor y trabajo para mantenerlo legible; están especificadas en las tablas.

## 7. Tiempo, revisiones y reproducibilidad sin un ledger global

### 7.1 Dos preguntas, dos consultas

**Historia corregida actual:** elegir la última revisión de cada recurso y después intersectar intervalos efectivos con el periodo solicitado. Para lecturas, aplicar última corrección no excluida, o interpretación original. No consultar primero solo originales dentro del periodo: una corrección puede desplazar una lectura de fuera hacia dentro.

**Historia según registros hasta T:** seleccionar revisiones con `recorded_at <= T`, desempatando por revisión/ID del recurso, y luego los intervalos efectivos. Se etiqueta exactamente así. `recorded_at` es hora asignada en escritura, **no orden global de commit ni prueba de lo que otra sesión pudo ver en ese instante**. Una transacción puede registrar una hora y confirmar después de T. No vender esta consulta como reproducción byte a byte de una pantalla pasada.

**Lo efectivamente usado para un informe:** su run contiene membresía exacta de entradas, versiones de algoritmo/política y resultados; el documento contiene bytes originales. Esta es la garantía fuerte necesaria para una emisión. Ni `MAX(id)` de lecturas ni `received_at <= corte` sustituyen el manifiesto: secuencias asignadas antes del commit pueden confirmar fuera de orden, y una corrección puede llegar después.

Si el usuario necesita «qué era visible en toda la aplicación en cualquier nanosegundo pasado», hace falta una política adicional de captura/orden de publicación. No introducir silenciosamente un contador global bloqueante, WAL como archivo sanitario o serialización de todas las lecturas para satisfacer una promesa no acordada.

### 7.2 Congelar una ejecución

1. En PostgreSQL, transacción **REPEATABLE READ** desde antes de la primera consulta de inputs. Seleccionar ámbito/periodo, revisiones visibles y lecturas/interpretaciones efectivas. Incluir también las muestras necesarias a ambos lados de la ventana según la política aprobada; no recortar la selección antes de calcular cobertura.
2. Insertar membresía exacta en `calculation_inputs` mediante operaciones masivas dentro de esa misma snapshot; fijar política y algoritmo. Sellar inputs. No mantener la transacción abierta mientras se renderiza PDF ni durante red.
3. Calcular leyendo exclusivamente esas versiones selladas. Cada resultado se escribe en un run propio; se permite staging mientras está running. Cada escritura de staging bloquea la cabecera y comprueba el lease_token vigente, no solo el commit final. Un recuperador limpia únicamente staging incompleto bajo ese mismo bloqueo antes de reintentar; nunca inputs sellados o resultados completados. El lector solo usa `completed`.
4. En una transacción final, comprobar lease vigente, coherencia de inputs/resultados, totales y publicar completed. Después no se actualizan inputs ni resultados; un fallo/reintento no cambia un run completado.

La snapshot y las FK evitan mezclar dos revisiones de un recurso durante esa selección. **No prueban que el adaptador haya enviado todo ni que las reglas sanitarias sean correctas.** La reproducción del algoritmo también requiere conservar código/binario o especificación ejecutable de su versión; guardar solo el string `v1` es insuficiente. Los bytes documentales siguen consultables aunque un renderizador futuro cambie.

Para un ámbito donde no existía mapa o criterio, el manifiesto y resultado fijan ausencia/desconocimiento. Las revisiones vacías evitan confundir «el recurso existe sin ubicación» con «no seleccioné sus datos». Los recursos desconocidos para el sistema no pueden descubrirse retroactivamente en un run antiguo; aparecen en otro run, sin alterar el primero.

## 8. Fronteras transaccionales y recuperación

### A. Ingesta masiva

1. Validar autorización/fuente y contrato del lote fuera de la transacción; fijar `received_at` en entrada HTTP. Dentro de la transacción arbitrar `(source,batch_key)` por UNIQUE, **no mediante un SELECT seguido de INSERT sin restricción**.
2. Si el recibo existe y coincide el contenido canónico y versión de canonicalización, devolver el recibo original. Si cambia, persistir `ingest_conflicts` relacionado con el recibo existente y responder conflicto después del commit. No devolver `Err` dentro de una transacción que provoque rollback del propio conflicto que se quería conservar.
3. Insertar originales en bloque con `INSERT ... ON CONFLICT (sensor_id,source_event_key) DO NOTHING RETURNING ...`; comparar todas las identidades existentes contra contenido canónico. Una coincidencia de identidad con contenido distinto **no se resuelve con DO UPDATE**. Conservar evidencia de conflicto y disposición por item. Examinar también duplicados contradictorios dentro del mismo lote.
4. Insertar `batch_readings`, recibo final y, cuando existe el subsistema de cálculo, `work_requests` por el lote en la misma transacción. Avanzar cursores confirmados solo sobre páginas que realmente quedaron durables. Un ACK `accepted_with_conflicts` describe por item lo persistido y lo conflictivo; el adaptador debe apartar el conflicto sin descartar su evidencia ni bloquear a todos los sensores.
5. Commit y **después** ACK. No esperar al cálculo, al render ni al proveedor. Si se pierde la respuesta, la misma clave devuelve el mismo recibo. Deadlock/rollback no publica medio lote.

La aceptación parcial **semántica** de items conflictivos es explícita; la persistencia del recibo, originales válidos y evidencias sigue siendo atómica. Si el adaptador existente solo comprende éxito/rechazo total, primero debe versionarse ese contrato: no cambiar el significado del ACK unilateralmente. No se promete coordinación con un adaptador que borra una cola sin leer el recibo.

### B. Corrección de mapa, itinerario, criterio o lectura

- Bloquear raíz concreta (`sensor`, `lot`, `chamber`, `reading`), verificar revisión esperada, insertar nueva revisión completa y sus hijos, validar intervalos y registrar petición de recálculo; commit único. El mismo bloqueo y UNIQUE impiden dos sucesores simultáneos. Ningún bloqueo global de todas las cámaras.
- Un `command_id` repetido se contrasta con la operación ya guardada y devuelve su resultado si coincide; reutilizarlo para contenido distinto se rechaza. La unicidad sola evita duplicados, pero no demuestra equivalencia de un reintento.
- Para traslado de lote, ambas fronteras viven en la nueva revisión de itinerario. Una corrección puede afectar varios periodos/cámaras: la petición referencia la revisión y el trabajador calcula la **unión de impacto anterior y nuevo**, no solo la ubicación final.
- Las revisiones se conservan aun cuando el valor material quede igual pero cambie evidencia/motivo pertinente. La aplicación no debe suprimir estas acciones porque un `update!` detecte que no cambió ninguna columna del modelo actual.

### C. Trabajo pendiente y cálculo

- El recuperador consulta `work_requests` pendientes o leases vencidos y despacha jobs con IDs. `lock_for_update`/`skip_locked` reclama lotes acotados; `lease_token` nuevo distingue al dueño actual de un trabajador que reaparece tarde.
- También recupera `calculation_runs` pendientes/abandonados creados bajo demanda sin work_request, por ejemplo una nueva versión de algoritmo o un informe solicitado sin cambio de datos. No inventar una causa de lectura para ejecutar ese cálculo.
- Marcar dispatched no equivale a completado. Si cae después del commit y antes del dispatch, sigue pendiente. Si se encola dos veces, la clave de run y el fencing de lease impiden dos publicaciones contradictorias para la misma solicitud.
- Si una causa crea muchos runs, insertar su expansión idempotente y marcar solicitud expandida/completada en una transacción acotada, o registrar progreso con clave determinista y completar solo después de comprobar todos los ámbitos. No limitar el número por una cifra inventada: medir y hacer explícito el progreso.
- Nuevos inputs producen nueva solicitud/run. No permitir que un worker viejo convierta su snapshot antigua en «actual» sobrescribiendo un puntero. La UI muestra fecha/version y si hay trabajo posterior pendiente. No seleccionar ciegamente mayor `completed_at`: un cálculo antiguo puede terminar el último.
- La continuidad temporal puede propagar impacto más allá de la lectura tardía (muestras representativas, episodios, fase). Hasta disponer de una regla segura de dependencia, recalcular el periodo completo solicitado; no asumir que basta ±cinco minutos.

### D. Incidencias, actuaciones y emisión

- Incidencia/actuación: nueva revisión, vínculos y atribución se guardan juntos. Resolver no borra evidencia ni cancela avisos por efecto lateral implícito.
- Preparar el documento a partir de un run completado y un conjunto de revisiones humanas fijado en una lectura consistente; transportar sus IDs concretos, no volver a seleccionar «última» durante el render. Renderizar fuera de la transacción. Insertar `report_documents` con bytes, hash y contexto en una transacción, comprobando predecesor/revisión y permisos de emisión, y sellarlo al terminar.
- Una corrección posterior produce otro run/documento. Se mantiene la cadena y el motivo. La emisión es explícita; un recálculo no sustituye ni publica automáticamente un documento por el mero hecho de terminar.
- Los bytes en PostgreSQL evitan «commit del documento pero archivo no subido». Queda por probar restauración y verificación del hash; BYTEA no es garantía de backups ni de verdad del documento.

### E. Notificación y proveedor

- Una decisión aprobada crea aviso y entregas pendientes en una misma transacción; UNIQUE de decision_key evita duplicación de la **misma decisión**, no reconoce automáticamente equivalencias entre episodios recalculados.
- Reclamar entrega/crear intento running en transacción corta; enviar fuera; registrar resultado con claim_token y actualizar estado en otra transacción. Si el lease vence y la llamada pudo ocurrir, registrar unknown; no reenviar ciegamente sin idempotencia externa o decisión de conciliación.
- Cuando el proveedor acepte clave idempotente, reutilizar la identidad de entrega; no suponer que todos la aceptan. Su respuesta y la conciliación manual tienen procedencias diferentes.
- Separar nuevos cálculos históricos de decisiones de avisar ahora. Hasta acordar política de atrasados/repeticiones no hay activación automática de avisos por un backfill. Esto es una barrera de funcionalidad pendiente, no una regla sanitaria deducida del antiguo.

## 9. Compatibilidad comprobada con Laravel Rust 0.2.0

**N** = API nativa documentada; **PG** = SQL específico ejecutado con APIs documentadas; **APP** = lógica que hay que escribir/probar. Ninguna fila significa que se haya implementado aquí.

| Mecanismo | Soporte real y referencia instalada | Aplicación a este diseño |
|---|---|---|
| Conexión PostgreSQL, pool y tiempo | **N**, FW `database.md:38-70,113-145`: SQLx, pool por conexión, apertura perezosa, precisión microsegundos. | PostgreSQL habilitado en Cargo. Sumar pools de web/workers por proceso; arrancar la app no comprueba disponibilidad. |
| PK/FK/UNIQUE/CHECK y tipos comunes | **N**, `schema.md:131-179,314-348,369-444`; FK compuestas documentadas `:383-389`. | Construir catálogos y restricciones simples con builder. CHECK complejos pueden escribirse con SQL PG; no atribuirles validación entre filas. |
| Inmutabilidad, sello y triggers diferidos | **PG/APP**, DDL mediante `tx.query(...).statement()`/`db::query!` documentado en `migrations.md:66-68,143-163` y `database.md:247-282`. No se documenta aquí constructor nativo de triggers o ACL. | Escribir explícitamente funciones/triggers/GRANT/REVOKE de PG, con privilegio acotado de sellado, y comprobar bloqueo de inserción tardía de hijos. Los triggers no protegen contra el propietario que los desactiva. |
| `TIMESTAMPTZ(6)` | **PG** para DDL propuesto: `schema.md:148` dice que `timestamp()` genera **TIMESTAMP**; no se documenta aquí constructor timestamptz. **N** para valor Rust `time::Timestamp`, compatible con ambos (`database.md:560-594`). | Usar DDL SQL explícito para esos instantes o una conversión SQL explícita en nueva migración; no asumir que `.timestamps()` crea este tipo. Zona IANA se guarda aparte. |
| Ranges y `EXCLUDE USING gist` | **PG**, no API nativa documentada en `schema.md`. `database.md:1079-1110` ofrece acceso SQLx para tipos no envueltos. | No necesarios en base inicial. Opción: `tstzrange(starts_at,ends_at,'[)')` y exclusión por ID de revisión, con `btree_gist` si combina igualdad de bigint. Requiere comprobar extensión/permisos; no está provisionada ni selecciona proveedor. |
| Índices compuestos / algoritmo / online | **N**, `schema.md:314-348,471-488`; `.algorithm(...)` y `.online()` documentados. Índices parciales/expresiones SQL: **PG**, ejemplo `migrations.md:140-163`. | B-tree inicial. Parciales de pendientes si miden mejor; BRIN/GiST solo con consulta y benchmark que lo justifique. CREATE INDEX CONCURRENTLY fuera de tx; atender índice inválido tras fallo. |
| Inserción masiva y upsert | **N**, `models.md:1133-1189`, `queries.md:808-837`; SQL masivo/RETURNING `database.md:304-329,411-461`. | Insertar en chunks por parámetros/tamaño, no por una autoridad por fila. **PG** para ON CONFLICT dirigido + comparación posterior. Upsert permitido para estados operativos, no originales. |
| Hooks y eventos | `models.md:1189,1600-1622,1649-1660`: bulk omite hooks/eventos; listeners ordinarios esperan commit; queued listeners recargan por PK. | **APP** explícita para auditoría, validación e invalidación en la acción de ingesta/corrección. Jobs transportan IDs de revisiones, no modelo mutable esperando que sea snapshot. |
| Transacción/savepoints | **N**, `database.md:722-778`. Consultas de la misma conexión se unen; savepoints anidados. | Agrupar datos/recibo/trabajo en la misma conexión y transacción. No `task::spawn` dentro como si heredase garantías. |
| Bloqueo y SKIP LOCKED | **N**, `queries.md:927-965`: `lock_for_update`, `shared_lock`, `skip_locked`, `no_wait`. | No hace falta inventar SQLx para reclamar trabajo ordinario. La validación temporal sigue siendo **APP**. Fencing y expiración son **APP**. |
| REPEATABLE READ y orden de commit | **PG/APP**. `database.md` documenta transacciones, no una API tipada de aislamiento ni un reloj global de commit. | `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` antes de consultas de selección. Retry de serialización se diseña explícitamente; no afirmar que `transaction_with_attempts` cubra toda clase de SQLSTATE: docs `:780-800` describen deadlocks/timeouts concretos. |
| After-commit y enqueue | **N**, `database.md:802-830`, `queues.md:490-510`: callbacks en memoria, errores posteriores al commit, dispatch diferido. | **No atomicidad datos+enqueue por poner dispatch dentro de tx.** Las filas pendientes son **APP** durable; `after_commit` solo acelera despertar. No reejecutar todo el negocio al recibir AfterCommitError. |
| Recuperación y reintentos de jobs | **N**, `queues.md:589-624,1222-1267`: tries por defecto 1; concurrencia explícita; recuperación de trabajos interrumpidos. | Configurar reintentos y probar idempotencia/fencing. La garantía del framework de reclamar un job no garantiza que un efecto externo no ocurrió antes de un crash. |
| Notifications | **N**, `notifications.md:154-214,300-349`: queue por destinatario/canal y custom channels; send retorna al aceptar proveedor. | No se documenta un expediente sanitario ni recibos de entrega persistidos de negocio. `notifications`, entregas/intentos son **APP**. Usar transporte directo desde el job que controla el intento, o un canal instrumentado; evitar doble enqueue que desligue el intento real. |
| LISTEN/NOTIFY PostgreSQL | **PG**, no se necesita ni se atribuye API nativa. | No usarlo como outbox durable: una señal perdida no borra pendientes. Un futuro wake-up opcional no cambia la autoridad. |
| Relaciones y consultas | **N**, `model-relationships.md:68-91,597-621`; sin lazy loading. SQL parametrizado `database.md:181-202,285-329`. | Modelos y relaciones simples para CRUD; `db::FromRow` y SQL por conjuntos para joins temporales/manifiestos. El SQL no se valida contra el esquema en compilación: probar consultas PG reales. |
| Migraciones | **N**, `migrations.md:27,68-95,115-163,237,245-274`: forward-only, SQL permitido, transaccionales salvo operaciones específicas, sin lock distribuido del comando. | Evolucionar con migraciones nuevas y un ejecutor de despliegue. Nada de editar tablas desplegadas mediante cambios silenciosos al macro. |
| Pruebas | `testing.md:748-773`: copias PG, transacciones sin commit, filas invisibles a otros procesos; queues sync por defecto (`queues.md` y skill). | Tests de dominio/HTTP con fakes, más integración aislada con commits y procesos reales para crash/leases. SQLite o sync no demuestran esas garantías. |

No es necesario un framework abstracto de repositorios. Módulos por recurso: `sensor_mappings::store`, `lot_revisions::store`, `plan_versions::store`, `reading_corrections::store`, `report_documents::store/show`, y acciones concretas para aceptar lote/calcular/emitir. Los handlers autorizan, validan, llaman a una acción y responden. No se necesita un comando genérico `apply_event` para todo. Seguir `AGENTS.md:29-35` y el skill de handlers de recursos.

## 10. Auditoría del starter y tablas opcionales

Las tres migraciones locales son fuente de verdad del **starter**, no prueba de tablas ya creadas remotamente. `src/app.rs:8-16` registra migraciones/schema y autenticación por sesión. No había archivo de schema encontrado en `database/schema/` durante esta revisión.

| Tabla/grupo | Evidencia | Recomendación |
|---|---|---|
| `users` | `database/migrations/0001_01_01_000000_create_users_table.rs:3-14`; modelo `src/models/user.rs:6-19`. BIGINT id, nombre/email único/password/remember_token y timestamps. | Conservar para acceso. No duplicar credenciales en actors. Añadir retirada/desactivación en evolución si se requiere; FK actors→users impide destruir atribución por borrado ordinario. No sustituir usuarios por un directorio especulativo de organizaciones. |
| `sessions` | Misma migración `:16-25`: id string PK, user_id nullable **indexado pero sin FK**, payload, IP, agente, last_activity. | Conservar para sesión si se usa driver database. No inventar que la migración tiene una FK. Es estado técnico expirable, nunca fuente de atribución sanitaria. |
| `cache`, `cache_locks` | Macro en `0001_01_01_000001_create_cache_table.rs:1`; FW `migrations.md:75-88`. | Conservar si se usa store database; no sustituir restricciones PG con un lock de caché. No borrar migraciones existentes por ahorro cosmético. Poder usar Redis no obliga a adoptarlo. |
| `jobs`, `failed_jobs` | Macro en `0001_01_01_000002_create_jobs_table.rs:1`; FW `queues.md:107-155`. | Usar inicialmente database queue para jobs. Son transporte/diagnóstico, no evidencia de aviso enviado ni registro de cálculo. No escribir manualmente payloads internos de `jobs` para eludir after-commit: acoplaría dominio al formato del framework. |
| `job_batches`, `job_batch_jobs` | Mismo macro; FW `queues.md:158-179`. | Retener como parte del starter. Uso opcional para progreso de lotes de jobs, no una segunda autoridad de importación/cobertura. Un backfill puede funcionar solo con `history_imports`. |
| `migrations` | Creada por el framework, FW `migrations.md:25-27,169-175`. | Conservar; audita cambios de esquema, no cambios de negocio. |
| `workflow_runs`, `workflow_steps`, `workflow_waits`, `workflow_resumes`, `workflow_attributes` | No hay migración local de workflows. FW `workflows.md:80-181`. | **No crear ahora.** Justificar solo por un procedimiento real que espere días/callbacks y necesite replay. No reutilizar workflow_steps como historial de medidas correctoras. |
| `features` | Macro opcional FW `migrations.md:82-88`. | No crear sin feature flags persistidos necesarios. |

Son **nueve tablas técnicas/base** contando users y migrations: users, sessions, cache, cache_locks, jobs, failed_jobs, job_batches, job_batch_jobs, migrations. No sumo cinco workflows inexistentes ni una tabla `notifications` automática: la propuesta de negocio anterior no viene proporcionada por ese macro de notificaciones.

Los workflows tampoco convierten la red en transacción: FW `workflows.md:404` advierte repetición del paso si cae tras el efecto externo, `:512-515` exige replay determinista y `:930` prescribe recuperación de despertares perdidos. Añadirlos aumentaría obligaciones, no eliminaría identidades/recibos/leases del dominio.

## 11. Incrementos pequeños y evolución sin destruir historia

### I. Captura trazable y consulta por cámara (13 tablas de §5.1)

Entrega coherente: fuente/sensor/cámara, mapas corregibles, original completo, deduplicación por identidad, recibo de lote, conflictos, correcciones explícitas, progreso de importación y salud de captura. Consulta cronológica muestra desconocidos y periodos sin evidencia **sin declarar cumplimiento ni duración sanitaria**. No almacenar todavía resultados o avisos que dependan de reglas sin decidir.

Este es el menor incremento que recomiendo para **capturar de verdad sin perder la capacidad futura de explicar los datos**. Quitar recibos/conflictos ahorra tablas y elimina recuperación verificable; quitar mapas revisionados vuelve a atribuir pasado a ubicación actual. `batch_readings` cuesta una fila por aparición de reporte en un lote distinto, pero permite explicar directo/histórico; un reintento idéntico no crea nuevas apariciones.

No hace falta guardar estados actuales duplicados de cada sensor, particionar, instalar extensiones, crear workflows o emitir una alarma para demostrar este incremento. Conservar todos los originales no implica que la captura previa a persistencia local del adaptador sea infalible.

### II. Recorrido, planes y actuaciones corregibles

Añadir §5.2 y recursos de incidencia/actuación de §5.4. Resolver precisión de movimientos, reparto, fase y criterio cámara/lote antes de activar sus validaciones y cálculos definitivos. Ya se puede consultar quién corrigió qué y por qué, y seguir una versión publicada sin recalcular contra la actual.

No descartar evidencia simultánea por ausencia de modelo de porciones. No habilitar reparto de cantidades con el modelo simple pretendiendo que ya valida conservación. Si se aprueba, migración aditiva para porciones y relaciones; nuevas revisiones declaran el nivel de precisión. Las antiguas no se reescriben.

### III. Cálculo reproducible y documentos sanitarios

Añadir §5.3, documentos/contexto, fijar políticas aprobadas y publicar cálculos por snapshot. Se completa la parte central sanitaria con originales consultables, desviaciones/desconocidos, actuaciones y emisiones revisables. Este incremento necesita escenarios de frontera y restauración, no solo una gráfica. Los metadatos y bytes se guardan juntos en PG.

### IV. Avisos con decisiones y resultados explícitos

Añadir §5.5 al aprobar canales/destinatarios/persistencia/repetición/recuperación/retroactividad. La decisión de notificar consulta resultados, pero no gobierna si existe o se conserva una desviación. Los mensajes históricos no se re-renderizan con límites o nombres actuales.

### Qué extensión sí admitiría después de medir

- Índices adicionales, vistas/caché de «actual» o resumen diario: tienen identidad de versión/avance, son reconstruibles y nunca sustituyen entradas/resultados/documentos emitidos.
- Almacenamiento externo de documentos: transición por copia verificada de bytes/hashes y prueba de recuperación conjunta; conservar original en PG hasta demostrar recuperabilidad. No elegir proveedor ahora.
- Particionado de lecturas: decidir por volumen/latencia/retención reales. PostgreSQL exige incluir clave de partición en UNIQUE/PK del padre particionado; particionar por observed_at rompe la unicidad global `(sensor,event_key)` y complica FK a readings. Evaluar registro de identidades no particionado o claves compuestas **antes** del cambio. No añadir ambos desde el día uno sin necesidad.
- No archivar borrando originales referenciados por manifiestos/documentos. Cualquier conservación/purga exige política del usuario, compatibilidad con reintentos y restauración. No se fija plazo sanitario por intuición.

## 12. Matriz de cobertura y verificación adversarial

**G-SQL**: restricción de base propuesta; **G-APP**: garantía condicionada a todos los escritores y validación/transacción; **P**: hipótesis de rendimiento por medir. Ningún escenario fue ejecutado en esta revisión de diseño.

| Requisito / ataque compartido | Datos y operación que lo cubren | Evidencia/prueba significativa |
|---|---|---|
| Dos reportes distintos, mismo valor y timestamp (REQ:19) | Identidad de reading independiente del contenido. | Insertar dos claves distintas con igual tiempo/valor: dos originales, dos vínculos; **G-SQL** de unicidad solo por identidad. |
| Reintento tras ACK perdido | Recibo UNIQUE source/batch; transacción A. | Matar proceso después de commit y antes de responder; repetir clave devuelve recibo y no nuevas filas/trabajo. Commit real, no fake sync. |
| Directo y recuperación del mismo evento | Mismo reading_id, dos batch_readings cuando hay identidad compartida. | Probar con identidad común; sin ella deben conservarse ambas y advertirse ambigüedad, no fusionar por hash. |
| Mismo ID, contenido contradictorio | ingest_conflicts y disposición, original inmutable. | Carrera de dos requests incompatibles: un original, conflicto durable, ningún DO UPDATE. Repetir conflicto no pierde payload. |
| Sensor cambia de cámara y llega lectura antigua | Mapa completo por revisión y tiempo observado. | Lectura de ayer recibida hoy usa tramo de ayer; datos previos a mapa quedan sin atribuir. Corregir mapa crea otro run. |
| Desconocido, avería y silencio (REQ:21,59,69) | raw_state/quality frente a source_health y resultados unknown. | Fixture `unknown`, `unavailable`, texto vacío y silencio sin fila: cuatro evidencias distintas; heartbeat sano no prueba sensor sano. |
| Plan nuevo después de desviación (REQ:37,70) | Phase FK a versión y requisito/run fijados. | Publicar otra versión: mismo informe/bytes/límites originales; nuevo cálculo solo cambia si cambia aplicación/política explícitamente. |
| Corrección retroactiva de movimiento (REQ:47,78) | lot_revision nueva, stays versionados, work_request. | Traslado 10:00 corregido a 11:00: revisar solo exposición afectada, guardar ambas revisiones, actor/motivo, runs y documentos. |
| Lote simultáneo/dividido (REQ:29,86) | Estancias admitidas; precisión limitada y resultado ambiguo. | Dos estancias solapadas se conservan; no aplicar exclusión accidental ni afirmar conservación de cantidades. Tras decisión, prueba específica de porciones. |
| Frontera exacta de fase/cámara | Intervalos semiabiertos; cálculo por fronteras. | Medición exactamente a las 10:00 pertenece al tramo que empieza, no a ambos; también probar DST y precisión fuente inferior a la requerida. |
| Atrasados unen/separan episodios | Nuevo run y tramos; expediente enlaza resultados específicos. | Una lectura rellena hueco y divide un episodio: original consultable; ningún envío por mero replay; identidad del expediente no desaparece. |
| Informe ya emitido (REQ:47,74,78) | Document BYTEA/version/cadena/run. | Corregir después, descargar ambos, comparar hashes y contenidos, motivo y predecesor. No usar mismo ID con bytes nuevos. |
| Fallo commit→enqueue | work_requests/imports/deliveries pendientes. | Detener antes de dispatch; recuperador crea/procesa trabajo exactamente idempotente a nivel local. No inferirlo de after_commit. |
| Dos workers sobre intervalo | Clave de run, lease y publicación con fencing. | Worker A pierde lease, B completa, A vuelve: A no puede publicar/modificar B ni avisar dos veces. Captura continúa sin lock global. |
| Aceptación de proveedor con respuesta perdida (REQ:55) | Intento running→unknown y conciliación separada. | Transporte de prueba acepta y corta conexión; sin recibo final no mostrar delivered ni reintentar sin política. |
| Backfill grande mientras entra live | Chunks masivos, colas/turnos/pools acotados. | **P**: medir p95/p99 ACK live, crecimiento de cola, drenaje y locks con red/PG reales. Criterio de capacidad lo fijan volumen/frecuencia/autonomía acordados, no cifras inventadas. |
| Archivo/borrado de entidades | FKs RESTRICT + retiro operativo. | Borrar catálogo referenciado debe fallar; archivarlo conserva consultas/documentos. Actor preservado aunque usuario ya no pueda entrar. |
| Archivo emitido perdido/sustituido | BYTEA/hash/longitud; mismos backups PG. | Restaurar en entorno aislado y verificar hashes/contenidos, FK y consulta de revisión anterior. Alterar bytes debe detectarse; hash solo no recupera lo perdido. |
| Algoritmo cambia | algorithm_version/policy/manifiesto/run y documento. | Ejecutar versiones distintas sobre mismos inputs: dos runs; recuperar original sin nuevo render; verificar disponibilidad de implementación antigua para replay. |
| Crecimiento y conservación | Índices mínimos, FK a inputs, no partición prematura. | EXPLAIN con distribución real, tamaño de índices/WAL/TOAST; ensayo de alternativa particionada manteniendo dedupe/FK antes de adoptarla. **P**, no capacidad ya acreditada. |
| Actuación corregida (REQ:73,78) | action_key + V, registrador/ejecutor/responsable distintos. | Cambiar fecha/resultado: consulta muestra original/corrección/motivo; documento previo sigue con actuación entonces seleccionada. |
| Conocimiento registrado vs snapshot emitida | Consulta por recorded_at frente a manifiesto explícito. | Transacción A obtiene ID/hora y demora commit; B congela run y confirma antes. A no puede aparecer retroactivamente en inputs de B. |

### Ataques concretos contra mi propia propuesta

1. **«He simplificado el itinerario y he perdido el reparto».** Es cierto: las estancias sin porciones no prueban cantidad/procedencia. El esquema conserva la simultaneidad como evidencia y bloquea interpretaciones concluyentes, pero no satisface un futuro requisito de reparto hasta extenderlo. No presentar esto como soporte completo de splits. REQ:29 no autoriza a decidirlos.
2. **«Treinta y seis tablas no son pocas».** Correcto. El criterio es coste de comprender/escribir, no el número solo. Hay 13 tablas iniciales, sin handlers autónomos para cada hijo, y una transacción de ingesta por lote. Se eliminan autoridades duplicadas, estados actuales de negocio, event ledger, historiales genéricos, tabla de episodios, tablas de políticas reutilizables y workflows. Si se exige implementar las 36 a la vez antes de capturar una lectura, la propuesta estaría mal aplicada.
3. **«Un UPDATE SQL puede introducir un mapa solapado».** Con permisos append-only no puede editar el mapa sellado, pero un escritor SQL privilegiado podría insertar una revisión inválida si solo hay validación de aplicación. **No-solapamiento no es G-SQL en la base propuesta.** Para exigir esa garantía a escritores arbitrarios, añadir EXCLUDE por mapping_revision con extensión comprobada o trigger de validación; probar también inserción de hijos después del sellado. No declarar que UNIQUE de revisión basta.
4. **«El manifiesto es casi otra copia de la tabla de lecturas».** Guarda FK, no payload, pero puede ser voluminoso si se calcula cada segundo o se emiten miles de informes solapados. No materializar runs ilimitados por cada lectura. Agrupar trabajo y fijar ventanas a partir de necesidades acordadas; medir. Si eso no basta, introducir conjuntos de entrada compartidos/inmutables con una prueba de equivalencia, no cambiar a `MAX(id)`.
5. **«El documento en BYTEA saturará PostgreSQL».** Posible con documentos muy grandes/frecuentes y copias de seguridad pesadas. Es una hipótesis medible. La ventaja inicial es atomicidad/restore conjunto. No almacenar imágenes/adjuntos masivos ajenos a requisitos. Migrar después a contenido direccionado/verificado sin destruir revisiones.
6. **«La última revisión publicada no es la última que se conocía».** Un número de revisión ordena un recurso bajo bloqueo; no es reloj global. La consulta por recorded_at tiene limitación declarada. Solo la membresía sellada prueba qué entradas utilizó un run. No existe aquí garantía universal de reconstrucción de toda pantalla histórica.
7. **«Una cadena con previous_id puede cruzarse a otro lote».** La FK sola permite eso. Exigir trigger o validación bajo bloqueo de propietario y UNIQUE de sucesor; para mayor defensa, FK compuesta sobre `(propietario,previous_id)` en tablas con propietario único. En sujetos XOR se valida rama completa. Probar intento malicioso de predecesor ajeno antes de dar trazabilidad por garantizada.
8. **«Un lease vencido implica que el efecto no ocurrió».** Falso para red. Fencing protege escritura PG, no deshace aceptación externa. Intento persistido antes de enviar y unknown al perder certeza; identidad idempotente de proveedor solo si existe. El mismo diseño debe resistir worker congelado que se reanuda después de reclamar otro.
9. **«El criterio JSON de cálculo vuelve a ser flexibilidad especulativa».** Riesgo real. Debe ser un struct/version concreto con solo parámetros de algoritmos implementados, sin DSL ni referencias de negocio escondidas. Se aceptan JSON tipados para un contrato cerrado; los planes/fases/ubicaciones/actores siguen con FK. Un parámetro nuevo cambia schema/version y no reinterpreta runs anteriores.
10. **«El ACK con conflictos puede romper el cliente HA».** Sí: requiere contrato versionado y prueba con el adaptador. No reutilizar un 200 antiguo que el cliente interpreta como aceptación íntegra. Si no se puede actualizar, conservar el recibo del rechazo completo y sus evidencias y no avanzar el cursor de aceptación; habilitar el modo granular después.
11. **«Se ha corregido una fecha y el query por sensor original no la encuentra».** El índice y el selector deben unir originales sin corrección con últimas correcciones por fecha/serie efectiva. No basta COALESCE después de filtrar originales. Probar datos que entran y salen del periodo por corrección y que cambian de serie; invalidar ambos ámbitos.
12. **«Un cálculo antiguo terminó al final y parece actual».** El orden de finalización no es frescura. No hay puntero current que lo autorice. La UI y la elección de revisión comparan causa/solicitud/inputs y pendientes; ante concurrencia sin orden total muestran revisiones explícitas en vez de un veredicto actual falso. Si se requiere publicación automática única, añadir generación por ámbito y CAS con definición previa del ámbito.

## 13. Rendimiento: hipótesis, no garantías

Las restricciones dan identidad y referencias; **no dan throughput suficiente**. La evidencia de R2:185-199 explica por qué no basta una prueba de Store con ACK instantáneo.

- Camino caliente: validar un lote, insertar en bloque originales/vínculos/conflictos, un recibo y una solicitud de cálculo. No cargar relaciones por lectura ni disparar un listener/job por fila. El número de parámetros limita chunk SQL (FW `database.md:304-329`), pero chunk técnico no cambia el límite de atomicidad del lote aceptado.
- Mantener inicialmente PK/UNIQUE de identidad e índice temporal por sensor. No crear GIN sobre todos los payloads ni índices sobre cada columna «por si acaso». Leer ventanas con orden determinista; comparar planes EXPLAIN antes de añadir BRIN/particiones.
- Separar turnos/colas de captura, backfill, cálculo y envío; fijar concurrencia y presupuesto de pool. Eso mejora justicia, **no garantiza** independencia física si comparten CPU, disco y PostgreSQL. Medir que el drenaje de histórico no detiene ACK live bajo el volumen objetivo.
- Las transacciones de snapshot/manifiesto y las revisiones completas tienen coste. Evitar snapshots de horas y cursores abiertos durante render/red; una consulta streaming mantiene conexión ocupada (FW `database.md:630-645`).
- Las solicitudes pueden coalescerse para rendimiento, pero no perder la unión del impacto ni marcar trabajo nuevo como hecho por una ejecución vieja. La primera implementación puede recalcular de más antes de optimizar de forma insegura.
- No se fijan aquí tasa de muestreo, número de sensores, autonomía offline, SLO ni partición mensual: no están acordados. Deben medirse también almacenamiento de originales, vínculos/manifiestos, índices, WAL y backups, no solo filas/segundo.

## 14. Decisiones del usuario que siguen abiertas

1. **Recorrido:** división, simultaneidad, cantidades/unidades, precisión física de movimientos y tratamiento de datos históricos solo por día. Si hay mezclas, distinguir dentro del lote de mezcla entre lotes. La implementación antigua no autoriza ninguna de ellas.
2. **Criterio:** relación cámara/lote, conflictos entre sus planes, si existe consigna operativa distinta de exigencia sanitaria y cómo se aprueban manuales. No elegir intersección, último cambio ni prioridad por ámbito.
3. **Fases:** avance manual/automático/mixto, reloj de edad o estancia y zona temporal; las fases almacenadas no deciden eso.
4. **Medición:** sensores elegidos/combinados, desacuerdos, unidades/precisión y relojes anómalos; simultáneos con distinta observación no se ordenan físicamente por ID arbitrario.
5. **Cobertura:** cuánto representa una lectura, invalidación, periodos desconocidos y tratamiento de límites exactos. Ningún intervalo sin evidencia debe convertirse en conforme por falta de alarma.
6. **Gestión:** quién registra, ejecuta, se responsabiliza, valida y emite; cómo se corrigen resultados y qué significa retirar/sustituir un registro. No se inventa flujo de aprobación legal.
7. **Avisos:** destinatarios/canales reales, persistencia/repetición/recuperación, acuse, conciliación y tratamiento de atrasados/recalculados. No deducir personas a partir del nombre de un servicio HA.
8. **Conservación/recuperación:** horizontes de retención y reintento, exportación, acceso a archivos y objetivos de restauración. No seleccionar ley, certificación o plazo. Hash e inmutabilidad lógica no sustituyen esa decisión.

Estas preguntas bloquean **interpretaciones y ciertas operaciones**, no la captura íntegra de originales ni el diseño de identidades, revisiones, FK, recibos y documentos inmutables.

## Recomendación final para la síntesis

Adoptar el patrón **recurso estable → revisiones explícitas → cálculo con entradas fijadas → documento inmutable**, con originales de sensor independientes de ubicación y transacciones masivas PostgreSQL. Usar Laravel Rust 0.2.0 de forma directa: builder/modelos para CRUD, SQL PG parametrizado para temporalidad/manifiestos, jobs para trabajo asíncrono y filas pendientes recuperables para cubrir commit→enqueue.

No aprobar todavía una precedencia de planes, reparto, cobertura, algoritmo de sensores o política de avisos. No llevar a producción un veredicto de cumplimiento mientras esas decisiones estén indeterminadas. Sí se puede comenzar por captura trazable con capacidad de evolución, conservando desde el primer día lo que después no se puede recuperar: identidad, literal original, tiempo observado/recibido, ubicación históricamente acreditada y quién corrigió qué, cuándo y por qué.
