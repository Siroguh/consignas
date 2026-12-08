# Revisión 3 — Desviaciones, incidencias, informes y evidencia sanitaria

## 1. Veredicto ejecutivo

**Paridad parcial de infraestructura y de gestión de incidencias; no hay paridad funcional con el sistema de documentación sanitaria descrito en `requirements.es.md`.** El servidor anterior implementa un detector configurable **live**, expedientes de incidencias, observaciones corregibles, tareas de calidad, notificaciones con contenido congelado, entregas con resultados explícitos y adjuntos privados con hash. No se ha encontrado un subsistema de informes ambientales por cámara/lote/periodo, cálculo retrospectivo de desviaciones, emisión de documentos con revisiones o conservación de sus conjuntos de entrada.

Además, en la instalación consultada **no estaban configuradas las condiciones ambientales ni las reglas de incidencias/avisos**. Existían lecturas, pero no incidencias, notificaciones, tareas ni evidencias en las vistas consultadas. La existencia de código y pruebas no demuestra que esas funciones estén operando en producción.

Conclusiones principales:

1. El detector evalúa condiciones de cámara con caducidad, persistencia, ventana móvil e histéresis; **no calcula una historia sanitaria completa de incumplimientos de cada lote**. Excluye la recuperación histórica y las lecturas live que llegan con más de 30 segundos de antigüedad.
2. **Hecho de condición, incidencia y aviso son conceptos separados**, correctamente modelados. Sin embargo, falta una entidad/resultados de desviación retrospectiva que reúna intervalo, extremos, límites históricos y lotes/porciones afectados.
3. Las incidencias admiten notas, responsable, resolución motivada y reapertura, con revisiones y atribución. No constituyen todavía un procedimiento estructurado de medidas correctoras con ejecutor, fecha efectiva, validación y corrección de resultados.
4. Se conserva el mensaje enviado a Home Assistant y la historia de intentos. **`Notification.status = sent` no acredita aceptación del proveedor; `Delivery.status = accepted` tampoco acredita recepción humana**, y puede proceder de conciliación manual.
5. Los adjuntos tienen garantías útiles frente a sustitución por la API, pero **un PDF adjunto no es un informe emitido por la aplicación**. Una carga confirmada nunca vinculada caduca a las 24 horas.
6. La historia de dominio y las proyecciones reconstruibles aportan trazabilidad; no prueban por sí solas inmutabilidad frente a operadores con acceso al almacenamiento, conservación legal, restaurabilidad completa ni certificación sanitaria.

## 2. Alcance, procedencia y método

- Referencia leída primero: `docs/research/requirements.es.md`, especialmente líneas 39–55 y 63–92; después `review-plan.md`. Se leyeron los `AGENTS.md` de la aplicación anterior y de las tarjetas. No se delegó trabajo.
- Código anterior: `/home/hugo/Projects/registros_camaras`, **commit `98debc317c9346697382e0fa581f958003c3bfbd`**. `git rev-parse HEAD` confirmó ese commit; `git status --short` no produjo entradas durante esta revisión. No se alteró el checkout.
- Tarjetas: `/tmp/opencode/registros-cards-main`, **commit `b566a4c696346d524b7b54b950fca6a40af5a18a`**, referencia v2.0.0 indicada para la revisión; commit comprobado. Se examinó su código/documentación, sin afirmar que el navegador tuviera cargado ese bundle exacto.
- Producción: `https://registros.villarroya.app`, consultas **GET** mediante una pestaña propia del navegador con sesión ya iniciada. No se exportaron credenciales, no se enviaron avisos ni se crearon registros. Las pestañas propias se cerraron.
- Captura alrededor de **2026-12-07 23:00–23:01 UTC**, ya 8 de diciembre en España peninsular. Los recuentos son una observación puntual, no una prueba de cobertura histórica continua.
- Los GET devolvieron `x-deployment-commit: 98debc317c9346697382e0fa581f958003c3bfbd`, concordante con el código local. El origen de esa cabecera está en `apps/api/src/worker.ts:58–75`. Es evidencia del commit declarado por el despliegue, no una atestación criptográfica del binario.
- Se inspeccionaron contratos, handlers, dominio, SQL, UI y pruebas existentes. **No se ejecutaron suites**: varias escriben fixtures, bases y artefactos; esta tarea permite escribir únicamente este informe. Las referencias a pruebas describen su contenido, no una nueva ejecución satisfactoria.

Salvo indicación de tarjetas o de la nueva referencia, las citas se refieren a la raíz anterior y al commit completo citado arriba. Para mantener legibles los rangos repetidos, `contracts/`, `domain/`, `db/` y `storage/` abrevian respectivamente `packages/contracts/src/`, `packages/domain/src/`, `packages/db/` y `packages/storage/`. `environment/conditions.ts` abrevia `packages/domain/src/environment/conditions.ts`. Las referencias por nombre de archivo se resuelven con este índice:

| Nombre abreviado | Ruta exacta |
|---|---|
| `condition-evaluation.ts` | `packages/domain/src/environment/condition-evaluation.ts` |
| `conditions.ts`, `conditions.test.ts`, `conditions-deadlines.test.ts` | Mismo nombre dentro de `packages/domain/src/environment/` |
| `incidents.ts`, `notifications.ts`, `deliveries.ts`, `events.ts` | Mismo nombre dentro de `packages/domain/src/` |
| `event-engine.ts`, `event-engine.test.ts` | Mismo nombre dentro de `packages/domain/src/`, salvo prefijo explícito de contrato/repositorio |
| `evidence-authority.ts`, `evidence.test.ts`, `decision-queries.ts` | Mismo nombre dentro de `packages/domain/src/` |
| `evidence.ts:118–120` y rangos de servicios/dominio | `packages/domain/src/evidence.ts` |
| `evidence.ts:25–40`, en el control SQL de historia completa | `packages/db/src/repositories/evidence.ts` |
| `environment-history.ts`, `environment.ts`, `decision-views.ts`, `operations.d1.test.ts` | Mismo nombre dentro de `packages/db/src/repositories/` |
| `delivery-transport.ts`, `delivery-transport.test.ts` | Mismo nombre dentro de `apps/api/src/` |
| `production/plans.ts`, `production/setpoints.ts`, `production/quality.ts` | Mismo nombre dentro de `packages/domain/src/production/` |
| `schema/event-engine.ts` | `packages/db/src/schema/event-engine.ts` |

Cada rango identifica líneas de esos archivos, no líneas de este informe.

### 2.1 Evidencia de producción, separada del código

| Consulta GET / observación | Resultado observado | Qué demuestra y qué no |
|---|---|---|
| `/api/health` | 200, `{"ok":true}`, commit concordante | La API responde; no verifica notificaciones ni integridad histórica. |
| `/api/event-rules` | `revision: 0`, `versions: []` | Libro de reglas autoritativo vacío en ese momento. |
| `/api/incidents?limit=1` | `items: []`, `nextBefore: null` | No había incidencias en la proyección consultada. |
| `/api/notifications?limit=1` | `items: []`, `nextBefore: null` | No había avisos en la proyección consultada. |
| `/api/events?eventType=ConditionStarted&limit=1` | Sin elementos | No aparece una activación de condición en ese índice. |
| `/api/events?limit=100` a las 23:01:06 UTC | 72 eventos, sin página siguiente: 36 `SensorAssignmentsChanged`, 36 `ConditionContextChanged` | El índice completo visible solo contenía configuración de sensores/contexto; no ensayos live de alertas ni entregas. |
| `/api/database/tables/locations?limit=100`, seguido de `/api/environment/locations/:id` para los 38 IDs | 38 respuestas 200; **cero condiciones configuradas**. Los 17 estados con revisión mayor que cero tenían `limits: null`, `nextAt: null`. | Consulta del estado autoritativo del detector, más fuerte que inferir configuración a partir de tablas vacías. Incluye almacenes/terminal y ubicaciones archivadas; no equivale a 38 cámaras activas. |
| Visor GET de `lots`, `operational_tasks`, `evidence_assets`, `evidence_history`, `decision_history`, `decision_views`, `application_events`, con `limit=1` | `total: 0` en cada tabla | No aporta casos sanitarios reales para validar el recorrido extremo a extremo. Las tablas son proyecciones, no toda la autoridad Domain. |
| Visor GET de `environmental_readings` y `event_index` | 8.457 lecturas; 72 eventos | Hay materialización de lecturas. El recuento no acredita continuidad, cobertura por lote ni calidad completa. |
| Página `/` | Cuenta, sesión iniciada, passkeys e integraciones; navegación de cuenta/base de datos | Coincide con la UI limitada documentada; no existe allí un panel de informes/incidencias. |

No se inspeccionó la configuración secreta del Worker ni se llamó al servicio HA `notify`. **La lista de destinos permitidos, los canales subyacentes a cada servicio y una aceptación real de proveedor siguen sin verificar.** El libro vacío y los detectores sin condiciones sí se comprobaron directamente.

## 3. Matriz frente a los requisitos

Leyenda: **implementado** = ruta real en código; **parcial** = existe una parte relevante pero no el resultado requerido; **ausente** = no se encontró en las superficies examinadas; **no demostrado** = falta evidencia de ejecución/configuración, sin inferir inexistencia universal.

| Requisito de referencia | Veredicto | Evidencia y límite |
|---|---|---|
| Identificar periodos fuera de rango, magnitud, inicio/fin, extremos, cámaras/lotes (41–43, 72) | **Parcial** | Condiciones live de cámara con eventos y `episodeId`; sin extremos ni lotes afectados en el hecho. `environment/conditions.ts:289–329`; `contracts/environment.ts:168–198`. No configuradas en producción. |
| Duración y huecos desconocidos (21, 43–45) | **Parcial** | Duración observada del detector, caducidad y límites de continuidad. No informe de cobertura del periodo. `condition-evaluation.ts:77–174,250–280`. |
| Comparar con plan/fase aplicable entonces (35–37) | **Parcial para este ámbito** | Detector usa consigna efectiva actual y referencias de revisión; no evaluación histórica por estancia y plan de lote. `production/plans.ts:68–78`; `conditions.ts:305–350,490–502`. |
| Incidencias diferenciadas de desviaciones/avisos (53, 72) | **Implementado parcialmente en el resultado global** | Eventos, clasificación y notificación independientes. Falta resultado retrospectivo de desviación. `contracts/event-engine.ts:96–138,157–205`; `incidents.ts:228–246`. |
| Observaciones, medidas correctoras, responsables y fechas (73, 78) | **Parcial** | Notas/acciones atribuidas, asignación libre y tareas tipadas. Sin entidad de acción correctora ni validación del responsable asignado; falta corrección de tarea completada. `incidents.ts:65–136`; `production/quality.ts:113–145`. |
| Informes por cámara, lote y periodo, incluyendo recorrido (45) | **Ausente** | No contrato/handler de informes ni agregación ambiental por lote. Los GET de lecturas/eventos son páginas de datos, no informes. `contracts/index.ts:74–89`; `contracts/environment.ts:200–208,282–292`. |
| Recalcular por lecturas tardías o movimiento corregido (47, 78) | **Ausente como cálculo sanitario retrospectivo** | El detector no acepta histórico ni retrocede; el plan reconcilia el estado operativo. `conditions.ts:490–524`; `condition-evaluation.ts:257–259`; `production/plans.ts:51–59`. |
| Conservar informe emitido y revisiones (47, 74, 78) | **Ausente** | No identidad de informe, revisión, emisión, sustitución, manifiesto de entradas o artefacto generado. Adjuntos R2 son otra capacidad. `contracts/evidence.ts:17–87`. |
| Reglas de aviso, destinatarios, canal, persistencia/repetición/recuperación (51–53) | **Implementado con límites; no configurado** | Persistencia en detector; reglas por tipo/sujeto/categoría; offsets de repetición y respuesta. Un transporte HA `notify`, no catálogo de personas/canales. `contracts/event-engine.ts:59–105`; `delivery-transport.ts:6–59`. |
| Pendiente, aceptado por proveedor, fallido (55) | **Implementado; no demostrado live** | Entregas con `pending/running/retry_wait/accepted/failed/unknown`, intentos e historia. No confundir con estado del aviso. `contracts/deliveries.ts:16–72`; `deliveries.ts:182–213`. |
| Conservar contenido e historia de avisos (74) | **Implementado a nivel de aplicación** | Mensaje renderizado al crear y guardado en cada entrega; historia de decisiones e intentos. `notifications.ts:109–170,421–437`; `decision-queries.ts:69–84`. |
| Corrección posterior con qué/quién/cuándo/por qué (78) | **Parcial y desigual por recurso** | Observaciones y cambios de lotes tienen motivo y vínculo/antes-después; no todas las acciones de incidencia lo exigen; no hay revisión de informe. `events.ts:80–114`; `contracts/lot-lifecycle.ts:36–65`; `contracts/event-engine.ts:157–178`. |
| Evidencia sanitaria duradera y consultable (65–82) | **Base útil, resultado incompleto** | Hechos, revisiones y adjuntos con hash; no prueba de retención/restore/WORM, ni paquete sanitario emitido. `evidence-authority.ts:93–129,146–203`; `storage/src/index.ts:5–28`. |

## 4. Desviaciones: semántica real del detector

### 4.1 Entradas, contexto y umbrales

API: `GET /api/environment/locations/:id` devuelve estado; `POST .../conditions/:ruleId` configura la condición; `POST .../condition-preview` previsualiza umbrales. Contrato: `packages/contracts/src/environment.ts:117–198,257–262,288–298`.

- Una condición especifica magnitud, dirección, umbral absoluto/porcentual, desviación, histéresis, caducidad entre 1 y 3.600 segundos y recuperación; evaluación inmediata, continua o móvil. La ventana y duraciones tienen máximo de siete días (`contracts/environment.ts:114–147`).
- El rango base es la **consigna efectiva de cámara**. `PlanExecution` envía `chamber.effective`; si hay consigna manual envía `planDeviations: null` (`production/plans.ts:68–78`). Las condiciones cuyo `thresholdSource` es `plan` pasan a desconocido si no pueden resolver el margen o la histéresis excede ese margen (`conditions.ts:135–160`). Una consigna manual no debe asumirse automáticamente equivalente a los requisitos históricos de cada lote.
- El cálculo de cámara combina requisitos de ocupantes e intersecta rangos compatibles, tomando el mínimo de márgenes; no es una comparación independiente con cada lote (`production/setpoints.ts:194–235`). La precedencia deseada para la nueva aplicación sigue siendo una pregunta del usuario.
- Umbrales: inferior = mínimo − margen; superior = máximo + margen. En porcentaje usa `abs(límite)/100`; si el límite relevante es cero, devuelve desconocido. Con margen **positivo**, igualdad con el umbral cuenta como mala con tolerancia numérica; con margen cero, igualdad con los límites es buena. Recuperación utiliza margen menos histéresis (`condition-evaluation.ts:25–75`; pruebas `conditions.test.ts:47–84`).
- Se consideran todos los sensores activos de la magnitud: si falta uno, es inválido, no tiene valor, es futuro o ha caducado, la condición es desconocida. Con todos válidos, basta uno fuera para fase mala; todos deben satisfacer recuperación para buena (`condition-evaluation.ts:77–103`). Esta es una elección antigua concreta, no una decisión acordada para PostgreSQL.

### 4.2 Duración, límites y desconocidos

- Un dato caduca exactamente cuando `now - observedAt >= staleSeconds*1000`. Una evaluación solo prolonga continuidad si la anterior no era desconocida y el salto es **≤30.000 ms**, independientemente de que la caducidad configurada sea mayor (`condition-evaluation.ts:90–106`).
- Los intervalos atribuyen al tramo entre evaluaciones la fase **anterior**; no interpolan linealmente valores. Se recortan por ventana móvil; para modalidades no móviles el código retiene como máximo los últimos **604.800.000 ms** de intervalos. `badMillis` suma intervalos malos; `observedMillis` suma los conocidos, incluidos `hold` (`condition-evaluation.ts:108–139,250–273`).
- La modalidad continua dispara al alcanzar duración ininterrumpida mala. La móvil dispara por suma mala dentro de la ventana si la fase no es desconocida, incluso si la fase actual ya no es mala. La inmediata depende solo de fase mala. Recuperar requiere fase buena y plazo; en móvil exige además suma **estrictamente menor** que el umbral (`condition-evaluation.ts:155–183`).
- Los deadlines buscan la transición precisa y el planificador se limita además por frescura y un avance ordinario de 10 s; se comprueban revisión y vencimiento de cada tick (`conditions.ts:234–277,537–577`). La prueba móvil verifica recuperación a 20.001 ms, no a 20.000 (`conditions.test.ts:144–164`).
- Un hueco desconocido **no resuelve** una condición activa. `active` persiste hasta recuperación conocida; se reinician los relojes de continuidad y recuperación. Por tanto, `fin − inicio` de un episodio no equivale a duración conocida fuera de rango (`conditions.test.ts:86–117`).
- Los datos live elegibles tienen como máximo 30 s de retraso, pertenecen a la ubicación y a un mapping activo; histórico y pasado fuera de esa tolerancia no avanzan el detector. Tampoco se rebobina una evaluación ni se sustituye `latest` por una lectura anterior (`conditions.ts:490–524`; `condition-evaluation.ts:257–259`). La ordenación de frames simultáneos y el enriquecimiento tardío tienen tratamiento específico (`conditions.ts:352–398`), pero no son un motor de recalculado histórico.

**Consecuencia:** `badMillis` es un contador de ventana observada, no necesariamente la duración total de un episodio, ni la exposición de un lote. Por ejemplo, dos tramos malos separados pueden activar una ventana móvil; un episodio puede permanecer activo durante un hueco; uno de más de siete días pierde sus primeros intervalos en el estado actual. No es correcto imprimir esos campos como «duración del incumplimiento del lote» sin otro cálculo.

### 4.3 Qué se conserva como hecho y qué falta

`ConditionStarted`, `ConditionRecovered`, `ConditionUnknown` y `ConditionEvaluationChanged` registran magnitud, fase, `episodeId`, contadores y revisiones de mapping/consigna/regla. El sujeto es una ubicación. **No incluyen pico/mínimo, rango numérico, lecturas causantes ni IDs de lotes/porciones afectadas** (`conditions.ts:100–124,289–329`). El evento de dominio `EnvironmentUpdated` sí contiene el estado completo (`conditions.ts:38–42`); esto permite conservar más contexto internamente, pero el hecho de negocio público no constituye un informe autocontenido.

Cambiar límites/mappings reinicia condiciones, lecturas actuales y próximo tick, emitiendo `ConditionContextChanged`; cambiar definición sustituye esa condición por una vacía (`conditions.ts:330–350,411–435,454–488`). No se fabrica una recuperación de la condición anterior. La prueba `conditions-deadlines.test.ts:599–639` verifica ese reinicio. Esto es razonable para alarmas live, pero exige representar explícitamente interrupciones/cambios de contexto si después se reconstruyen episodios sanitarios.

## 5. Incidencias, responsables y actuaciones

### 5.1 Ciclo disponible

Contratos y rutas: `packages/contracts/src/event-engine.ts:157–189,254–280,310–320`.

- Una incidencia se identifica por el evento de origen. Sin clasificación, `GET` puede devolver una representación virtual `unclassified`; no significa que exista un expediente persistido. La clasificación automática solo se materializa cuando una regla decide hacerlo (`incidents.ts:54–64,175–193,228–246,264–275`).
- Acciones: clasificar, asignar/desasignar, añadir nota, vincular/desvincular eventos, resolver, reabrir y descartar. Hay límite de 200 eventos y no puede desvincularse el evento raíz (`incidents.ts:65–115`).
- Resolver exige estado `open`; reabrir exige `resolved` o `dismissed`. Se conserva actor, tiempo del servidor, acción, revisión y regla, además de aceptación/idempotencia. Una clasificación automática tardía no pisa un estado previo (`incidents.ts:122–193,276–297`).
- Historial paginado en `/api/events/:id/incident/history`, mediante `decision_history`; estado actual en `decision_views`. Las revisiones incompletas se presentan como `pending`, no como auditoría completa (`decision-queries.ts:52–67,104–124`; `db/src/repositories/decision-views.ts:11–16,36–50`).
- Un acuse de aviso no resuelve la incidencia: la prueba lo exige (`event-engine.test.ts:267–340`). Tampoco se encontró cierre automático del expediente por `ConditionRecovered`: la política de incidencia solo clasifica, y gestión/cierre son comandos separados (`incidents.ts:175–246`).

### 5.2 Cobertura sanitaria parcial

`assign.userId` y `assignee` son texto, no una referencia validada a un usuario/responsable en esta ruta; `applyAction` simplemente copia el valor y `Incidents.change` solo comprueba existencia del evento cuando la acción es `link` (`contracts/event-engine.ts:157–188`; `incidents.ts:95–115,276–288`). La identidad del **actor que registra** sí procede de la sesión o de la clave de integración, con `userId` y, en este segundo caso, `keyId` (`apps/api/src/authentication.ts:30–54,56–70`). No se debe equiparar actor técnico, responsable asignado y persona que ejecutó una medida.

Las notas y motivos permiten documentar una medida en texto libre. No hay campos específicos de causa, medida correctora, fecha efectiva de ejecución, fecha límite, verificación/eficacia o aprobación. Las notas no tienen comando de corrección: se podría añadir otra nota aclaratoria, sin relación tipada que la sustituya. `resolve/reopen/dismiss` exigen motivo; `assign`, `classify`, `link/unlink` de eventos no lo exigen (`contracts/event-engine.ts:157–178`). El `unlink` de **adjuntos**, en cambio, sí exige motivo.

### 5.3 Tareas y observaciones: capacidades reales que conviene conservar

- Tareas de plan: `curing_review`, `quality_check` y `remove_product`, con resultados tipados, notas y validación de tamaño de muestra/no conformes. Conservan `completedAt`, `completedBy`, versión de plan y revisión privada (`contracts/quality.ts:7–70`). Se consultan/completan mediante `contracts/plans.ts:152–179`; su historia se incorpora al ledger de planes (`production/quality.ts:146–184`).
- Completar exige revisión de tarea y tipo concordante; rechaza tareas completadas/canceladas. No hay operación para rectificar un resultado completado (`production/quality.ts:113–145`). Una tarea no tiene responsable asignado ni enlace tipado a incidencia en su esquema. Registrar una retirada como realizada **no mueve stock** (`docs/operations-api.md:40–56`).
- Observaciones manuales de cámara/lote/proceso: `/api/observations` y `/api/observations/:id/corrections`. La corrección guarda nuevo texto/sujeto/tiempo efectivo, actor, tiempo registrado, motivo y `previousEventId`; las revisiones anteriores se insertan como hechos independientes (`contracts/events.ts:14–48,71–89`; `domain/events.ts:80–114`; `db/src/repositories/events.ts:15–34`).
- El GET ordinario de observación entrega la revisión más reciente, no una versión histórica seleccionada (`domain/events.ts:180–203`; `db/src/repositories/events.ts:38–47`). Consultar la historia completa requiere las superficies de eventos/datos. Corrección trazada no equivale a informe emitido congelado.

## 6. Notificaciones y prueba de envío

### 6.1 Configuración, mensaje y repetición

`NotificationDefinition` almacena severidad, título, mensaje, hasta 20 destinos, offsets crecientes cuyo primero es cero, respuesta esperada y plazo. Las reglas seleccionan tipos/sujeto/categoría y conservan sus versiones (`contracts/event-engine.ts:59–118`). El libro decide una clasificación prioritaria por evento; registro y notificación son acciones independientes. Los eventos `history` se omiten, no se reprocesan como alertas live (`domain/event-engine.ts:123–155,175–232`).

El texto se renderiza al crear el aviso; admite únicamente `{{eventType}}`, `{{subjectId}}`, `{{category}}` y `{{text}}`, con límites y fallback. Se almacena el texto resultante junto al evento y versión de regla (`notifications.ts:109–170`). No hay sustituciones de temperatura, pico, duración, lote o umbral en ese renderizador. Esos datos no aparecen automáticamente en el mensaje por el hecho de seleccionar `ConditionStarted`.

El aviso registra entregas por destino/índice con IDs estables; cambio/desactivación de regla cancela el aviso pendiente en su siguiente comprobación. La confirmación de propuestas tiene un ciclo específico, no una confirmación genérica de actuación sanitaria (`notifications.ts:122–131,279–310,384–445`). Las repeticiones son offsets respecto a creación; la política de cuándo avisar por recuperación debe configurarse sobre sus eventos. No se encontró una política universal de escalado a otro responsable.

### 6.2 El límite exacto de la aceptación

Único transporte encontrado: llamada HTTP a HA `/api/services/notify/:destination`, con allowlist de servicios y cuerpo **solo `{title,message}`** (`apps/api/src/delivery-transport.ts:6–59,69–87`). El canal final puede ser el que HA asocie a ese servicio; el servidor no congela sus destinatarios humanos ni esa configuración de HA.

| Resultado | Significado implementado |
|---|---|
| 2xx | `accepted`, código `http_NNN`: aceptación del endpoint HA. |
| 429 | `retryable`; reintentos durables acotados. |
| 400/401/403/404/405/422 | `rejected`, que termina como `failed`. |
| Red, timeout, 3xx, 5xx u otros | `unknown`; evita asumir que no se envió. |

El cuerpo de respuesta se descarta; no se guarda ID de mensaje del proveedor ni recibo humano. No se manda al proveedor la identidad idempotente/correlación en el cuerpo. Existe una ventana inevitable de «HA pudo aceptar y se perdió la respuesta», tratada como desconocida, no como permiso para reenvío automático (`delivery-transport.ts:25–59`; `deliveries.ts:290–337`).

Máximo de tres intentos; esperas de 5 s y 30 s para rechazo explícitamente reintentable; intentos reclamados duran 30 s y el transporte tiene timeout de 10 s. Caducidad de intento pasa a `unknown`. Una conciliación manual puede marcar `accepted`, `failed` o reintentar, guardando actor/motivo y código `manual_*` (`deliveries.ts:122–153,155–240`). Así, **`accepted` necesita su procedencia**: no todo aceptado contiene una respuesta 2xx observada.

El estado de notificación `sent` se asigna al programar el último dispatch sin respuesta requerida, **antes de conocer el resultado del transporte** (`notifications.ts:279–310,411–437`). Un aviso puede estar `sent` y su entrega terminar `failed` por `not_configured` o destino no permitido. Para responder «a quién se avisó y qué pasó» deben consultarse el aviso, cada entrega y su historia (`contracts/deliveries.ts:38–72,94–103`).

Las pruebas existentes verifican contenido fijo y códigos HTTP con `fetch` simulado (`delivery-transport.test.ts:18–68`), incertidumbre/reconciliación/reconstrucción sin reenvío (`packages/domain/src/deliveries.test.ts:78–217`) y repeticiones tras reinicio con transporte de fixture (`event-engine.test.ts:454–490`). **No son una aceptación observada por HA en esta revisión.** En producción, el conjunto de eventos consultado no incluía ninguna entrega.

## 7. Informes, exportación y artefactos emitidos

### 7.1 Ausencias verificadas por superficie

Se revisaron la composición completa de `AppApi` (`contracts/index.ts:74–89`), grupos/handlers registrados (`apps/api/src/http.ts:44–61`), directorios de esquema y dominio, catálogo de eventos (`domain/event-engine.ts:30–101`), rutas web (`apps/web/src/routes.ts:1–7`) y búsquedas específicas de informes, PDF/CSV y exportadores en `apps` y `packages`.

No se encontró:

- API/modelo de informe por cámara, lote o intervalo; unión de lecturas con estancias para construir exposición ambiental.
- Informe que resuma límites históricos, picos, duración de desviaciones y huecos; gráficas de ese informe o exportación CSV/PDF generada.
- Identidad de emisión, número/revisión de documento, `issuedAt`, emisor/validador, sustitución/anulación motivada, hash de artefacto de informe o conservación del documento original.
- Manifiesto de lecturas y versiones de movimientos/planes/reglas utilizadas, corte de recepción, versión de algoritmo o resultado de una ejecución retrospectiva.
- API que recalcule una desviación pasada tras backfill y vincule el nuevo resultado con un informe ya emitido.

Las consultas de lecturas filtran por ubicación y opcionalmente assignment, con cursor y límite, sin consulta por lote ni rango `from/to`; los eventos filtran por tipo/sujeto y cursor (`contracts/environment.ts:200–208,282–286`; `db/src/repositories/environment.ts:49–67`; `contracts/event-engine.ts:139–149`). Poder recorrer páginas JSON posibilita extracción técnica, pero no equivale a una función de informe/exportación sanitario reproducible.

### 7.2 Distinciones importantes

- `EventRecord` es evento + regla + categoría + título (`contracts/event-engine.ts:150–156`), no un documento sanitario emitido.
- `IntegrationSnapshot` es una vista operativa de ubicaciones, consignas, tareas y códigos (`contracts/integration.ts:11–29`), no una instantánea de informe conservada por emisión.
- La aceptación de MIME `application/pdf` significa **subir un PDF ajeno**, no generarlo ni documentar qué lecturas/planes lo fundamentan (`contracts/evidence.ts:17–37`).
- La UI web tiene Cuenta y Base de datos. Las tarjetas v2.0.0 añaden cámara/lote/movimientos, consignas y correcciones; su cliente nativo no expone incidencias, actuaciones, informes ni notificaciones (`/tmp/opencode/registros-cards-main/README.md:19–32`; `src/client.ts:220–263`, commit de tarjetas citado). No se demostró una UI sanitaria adicional en otra integración.

## 8. Conservación e inmutabilidad: garantías concretas y fronteras

### 8.1 Lo que sí implementa

- Hechos atribuidos/versionados e idempotencia con revisión esperada; snapshots de decisiones/reglas y mensaje enviado. Los repositorios de historia insertan sin sustituir el mismo ID/revisión; estado actual se actualiza monotónicamente (`db/src/repositories/decision-views.ts:11–16`; `db/src/repositories/evidence.ts:12–21`).
- Lecturas: proyección guarda `payload` original y `enrichment` efectivo por separado, más hechos de materialización. El enriquecimiento avanza por revisión sin reemplazar el original (`db/src/repositories/environment-history.ts:13–24,35–43`). El GET ordinario devuelve **enrichment**, no una selección de versión al emitir (`db/src/repositories/environment.ts:49–65`). No confundir una lectura mejorada con una modificación silenciosa del original: aquí el original sí queda almacenado.
- Adjuntos: intención, carga y confirmación separadas; SHA-256/tamaño, clave estable privada, escritura condicional `etagDoesNotMatch: "*"`, comprobación del hash al descargar. Los bytes no son sustituibles por la API (`domain/evidence.ts:151–162,247–260,277–307`; `packages/storage/src/index.ts:5–28`).
- Al primer vínculo un adjunto pasa a `retained`, y desvincular no revierte ese estado: permanece descargable con su historia. Actor/fecha/motivo de desvinculación se conservan (`evidence-authority.ts:93–129,186–203`; prueba `evidence.test.ts:126–203`).
- Protección SQL específica para versiones publicadas/pasos y prohibición de UPDATE de entradas fuente de vistas de plan (`db/drizzle/20261128182310_current_integrity/migration.sql:2–58`). Estas protecciones son reales y no deben descartarse por la ausencia de otras.

### 8.2 Lo que no queda acreditado

- **No hay inmutabilidad general del esquema D1.** `event_index`, `decision_history`, `application_events` y `evidence_history` son proyecciones SQL; no tienen la protección de los planes publicados. Los tests borran `event_index` y una revisión de `evidence_history` para demostrar recuperación (`db/src/repositories/environment.d1.test.ts:32–47`; `operations.d1.test.ts:318–331`). No se ejecutaron estos borrados sobre producción.
- El control de historia completa de decisiones/evidencias verifica continuidad por `COUNT(*) = MAX(revision)`; no autenticidad criptográfica del contenido (`decision-views.ts:36–50`; `evidence.ts:25–40`). Una alteración SQL que mantuviera JSON válido y los números de revisión no quedaría detectada por ese control. El replay con `ON CONFLICT DO NOTHING` tampoco reemplazaría esa fila alterada: hace falta otro procedimiento de verificación/reconstrucción. Es un contraejemplo analítico sobre las proyecciones, no una constatación de manipulación ni una vulneración demostrada del journal autoritativo.
- La configuración declarativa del bucket solo especifica privacidad, no Object Lock/WORM/retención legal; el cliente conserva capacidad de borrar objetos (`storage/src/index.ts:5,28`). No se verificaron políticas externas, backups, inventario de permisos ni restauración conjunta Domain/D1/R2.
- Un hash verifica correspondencia de bytes con metadatos conservados, no quién produjo el documento ni que éste sea verdadero/completo. Ni el hash del adjunto ni la existencia de event sourcing acreditan una certificación sanitaria.
- El usuario no ha fijado un régimen jurídico, plazo legal, firma o certificación. Los códigos `health_low/health_high` son niveles de clasificación, no certificaciones (`contracts/event-engine.ts:23–30`; `docs/event-engine.md:58–63`). No se recomienda inventar un plazo ni afirmar incumplimiento de una normativa no especificada.

## 9. Contraejemplos de pérdida o reinterpretación de historia

Son recorridos deducidos del código/pruebas existentes; **no se provocaron en producción**. Se distingue pérdida de datos de pérdida de interpretación o de reproducibilidad.

| Caso | Recorrido y resultado | Evidencia |
|---|---|---|
| Histórico válido sin desviación detectada | Una temperatura fuera de rango de ayer llega hoy como `history`; queda disponible para histórico, pero no alimenta las condiciones live. Sin motor retrospectivo, no aparece automáticamente una desviación sanitaria de ayer. | `conditions.ts:495–502`; `event-engine.ts:140–149`. |
| Aviso no emitido no significa «dentro de rango» | Lectura live mala llega a los 31 s, o no existen condiciones/reglas. No genera activación elegible; es compatible con tener lecturas almacenadas. En producción se observaron precisamente condiciones/reglas vacías. | `conditions.ts:495–502`; `event-engine.test.ts:344–387`; §2.1. |
| Episodio largo no equivale a duración mala | Condición activa, hueco desconocido, recuperación posterior: resta de timestamps incluye hueco; `badMillis` excluye desconocidos y recorta por ventana. Puede subestimar la vida completa del episodio o diferir del tiempo calendario. | `conditions.test.ts:86–117`; `condition-evaluation.ts:108–139,269–278`. |
| Cambio de límites corta el contexto | Con episodio activo, se cambia límite o mapping: `emptyCondition` elimina `episodeId` y contadores del estado actual, y se publica cambio de contexto, no una recuperación. Un informe construido solo emparejando Started/Recovered deja un episodio sin cierre semántico. | `conditions.ts:330–350,454–488`; `condition-evaluation.ts:11–24`. |
| Enriquecimiento cambia una extracción repetida | Se completa la unidad de una lectura; el original se mantiene, pero el GET de lecturas pasa a devolver la versión efectiva enriquecida. Dos extracciones de «los mismos IDs» pueden diferir sin un corte/revisión fijados. | `environment-history.ts:35–39`; `environment.ts:57–65`. |
| Notificación `sent` con entrega fallida | Último dispatch sin respuesta requerida pone aviso en `sent`; después el transporte rechaza configuración/destino. Mostrar solo `sent` falsificaría «proveedor aceptó». | `notifications.ts:279–310`; `delivery-transport.ts:15–20`; `deliveries.ts:190–197`. |
| `accepted` sin comprobante de proveedor | Una entrega queda desconocida y una persona la concilia como aceptada. Hay motivo/actor y código `manual_accepted`, pero no respuesta 2xx observada. | `deliveries.ts:122–153`; `contracts/deliveries.ts:28–37`. |
| PDF confirmado pero nunca vinculado | Se sube y confirma un PDF; nadie lo vincula antes de 24 h. Expira y se borran bytes, aunque la historia de la intención permanezca. No usar `uploaded` como «informe sanitario archivado». | `evidence-authority.ts:146–158,186–203`; `evidence.ts:118–120`; `evidence.test.ts:205–244`. |
| «Historial completo» con contenido SQL alterado | Un operador con escritura cambia el payload de una revisión conservando ID y revisión. El recuento sigue completo y el insert idempotente ignora la fila existente. | `decision-views.ts:14–15,44–45`; `schema/event-engine.ts:37–48`. No implica acceso SQL desde el visor, que es de lectura. |
| Nuevo documento sin referencia al original | Tras corregir movimiento/recibir backfill se vuelve a extraer datos. No hay entidad de emisión que conserve qué documento se entregó antes y por qué fue sustituido. Los hechos pueden conservarse, pero falta la identidad documental requerida. | Superficie completa de API `contracts/index.ts:74–89`; esquema de evidencia `contracts/evidence.ts:17–87`; §7. |

## 10. Evidencia de pruebas y límites de la revisión

Pruebas relevantes inspeccionadas, además de las citadas en cada apartado:

- `packages/domain/src/environment/conditions.test.ts:47–177`: límites inclusivos/exclusivos, porcentaje, caducidad exacta, huecos, no rebobinado, ventana y recuperación estricta.
- `packages/domain/src/environment/conditions-deadlines.test.ts:599–662`: cambio de plan invalida deadline anterior y caducidad anterior a activación mantiene desconocido.
- `packages/domain/src/event-engine.test.ts:267–449`: independencia de registros/incidencias/notificaciones, ninguna regla = ninguna acción, histórico omitido, revisiones y prioridad manual.
- `packages/domain/src/incidents-boundaries.test.ts:112–142`: identidad de expediente/hechos y verificación de reconstrucción, incluso IDs largos. Son fixtures en memoria, no documentos sanitarios emitidos.
- `packages/domain/src/deliveries.test.ts:78–217`: concurrencia, reintento acotado, resultado desconocido y reconstrucción del journal sin reenvío.
- `packages/domain/src/evidence.test.ts:126–247` y `packages/db/src/repositories/operations.d1.test.ts:318–335`: bytes/vínculos retenidos, caducidad y detección de huecos de historia D1.
- `apps/api/src/delivery-transport.test.ts:18–68`: payload exacto y clasificación HTTP, con proveedor simulado.

No se ha demostrado una emisión/revisión/descarga de informe porque no se encontró esa capacidad; tampoco una notificación real ni una incidencia real con actuación en esta instalación. No se infiere que nunca hayan existido registros en otro despliegue o antes de una reinstalación. La auditoría de ingesta/cobertura exhaustiva y la de planes/movimientos completas corresponden a los otros dos revisores; aquí se valoran sus fronteras con documentación sanitaria.

## 11. Implicaciones y preguntas para PostgreSQL

Son criterios para la segunda fase, **no un esquema aprobado ni una implementación**.

### 11.1 Separaciones que el diseño debe hacer explícitas

1. **Lectura original / interpretación efectiva / resultado derivado.** Conservar identidad y tiempo observado/recibido, estados no válidos y versiones de enriquecimiento/corrección. Una consulta «actual» no sustituye el corte de datos utilizado al emitir.
2. **Desviación física / incidencia gestionada / notificación / intento de entrega.** El diseño antiguo ya aporta esta separación salvo el resultado retrospectivo completo de desviación. Mantener avisos breves/persistentes como política independiente de registrar toda desviación relevante.
3. **Vistas recalculables / documentos emitidos.** Proyecciones pueden reconstruirse; una emisión necesita identidad estable, revisionado explícito y artefacto consultable. No guardar un PDF únicamente como evidencia temporal huérfana.
4. **Actor registrador / ejecutor / responsable / destinatario.** Referencias y snapshots de identidad comprensibles, incluyendo integraciones. Congelar el destino realmente solicitado y distinguir servicio HA de persona/dispositivo que se espera alcanzar.
5. **Histórico conservado / protección del almacenamiento / recuperación.** Definir privilegios de aplicación, operaciones administrativas auditadas, backup/restore y verificación de integridad; no confiar toda la garantía a un patrón de eventos ni a un trigger aislado.

### 11.2 Datos mínimos que deben poder fijarse en una emisión

Identidad/revisión del informe y, si procede, informe sustituido; ámbito cámara/lote/porción y periodo; emisor, fecha y motivo de revisión; zona y convención de límites temporales; corte de recepción; versiones de lecturas/correcciones, mappings, movimientos/estancias, plan/fase/límites y algoritmo; política de cobertura/gap; resultados y huecos; artefacto original con checksum/tamaño y ubicación estable. Puede materializarse mediante un manifiesto, snapshots u otra solución verificable: la segunda fase debe comparar costes y simplicidad, no copiar automáticamente todo el journal.

### 11.3 Decisiones que requieren al usuario

- ¿Cuánto representa una lectura y qué hacer al caducar, detenerse el planificador o recibir inválidos? ¿Es aceptable el límite antiguo de 30 s para live y qué regla distinta se usa al reconstruir histórico?
- ¿Un valor igual al límite es conforme? ¿El margen de alarma es distinto del límite sanitario? ¿Los `hold` cuentan como cumplimiento, incumplimiento o estado intermedio en un informe?
- ¿Cómo se cierran/cortan periodos en entrada/salida de lote, cambio de fase/límite/mapping y comienzo/fin del informe? Conviene decidir intervalos semiabiertos y comportamiento en timestamps iguales, no deducirlo de una alarma.
- ¿Qué sensor o combinación manda y cómo informar de desacuerdos? ¿Cómo calcular exposición por porciones si hay reparto simultáneo o mezcla? ¿Rigen requisitos de lote o consigna efectiva/manual de cámara?
- ¿Qué constituye emisión formal, quién la valida y cuándo una revisión sustituye, complementa o anula? ¿Se requiere firma, entrega externa o solo archivo consultable?
- ¿Se admite rectificar resultados de tareas completadas y cómo enlazar original/corrección? ¿Qué responsable/ejecutor y fecha efectiva debe constar para una medida correctora?
- ¿Qué canales/destinatarios humanos y escalados se necesitan? ¿Basta aceptación HA, debe identificarse aceptación del proveedor final o también acuse explícito? ¿Cómo registrar una conciliación manual sin presentarla como prueba automática?
- ¿Qué conservación, exportabilidad, eliminación autorizada y controles de acceso/administración se requieren? El plazo y marco jurídico siguen abiertos; la caducidad antigua de adjuntos no los define.

### 11.4 Criterios de aceptación para la segunda fase

- Backfill de una lectura mala altera el cálculo revisado del pasado **sin cambiar los bytes ni la identidad del informe ya emitido**.
- Corregir una estancia desplaza exclusivamente la exposición correspondiente a ese lote/porción; el resultado muestra la revisión y motivo, preservando la anterior.
- Un hueco no produce «cámara conforme»; muestra periodo desconocido y cobertura, separando tiempo mala condición de tiempo sin datos.
- Se puede reconstruir un informe con su plan/fase/límites originales después de publicar/adaptar planes o cambiar la política de alarma.
- Ante timeout tras posible aceptación externa, queda resultado desconocido; no se reenvía ciegamente ni se muestra `sent` como entrega acreditada.
- Resolver una incidencia no borra originales, notas, actuaciones, avisos ni adjuntos; una corrección conserva autor, fechas y motivo.
- Restaurar solo una proyección no basta: se prueba una recuperación coherente de datos originales, versiones, emisiones y bytes, con verificación de integridad y permisos.

**Síntesis para los siguientes revisores:** conservar los aciertos del motor anterior —identidades, revisiones, atribución, incertidumbre explícita, separación aviso/entrega y retención tras vínculo—, pero diseñar como capacidades nuevas el cálculo sanitario retrospectivo, la exposición por lote/porción, las actuaciones corregibles y las emisiones documentales reproducibles. Ninguna de ellas queda resuelta por migrar los JSON actuales a PostgreSQL.
