# Síntesis de los seis revisores: aplicación anterior y propuesta PostgreSQL

## 1. Resultado y alcance

**Decisiones de negocio más recientes:** relevo de cámara al lote más antiguo restante y reinicio al vaciarse; planes con mínimos/máximos de temperatura/humedad y reglas de desviación permitida/sostenida en horas; excepción manual hasta siguiente cambio programado; cronología de lote por fecha asignada y días, sin horas. Ciclo de incidencias pendiente; detalle sanitario/avisos aplazado. Ingesta de los reportes reales de HA con recepción y procesamiento durables trazados. El resumen vigente y el alcance exacto están al principio y al final de `requirements.es.md`; prevalecen sobre las preguntas abiertas de esta síntesis histórica. No se han implementado estas reglas.

**Regla de entrada confirmada posteriormente:** si la cámara estaba vacía, adopta los días de curación del lote entrante y aplica la consigna programada correspondiente de su plan. Si estaba ocupada, el entrante no cambia la consigna; cuando la aplicada queda fuera de la consigna natural que le correspondería al entrante, se generan incidencias para ese lote/porción. Se compara consigna prevista con aplicada, independientemente de las mediciones. Esta decisión resuelve las alternativas de entrada descritas más abajo; las reglas completas de evolución y de salidas quedan por concretar. Referencia: última sección de `requirements.es.md`.

**Última precisión, que prevalece sobre las actualizaciones anteriores:** cada cámara impone un plan de consignas distinto y un lote puede ocupar varias cámaras, con traslados frecuentes durante su proceso. La aplicación histórica del plan debe quedar vinculada a la estancia/porción y a su versión; un único plan fijo del lote no representa ese recorrido. Está pendiente definir cómo se determina la fase al entrar o regresar a una cámara para tratar posibles regresiones. No confundir un único tipo de plan (consignas y días entre cambios) con una única definición para todas las cámaras. Véase la última aclaración de `requirements.es.md`.

**Corrección vigente del usuario:** el único concepto de plan es **un plan de consignas con los días entre cada cambio**. Todo lote adquiere un plan de ese tipo. Las alternativas de esta síntesis sobre planes/requisitos sanitarios independientes o planes autónomos de cámara son antecedentes de diseño descartados por esta aclaración, no decisiones vigentes. La formulación autoritativa está al final de `requirements.es.md`. El esquema deberá simplificarse conforme a ella antes de implementarse.

**Actualización posterior:** el usuario ha confirmado conservar la división en porciones, cantidades y procedencias, incluida la ocupación simultánea. Las alternativas simples sin reparto de esta revisión ya no bastan para el modelo inicial de recorrido. La elección entre evaluación del requisito de lote y consigna de cámara sigue pendiente de explicación y decisión. El resto del documento conserva el contraste realizado antes de esa confirmación.

**Aclaración posterior sobre consignas:** el usuario establece que una consigna manual que se aparta del plan debe generar un registro de **desviación de consigna respecto al plan aplicable al lote**. Ese hecho no debe confundirse con una temperatura medida ni esperar a que el sensor alcance la consigna. La propuesta debe contemplar esa evaluación de configuración además de conservar las mediciones; las reglas completas de desviaciones medidas y avisos siguen pendientes. Véase la aclaración en `requirements.es.md`.

**Aclaración posterior sobre el modelo:** todo lote adquiere un plan y se referencia por sus días de curación; cada cámara impone sus consignas, diferentes según cámara. Por tanto, las alternativas anteriores sobre asignar indistintamente planes a cámaras o lotes no constituyen la decisión vigente. Debe concretarse la relación plan/día/cámara y la coexistencia de lotes, preservando la distinción entre consigna y medición. La formulación literal y su alcance están en `requirements.es.md`.

**La aplicación anterior coincide parcialmente con la descripción acordada. El núcleo de conservación e informes sanitarios requiere capacidades nuevas.** La recomendación es una base PostgreSQL relacional, con originales conservados, revisiones explícitas por recurso, cálculos con entradas fijadas y documentos emitidos que no se sobrescriben.

Se completaron exactamente **seis subagentes**, en dos fases consecutivas: los tres de diseño comenzaron después de terminar los tres de auditoría. Los diseñadores recibieron el mismo texto de requisitos, los tres informes anteriores y escenarios adversariales comunes. Sus propuestas fueron independientes; esta síntesis resuelve sus desacuerdos, no afirma que hubiera una segunda ronda de debate entre ellos.

La referencia funcional es [requirements.es.md](requirements.es.md), incluida la ampliación sobre conservación histórica y registros sanitarios. Este documento es una **recomendación para discutir**, no aprobación de reglas pendientes ni esquema implementado. El trabajo guardado es documental; los informes distinguen inspección de código, observación de producción y garantías todavía por demostrar.

### Informes completos

| Revisor | Informe | Enfoque |
|---|---|---|
| 1 | [01-live-model-history.md](01-live-model-history.md) | Lotes, movimientos, planes e historia |
| 2 | [02-live-ingestion.md](02-live-ingestion.md) | Ingesta, Home Assistant y recuperación |
| 3 | [03-live-sanitary-records.md](03-live-sanitary-records.md) | Desviaciones, actuaciones, informes y avisos |
| 4 | [04-design-temporal-integrity.md](04-design-temporal-integrity.md) | Integridad temporal y reproducibilidad |
| 5 | [05-design-ingestion-reliability.md](05-design-ingestion-reliability.md) | Concurrencia, custodia durable y capacidad |
| 6 | [06-design-maintainability.md](06-design-maintainability.md) | Sencillez, evolución y compatibilidad real del framework |

## 2. Qué había realmente en la aplicación anterior

Los revisores comprobaron que `/api/health` declaraba el commit local auditado **`98debc317c9346697382e0fa581f958003c3bfbd`**. Esto vincula el análisis al despliegue observado; no demuestra que cada funcionalidad del código estuviera configurada o utilizada. Las observaciones de producción pertenecen al momento documentado por los informes y no se han vuelto a medir durante esta síntesis.

| Función de la descripción | Evidencia anterior | Consecuencia |
|---|---|---|
| Temperatura/humedad e histórico | Lecturas materializadas, identidad por reporte, reintentos y confirmación durable | Conservar estos objetivos; corregir fronteras de identidad, literal y cobertura |
| Todos los reportes distintos, incluso iguales | Se preservan mientras son capturados; la saturación puede retirar suscripciones; Recorder no repone lo que nunca conservó | No afirmar captura integral por disponer de una recuperación histórica |
| Estado original del sensor | Algunos estados no numéricos quedan reducidos a `invalid/null` | Guardar el literal y separar su interpretación |
| Ubicación histórica de sensores | Primera asociación con histórico desde epoch | No atribuir una ubicación anterior sin evidencia |
| División y movimientos de lotes | Porciones, simultaneidad, procedencias y mezclas dentro de un lote implementadas | Es una capacidad real anterior; conservarla en el nuevo requiere decisión explícita |
| Momento del traslado | Fecha diaria convertida a 23:59:59 local; alta inicial al cierre del día siguiente | No confundir convención contable con hora física conocida |
| Planes y fases | Publicaciones y revisiones privadas; regla por cámara y edad del lote | Hay historia útil, pero las reglas no equivalen a un modelo universal de fases |
| Consigna de cámara | Intersección de requisitos, propuesta, confirmación y prevalencia manual | Distinguir exigencia del lote de consigna efectiva; no heredar precedencia automáticamente |
| Detección | Detector live; histórico y lecturas con más de 30 s de retraso no lo hacen avanzar | Hace falta evaluación retrospectiva para exposición sanitaria |
| Incidencias y actuaciones | Notas, responsables, tareas e historia; correcciones desiguales según recurso | Añadir medidas correctoras explícitas y corrección de sus resultados |
| Informes por cámara/lote/periodo | No encontrados en las superficies inspeccionadas | Capacidad nueva, no simple exportación del detector live |
| Emisiones y revisiones sanitarias | No encontrados documentos emitidos con identidad, revisiones y entradas fijadas | Diseñar conservación documental desde el comienzo de esa función |
| Avisos | Reglas, mensajes congelados, entregas e intentos implementados | Aprovechar separación conceptual; aceptación no acredita recepción humana |
| Configuración sanitaria activa | En las consultas: reglas vacías y cero condiciones ambientales en 38 ubicaciones examinadas; sin incidencias/avisos en las proyecciones consultadas | No afirmar que ya existía un circuito sanitario operativo completo |

Fuentes principales: R1 §§4–7; R2 §§3–10; R3 §§2–6. Las 38 ubicaciones incluyen almacenes/terminal y archivadas: **no son 38 cámaras activas**. Las pruebas escritas inspeccionadas no equivalen a pruebas ejecutadas contra producción. R1 sí describe una comprobación aislada de restricciones SQLite, de alcance limitado.

## 3. Acuerdos y desacuerdos resueltos

| Tema | Contraste | Recomendación de esta síntesis |
|---|---|---|
| Historia | Los tres separan originales, correcciones, resultados y documentos | Adoptar esta separación como núcleo |
| Orden global de conocimiento | R4 propone contador bloqueado por centro; R5/R6 fijan entradas por instantánea consistente | **Instantáneas y manifiestos por cálculo.** Evitar bloqueo global en recepción. No prometer reconstrucción de toda la aplicación en cualquier instante arbitrario |
| Datos numéricos | R4/R5 prefieren NUMERIC; R6 propone DOUBLE PRECISION finito | **NUMERIC para valores normalizados y límites**, con literal original. Precisión/escala según contrato y rendimiento por medir. Decimal exacto no convierte al sensor en físicamente exacto |
| Identificadores | R4 prefiere UUID; R5 mezcla; R6 BIGINT | **BIGINT interno**, coherente con starter; identidades de fuente y comandos aparte. UUID cuando se genere identidad distribuida. Ninguno da orden de commit |
| Recepción contradictoria | R4 favorece rechazo del lote conservando evidencia; R5/R6 custodia atómica con incidencias por elemento | Preferir **custodia explícita de todos los elementos**, incluidos conflictos/cuarentena, con recibo detallado. Requiere contrato versionado del adaptador; si no lo comprende, no cambiar unilateralmente el significado del ACK |
| Normalización | R6 incluye interpretación inicial en reading; R5 desacopla evidencia e interpretación | Separar **identidad, evidencia recibida e interpretación**. La custodia no espera atribución a cámara ni evaluación sanitaria |
| Trabajo pendiente | R4 genérico; R5 ledger por lote; R6 unión cerrada de causas | Una tabla inicial **`work_requests` con causas FK tipadas**, incluida recepción por lote; evitar dos colas propias que hagan lo mismo. Separar por tipo solo si perfiles/etapas lo justifican |
| Lotes | R4/R5 porciones y operaciones; R6 estancias sin cantidades | Modelo **condicionado a decisión de división/procedencias**. No llamar completo al esquema simple si se exige mantener el reparto anterior |
| Desviaciones | R4/R5 episodios persistidos; R6 solo tramos atómicos | Tramos como evidencia base; **resultados de desviación por ejecución** para vincular expedientes y mostrar sus revisiones. Nunca ID eterno inferido por proximidad |
| Estado actual | R4/R5 usan cabeceras/punteros; R6 evita derivados inicialmente | Última revisión por recurso para catálogos; estado técnico y generación por ámbito para trabajos. Añadir cachés/punteros de negocio solo con necesidad concreta |
| Documentos | Los tres recomiendan bytes en PG al principio | Guardar **bytes exactos y contexto** en PG para documentos de volumen moderado; medir tamaño. Externalizar después con conservación/restore coordinados |
| Particiones y workflows | Coinciden en no añadirlos por defecto | Evaluarlos cuando volumen/procedimiento los justifiquen |

No se adopta una propuesta completa por votación ni se suman todas sus tablas. R6 ofrece una base legible, R5 resuelve mejor custodia/concurrencia y R4 aporta comprobaciones esenciales de sellado, historia y vínculo de resultados.

### Ajustes necesarios al esquema compacto de R6

1. Identidad de fuente con continuidad/época explícita para reinicios y restauraciones que reutilicen IDs.
2. Los manifiestos deben fijar también conflictos, cuarentenas y estados pendientes relevantes; solo enumerar lecturas válidas no explica toda la evidencia disponible.
3. Un detector necesita despertares durables por caducidad/fase aunque no llegue otra lectura.
4. Publicación de resultados actuales por generación/causa; orden de finalización insuficiente.
5. Si se exigen porciones, cantidades y procedencias, incorporarlas antes de admitir movimientos parciales.
6. El contexto documental debe conservar el estado exacto de avisos incluido, no consultar después una fila operativa modificable.

## 4. Mapa lógico recomendado

Los nombres siguientes unifican las propuestas para discutirlas. Son tablas o familias de detalle identificadas, **no DDL definitivo**. Los campos listados son principales; los informes contienen alternativas detalladas de tipos y restricciones. El número final depende especialmente de porciones, fases/consignas y seguimiento de recuperación.

### A. Identidad, originales y recepción

| Tablas | Datos principales | Regla esencial |
|---|---|---|
| `actors` | Tipo persona/integración/sistema, usuario opcional, identidad histórica | Registrador distinto de responsable/ejecutor; retirada de acceso conserva atribución |
| `sources`, `source_epochs` | Instalación, continuidad de IDs, contrato de identidad, predecesora | Rotar token no cambia fuente; restaurar contador puede exigir otra época |
| `chambers`, `sensors` | Código/nombre/archivo; fuente, entidad y magnitud | Sensor es una serie; cámara no forma parte de identidad de reporte |
| `sensor_mapping_revisions`, `sensor_mapping_intervals` | Sensor, revisión, predecesora, autor/motivo; cámara y periodo | Cada revisión fija el calendario completo conocido; antes del mapa no inventar ubicación |
| `ingestion_batches`, `ingestion_batch_items` | Clave de lote de transporte, recepción, cuerpo contractual, hash, recibo; ordinal y disposición | Custodia de todos los ordinales en una transacción; lote de transporte distinto de lote de producción |
| `source_reports` | Sensor/entidad, época, namespace, ID fuente, primer recibo | UNIQUE de identidad, nunca valor/fecha/cámara |
| `report_evidence` | Reporte, payload literal, estado/unidad, timestamp fuente, precisión, hash y versión de canonicalización | Variantes incompatibles se conservan; no gana silenciosamente la primera ni la última |
| `observation_versions` | Reporte/evidencia, revisión, tiempo efectivo, valor NUMERIC, unidad, calidad, parser, autor/motivo | Interpretación corregible sin tocar evidencia; estado pendiente/disputado visible |
| `ingestion_conflicts` | Recibo, elemento/reporte si conocido, cuerpo contradictorio, tipo, recepción | También registra reutilización incompatible de clave de lote; resolución motivada queda versionada |
| `capture_events`, `history_imports` | Pausas/errores/heartbeat; rango, fuente, cursores y progreso por etapa | Conexión activa y máximo timestamp no prueban cobertura |

Si una importación paraleliza páginas, materializar `recovery_pages` y su vínculo a batches antes de avanzar una frontera confirmada: un cursor único mutable no basta para ACKs fuera de orden. Los intentos idénticos no necesitan duplicar indefinidamente el payload; la procedencia de un evento visto en varios lotes sí se conserva.

### B. Lotes, planes y contexto histórico

| Tablas | Datos principales | Regla esencial |
|---|---|---|
| `lots`, `lot_revisions` | Identidad, ficha, revisión, código, fecha/instante, precisión, zona, autor/motivo | Código único solo si se acuerda; revisión anterior consultable |
| `lot_stays` | Revisión de lote, identidad de estancia, cámara, entrada/salida y precisión | Calendario completo por revisión; no inferir hora física de una fecha |
| `lot_portions`, operaciones y procedencias — condicionadas | Cantidad/unidad, origen, consumo/división y relación de porciones | Si se mantiene reparto, validar conservación y dependencias; estancias quedan ligadas a porción. No mantener dos autoridades editables de movimiento/estancia |
| `plans`, `plan_versions`, `plan_phases`, `phase_limits` | Catálogo, publicación, fases, magnitud/unidad y límites | Publicación sellada; cambio crea versión nueva; fases referencian su versión |
| `requirement_revisions`, `requirement_intervals` | Sujeto cámara **o** lote, revisión, fase exacta, periodo y procedencia | FK y sujeto exclusivo; revisión fija criterio histórico, sin inventar precedencia |
| Historia de consignas — condicionada | Propuesta/confirmación/manual, límites, vigencia, actor y causa | Incorporar si se conserva esa operativa; no confundir con obligación sanitaria del lote |

Antes de resolver división no se impone exclusión «un lote, una cámara». Antes de resolver fases no se programa edad global, estancia ni avance manual por defecto. Si se permiten criterios simultáneos se distinguen sus bases de evaluación, sin mezclarlos en un único campo «correcto».

### C. Trabajo durable, cálculo e incidencias

| Tablas | Datos principales | Regla esencial |
|---|---|---|
| `work_requests` | Causa FK tipada, clave idempotente, estado, intentos, disponibilidad, lease/token | Se crea junto al hecho; job Laravel solo acelera ejecución; recuperación por pendientes |
| `evaluation_scopes`, `evaluation_requests` | Sujeto/magnitud/base, periodo afectado, generación, avance y próximo deadline | Coalescer sin perder invalidaciones; un trabajador antiguo no publica como actual |
| `calculation_runs`, `calculation_inputs` | Ámbito/periodo, algoritmo y política versionados, entradas exactas, sellos | Snapshot consistente al fijar entradas; cálculo fuera de transacción larga; referencias tipadas también a evidencia excluida |
| `evaluation_intervals` | Tramos, contexto, clasificación, límites y valores, duración conocida/desconocida | Separar conforme, fuera, desconocido y criterio no resoluble; cortar en fronteras relevantes |
| `deviation_results`, `deviation_links` | Ejecución, tramos/extremos/duración y correspondencias con resultados anteriores | Un recálculo crea IDs nuevos; enlaces muchos-a-muchos para división/fusión sin mover actuaciones |
| `incidents`, `incident_revisions`, `incident_findings` | Expediente estable, estado/responsable, resultados concretos vinculados | Resolución humana independiente de recuperación de temperatura |
| `action_revisions` | Identidad de actuación, versión, observación/medida, contexto, ejecutor/responsable, fechas, resultado | Corregir resultado completado crea revisión con motivo; registrador no suplanta ejecutor |

La política del cálculo se congela con esquema tipado y versión; tabla reutilizable de políticas solo si administración/uso compartido lo necesitan. Conservar código/build identificable si se promete reejecución del algoritmo. Para el primer cálculo histórico, periodo completo acotado y entradas de borde antes que mantenimiento incremental difícil de probar.

### D. Documentos y avisos

| Tablas | Datos principales | Regla esencial |
|---|---|---|
| `report_documents`, `report_context` | Familia/revisión/predecesora, run, emisor/motivo, bytes/hash, plantilla/zona, referencias y snapshot de contexto | Recuperar archivo exacto; revisiones de actuaciones/avisos fijadas; retirada no borra original |
| `notification_rule_revisions`, `notification_rule_targets` | Regla versionada, persistencia/repetición/recuperación, contenido y destinatarios | Regla de avisar no redefine qué fue una desviación |
| `notifications` | Decisión estable, causa concreta, mensaje congelado, regla | Nuevo ID de cálculo no significa automáticamente nuevo aviso |
| `notification_deliveries`, `delivery_attempts` | Destino/canal, pendiente/aceptado/fallido/incierto, intentos, recibo y conciliación | Intento antes de red; timeout tras posible aceptación queda incierto; no prometer exactamente una entrega |

Los adjuntos de actuaciones son una ampliación concreta si se solicitan: archivo retenido y vínculos a revisiones. Los documentos generados y sus entradas/resultado sí son parte central ya acordada. Un hash permite comprobar integridad; sin bytes recuperables no conserva el documento.

### Relaciones resumidas

```mermaid
flowchart TD
    S[Fuente y continuidad de IDs] --> R[Reportes y evidencia original]
    R --> V[Interpretaciones versionadas]
    B[Recibo del lote de transporte] --> R
    B --> W[Trabajo pendiente durable]
    M[Ubicación histórica del sensor] --> I[Entradas exactas del cálculo]
    V --> I
    L[Recorrido y porciones si se aprueban] --> I
    P[Plan publicado y criterio aplicado] --> I
    W --> C[Cálculo identificado y sellado]
    I --> C
    C --> E[Cobertura y desviaciones por revisión]
    E --> X[Expediente e intervenciones humanas]
    E --> N[Decisión de aviso y entregas]
    E --> D[Documento emitido inmutable]
    X --> D
    N --> D
    D --> DR[Nueva revisión documental conservando la anterior]
```

## 5. Restricciones, índices y fronteras transaccionales

### Convenciones recomendadas

- Instantes `TIMESTAMPTZ(6)`; zona IANA/fecha civil/precisión y literal fuente por separado. PostgreSQL no conserva el nombre de zona en timestamptz.
- Intervalos `[inicio, fin)`; lectura exactamente a salida pertenece al tramo siguiente si su precisión lo permite. Nulos expresan ausencia/desconocimiento conforme a contrato, no conformidad.
- `NUMERIC` para valores/límites; unidades explícitas y finitud validada. Mantener literal de valores imposibles o no numéricos; nunca perder originales por no caber en el modelo normalizado.
- FK históricas restrictivas. Predecesora y versión actual, si existe puntero, deben pertenecer al mismo recurso. UNIQUE de revisión y sucesor; autor, fecha y motivo de corrección.
- Sellado de cabecera **y todos sus hijos**: impedir UPDATE/DELETE y también inserción tardía de hijos. Las tablas de progreso/leases son mutables; no mezclar ese permiso con evidencia publicada.
- Índices iniciales: identidad fuente única; `(sensor_id, observed_at, id)` o equivalente sobre interpretación; propietario/revisión; calendario/revisión/inicio; pendientes/disponibilidad y leases vencidos. Toda desnormalización de sensor para índice debe mantener coherencia referencial.
- Exclusiones temporales dentro de una revisión cuando esté aprobada la regla de exclusividad. SQL PostgreSQL/`btree_gist` si conviene; alternativa bajo bloqueo de propietario con alcance de garantía explicitado. No aplicar exclusiones entre todas las versiones históricas.
- Sin purga automática de historia. Archivo operativo conserva referencias; una futura política de almacenamiento/retención debe incluir identidad de reintento, documentos y restauración.

### Operaciones que deben confirmarse juntas

| Operación | Una transacción | Fuera de esa transacción |
|---|---|---|
| Recepción | Originales/variantes + ordinales + conflictos + recibo + trabajo pendiente | ACK después del commit; normalizar/evaluar más tarde |
| Corrección | Revisión esperada, nueva versión e hijos, motivo/actor, trabajo de recálculo | Preparación costosa antes; cálculo después |
| Fijar cálculo | Entradas y contexto de una snapshot consistente + sello | Evaluar/renderizar tras liberar snapshot/conexión |
| Publicar resultado | Token vigente, resultados/sello, avance de generación atendida | Trabajo posterior permanece pendiente si apareció durante cálculo |
| Emitir | Revisión documental, bytes y contexto exactos | Render previo sobre entradas fijadas; no vuelve a elegir últimas versiones |
| Avisar | Decisión/mensaje/destino y entrega pendiente | Red tras registrar intento; resultado posterior, incertidumbre explícita |

Un proceso atrasado no puede publicar con token vencido. `MAX(id)`, `stored_at` y `completed_at` no son orden global de commit ni prueba de frescura. Ni snapshot ni manifiesto prueban que la fuente haya enviado todo: el informe muestra trabajo/evidencia pendiente y cobertura desconocida.

## 6. Laravel Rust: qué aporta y qué debemos implementar

Versión auditada: **0.2.0**. Documentación instalada consultada por los diseñadores; esta síntesis volvió a comprobar los puntos de bulk, timestamps, locks y after-commit.

| Mecanismo | Soporte |
|---|---|
| PostgreSQL, transacciones, Decimal, modelos/relaciones, bulk, FK/check/índices comunes | APIs documentadas del framework |
| `lock_for_update` y `skip_locked` | Nativos en `queries.md:927–966`; el protocolo de lease/fencing es propio |
| Dispatch dentro de transacción | Diferido hasta después del commit; fallo de enqueue no revierte datos (`queues.md:490–510`) |
| Inserts/upserts bulk | Omiten hooks y eventos (`models.md:1189`); crear trabajo e invariantes explícitamente |
| Timestamps | `timestamp()` genera TIMESTAMP (`schema.md:148`); DDL PG explícito para TIMESTAMPTZ, compatible con Timestamp (`database.md:587–594`) |
| NUMERIC | Compatible con `laravel::numeric::Decimal`; parsear literal decimal sin paso por float (`database.md:597–625`) |
| Sellado, ACL, triggers, exclusiones, aislamiento explícito | SQL PostgreSQL y lógica propia; no capacidades automáticas del ORM |
| Expedientes, revisión sanitaria, manifiestos y entrega histórica | Dominio de aplicación; no vienen resueltos por Notifications ni por tablas de jobs |

Conservar las nueve tablas base del starter: `users`, `sessions`, `cache`, `cache_locks`, `jobs`, `failed_jobs`, `job_batches`, `job_batch_jobs`, `migrations`. Son definiciones del starter/runner; no prueba de tablas ya creadas remotamente. Las cinco de workflows son opcionales y no se recomiendan inicialmente. PostgreSQL externo y Docker siguen siendo elecciones confirmadas; proveedor, conexión y dimensionamiento continúan pendientes.

## 7. Correspondencia con la descripción acordada

| Requisito | Respuesta del diseño | Condición pendiente |
|---|---|---|
| Conservar reportes, incluidos iguales y atrasados | Identidad fuente, originales, variantes y recibos | Contrato real de identidad live/Recorder y capacidad del adaptador |
| Diferenciar válido, error y ausencia | Literal + interpretación + eventos de captura + cobertura calculada | Regla temporal de representatividad |
| Recorrido por cámara/lote | Itinerarios versionados y contexto fijado | Hora de movimientos y división/procedencias |
| Planes completos e históricos | Publicaciones y aplicaciones revisionadas | Fases, precedencia y consignas |
| Desviaciones sanitarias retrospectivas | Cálculos identificados, tramos, resultados por ejecución | Algoritmo y reglas de sensores/cobertura |
| Actuaciones y correcciones trazadas | Revisiones con registrador, ejecutor, responsable, motivo | Campos y procedimiento que necesita el negocio |
| Informes e historia de emisiones | Bytes originales, entradas/resultado/contexto, cadena de revisiones | Qué constituye emisión y cuándo emitir con carencias |
| Avisos y estados | Regla, decisión, mensaje y destino congelados, intentos | Canales, destinatarios, repetición y hallazgos retrospectivos |
| Recuperación visible sin bloquear captura | Trabajo durable, etapas, cuotas y reservas live | Carga/autonomía medidas; recursos finitos compartidos |

## 8. Verificaciones que decidirán si el diseño funciona

Son criterios para la implementación futura, **no pruebas superadas**:

1. Dos IDs con mismo valor/hora permanecen distintos; un reintento no duplica; misma identidad contradictoria conserva ambas evidencias.
2. Caída antes/después de commit y pérdida de ACK/dispatch: recibo y pendientes permiten recuperación sin pérdida silenciosa.
3. Commit fuera de orden y worker con lease vencido: no se salta trabajo ni se publica resultado obsoleto como actual.
4. Cambio/corrección de sensor, traslado y fase: atribución por tiempo efectivo; documento anterior conserva exactamente sus entradas y bytes.
5. Datos tardíos unen/dividen desviaciones: expedientes, actuaciones y avisos anteriores conservan sus referencias originales.
6. Silencio sin más eventos: deadline durable recalcula desconocimiento tras reinicio; no mantiene conformidad indefinidamente.
7. Estado de envío incierto: no se inventa entrega ni se repite a ciegas; conciliación conserva procedencia.
8. Intentos de modificar originales, publicaciones o añadir hijos a un conjunto sellado fallan con el rol de ejecución.
9. Restaurar PG/documentos y descargar originales/revisiones con hashes y relaciones comprobables.
10. Carga live + backfill + informes: medir latencia de ACK, cola/edad, drenaje y conexiones. Capacidad y autonomía se acuerdan con medidas, no por usar Rust.

Las pruebas de concurrencia/crash requieren PostgreSQL real aislado y commits/procesos independientes; una prueba revertida con cola sync no demuestra esas fronteras. El buffer local y la recuperación tras restaurar un backup también forman parte de la garantía: si se pierden datos ya confirmados y el adaptador los purgó, PG no puede recrearlos.

## 9. Decisiones que conviene resolver primero

1. **¿Conservamos la división de lotes en porciones, cantidades y procedencias que sí tenía el anterior?** Esta respuesta decide el modelo de recorrido antes de implementarlo.
2. **¿Qué se evalúa: exigencia de lote, consigna confirmada de cámara o ambas por separado?** No asumir que una consigna manual cambia el requisito sanitario.
3. **¿Movimientos con hora real o con fecha diaria declarada?** Conservar incertidumbre cuando solo se conoce el día.
4. **¿Cómo avanzan fases y cuánto tiempo representa una lectura?** Incluir selección de sensores, huecos, empates y límites exactos.
5. **¿Qué contenido/procedimiento necesitas para emitir y corregir un registro sanitario?** Actuaciones, responsables, motivo y carencias visibles; no inventar certificación ni plazo legal.

Después: canales/destinatarios, carga y autonomía offline, objetivos de restauración y política de archivo. Estos temas se resuelven incrementalmente; no bloquean decidir cómo preservar originales.

## 10. Conclusión

La primera propuesta de tablas de esta conversación era insuficiente para la ampliación sanitaria: necesitaba revisiones de contexto, actuaciones corregibles, entradas exactas del cálculo y conservación real de documentos. La auditoría también muestra que **no basta replicar la configuración anterior** para obtener esas capacidades.

Recomiendo adoptar el núcleo **original → interpretación → contexto versionado → cálculo conservado → registro emitido**, con recepción por lotes y trabajo durable, sin bloqueo global de todas las publicaciones. El siguiente paso de negocio es decidir porciones y relación entre requisito de lote y consigna de cámara; a partir de ello puede cerrarse un esquema concreto por incrementos. La calidad del diseño se aceptará por las garantías y pruebas anteriores, no por llamarlo perfecto ni por fijar un número de tablas.
