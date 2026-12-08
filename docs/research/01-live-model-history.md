# Revisor 1 — Modelo de producción e integridad histórica de la aplicación anterior

## Veredicto ejecutivo

**Coincidencia parcial.** El backend anterior implementa mucho más que un inventario simple: lotes divididos entre cámaras, porciones con procedencia, mezclas explícitas, movimientos retroactivos validados, correcciones/anulaciones con autor y motivo, publicaciones de planes inmutables, adaptaciones privadas por lote y un diario de cambios. Sin embargo, **esto no demuestra que ya exista la herramienta de reconstrucción sanitaria descrita**: faltan en el ámbito inspeccionado el informe de exposición del lote, la emisión/revisión de documentos y una consulta histórica integrada que combine lecturas, estancia y límites aplicables.

Las diferencias decisivas son:

1. **Los movimientos no registran una hora real:** aceptan una fecha y se hacen efectivos a las **23:59:59 locales**. La entrada inicial se fija en Salado al final del día siguiente al inicio del lote. No se puede reconstruir un traslado real a media mañana con ese contrato.
2. **La fase teórica y la consigna efectiva no son lo mismo.** La edad del lote hace avanzar automáticamente las reglas; la cámara recibe una propuesta que exige confirmación. Mientras tanto conserva la última consigna confirmada. Una consigna manual prevalece temporalmente.
3. **La historia existe, pero no todas las tablas son históricas ni inmutables.** Movimientos y porciones SQL se eliminan y reconstruyen en cada proyección. Los eventos conservan los cambios; consultar solo las tablas actuales pierde esa dimensión. La protección SQL de publicaciones es fuerte; la de los diarios generales es menor.
4. **`asOf` no significa «tal como se sabía entonces».** Aplica la historia corregida más reciente a una fecha efectiva. No hay un parámetro de revisión histórica que congele el conocimiento empleado al emitir un informe.
5. **Las decisiones anteriores no están aprobadas para la reescritura.** División/mezcla, unidades enteras, Salado inicial, calendario diario, intersección de límites, confirmación manual y precedencia de consignas requieren decisión explícita del usuario.

## 1. Base, método y límites de la evidencia

- Referencias leídas primero: `/home/hugo/Projects/registros_camaras2/docs/research/requirements.es.md:1-94` y `review-plan.md:1-29` del mismo directorio. Se aplicaron los `AGENTS.md` facilitados y `/home/hugo/Projects/registros_camaras/AGENTS.md:1-70`; no se encontraron instrucciones anidadas en el repositorio anterior.
- Repositorio auditado: **`/home/hugo/Projects/registros_camaras`**. Todas las rutas de código que siguen son relativas a esa raíz, salvo indicación contraria.
- `git rev-parse HEAD`: **`98debc317c9346697382e0fa581f958003c3bfbd`**. `git status --short` no mostró cambios al comenzar. No se modificaron fuentes, configuración ni datos del sistema anterior.
- Comprobación de producción de solo lectura: `GET https://registros.villarroya.app/api/health`, respuesta **HTTP 200**, cuerpo `{"ok":true}`, cabecera **`x-deployment-commit: 98debc317c9346697382e0fa581f958003c3bfbd`**, fecha HTTP **2026-12-07 22:59:11 UTC**. La cabecera está implementada mediante el binding `DEPLOYMENT_COMMIT` en `apps/api/src/worker.ts:31-44,58-75`. Es correspondencia declarada por el Worker, no atestación criptográfica de todos sus recursos.
- **No se consultaron los datos de negocio autenticados de producción ni sus esquemas efectivos.** La salud prueba disponibilidad y versión declarada; no prueba que haya lotes, planes publicados, correcciones, sensores o informes reales. No se leyeron `.env` ni se obtuvieron secretos.
- Se inspeccionaron contratos, dominio, repositorios, migraciones, configuración y pruebas. **No se ejecutó la suite del proyecto ni D1 remoto.** Las pruebas citadas son cobertura escrita, no resultados recién obtenidos.
- Se hizo una comprobación adicional con **SQLite 3.54.1 exclusivamente en memoria**, cargando las tres migraciones existentes y el fixture `packages/db/src/fixtures/integrity.sql:1-5`. Sus resultados se detallan en §7. No abrió ninguna base persistente ni escribió archivos.
- Alcance principal: cámaras/ubicaciones, lotes, movimientos, planes/fases y conservación/corrección histórica. Ingesta y notificaciones se dejan a los revisores 2 y 3; las referencias a informes/actuaciones aquí se limitan a sus conexiones con este modelo.

### Cómo leer las conclusiones

- **Implementado (I):** comportamiento observado en código y contratos; eventualmente respaldado por pruebas inspeccionadas.
- **Configurado (C):** valor o recurso declarado en migraciones/configuración. No acredita su estado actual en producción.
- **Ejecutado (E):** comprobación realizada en esta revisión; se indica expresamente si es producción o SQLite en memoria.
- **No verificado (NV):** falta evidencia suficiente; no equivale automáticamente a ausencia.

## 2. Matriz frente a la descripción acordada

«Coincide» se refiere a implementación dentro del ámbito revisado, no a validación funcional completa en producción. Las preguntas abiertas de requisitos no se convierten en compromisos por estar resueltas de una manera en el código antiguo.

| Requisito de referencia | Resultado | Evidencia y matiz |
|---|---|---|
| Cámaras y asociación de sensores (`requirements.es.md:13-21`) | **Parcial / I+C** | Hay catálogo de ubicaciones y asignaciones de sensores; el catálogo es fijo. `packages/db/src/schema/environment.ts:12-65`; §3. La ingesta completa corresponde al revisor 2. |
| Registrar lotes y recorrido (`23-25,71`) | **Coincide / I** | Movimientos ordenados, inventario fechado y porciones con procedencia. `production/traceability.ts:250-318` bajo `packages/domain/src/`; §3-4. |
| Atribuir exclusivamente condiciones entre entrada y salida reales (`27`) | **Parcial / I** | Existe reconstrucción de ocupación, pero el contrato solo tiene fecha y usa fin de día; no se encontró el ensamblador de exposición/informe. §4 y §8.1. |
| División/simultaneidad aún por decidir (`29,86`) | **Implementado en el antiguo; decisión nueva pendiente** | Permite varias cámaras y mezcla de porciones del mismo lote; no imponer unicidad de estancia por lote sin resolverlo. §4. |
| Planes con límites y fases (`31-35`) | **Coincide / I, con semántica específica** | Reglas por cámara y día de edad, límites de temperatura/humedad y retirada de límites; tareas separadas. §5. |
| Relación plan de cámara/lote y avance de fase (`35,87-88`) | **Implementado en el antiguo; decisión nueva pendiente** | Copia privada por lote → intersección por cámara → propuesta → confirmación; manual prevalece. §5. |
| Conservar versiones y evitar cambiar silenciosamente límites antiguos (`37,70`) | **Coincide para publicaciones y revisiones / I** | Publicaciones inmutables en dominio y SQL; revisiones privadas y diario con vigencias. **Parcial para su uso en informes históricos**, que no está implementado en el ámbito revisado. §5-6. |
| Comparar cada medición con plan/fase de ese momento (`35,41`) | **Parcial / I** | Se calcula la consigna actual y se envía al agregado ambiental; hay historia de planes. No se encontró una evaluación histórica conjunta por lote que seleccione revisión, estancia y lectura. `production/plans.ts:35-91,131-143`; §8. |
| Desviaciones con duración y lotes afectados (`41-45,72`) | **No verificado en este informe** | El modelo de ocupantes aporta contexto, pero no basta para demostrar un expediente histórico de desviaciones por lote. Requiere contraste con revisor 3. |
| Informe por lote con recorrido, condiciones y límites (`45`) | **Falta en los componentes revisados** | APIs de inventario/porciones/movimientos e historial de planes, sin composición sanitaria ni emisión de documentos. §8.6. |
| Recalcular por corrección de movimiento conservando versiones de informes (`47,78`) | **Parcial / I** | Se valida/reconstruye todo el inventario y se reconcilian las consignas actuales; no se encontró revisión de exposiciones/desviaciones históricas ni documento original/revisado. §6 y §8. |
| Qué cambió, quién, cuándo y por qué (`78`) | **Coincide para lotes/movimientos; parcial como regla universal / I** | Eventos con `before/after`, autor, motivo y hora de aceptación. Borradores/publicación/descarte no exigen motivo; una corrección de calendario figura en historia de lote, no en `changes` de cada movimiento afectado. §6 y §8.4. |
| Actuaciones con responsable y fecha (`73`) | **Parcial / I** | Tareas de control y resultados con autor/fecha, conservados en el diario. No es evidencia suficiente de un expediente completo de medidas correctoras. §6.4; revisor 3. |
| Originales e informes emitidos identificables y consultables (`74,78`) | **Parcial / I** | Identidades originales y cambios de lotes/movimientos sí; documentos emitidos/revisiones no encontrados. §6-8. |
| Política de conservación/corrección/validación sanitaria (`92`) | **No verificada / parcialmente implementada** | Borrado lógico de lotes y protección de publicaciones; no una política sanitaria transversal de plazos, bloqueo, emisión y recuperación probada. §7. |
| Visibilidad de procesamiento incompleto (`57-59`) | **Parcial / I** | Historia de planes y de movimientos indican proyecciones pendientes; integración oculta cámaras/tareas cuando está pendiente. No prueba la observabilidad total de ingesta. §6.3. |
| Laravel Rust + PostgreSQL externo + Docker (`5,61`) | **No coincide; cambio técnico deliberado** | El antiguo declara Alchemy/Cloudflare/D1/Domain, no la arquitectura nueva. `alchemy.run.ts:23-35,65-87`; `packages/db/src/resource.ts:1-5`. |

## 3. Datos de negocio y configuración real del código

### 3.1 Cámaras son ubicaciones, y no todas las ubicaciones son cámaras

- `locations` diferencia `chamber`, `storage` y `terminal`, con nombre, descripción y `archived_at`; no tiene un historial versionado de nombre/tipo/archivo. `packages/db/src/schema/environment.ts:12-29`.
- La migración siembra **38 ubicaciones**, incluidas **11 archivadas** y la ubicación terminal `finalizado`. Los archivos heredados se representan con `archived_at = 0`, no con una fecha histórica conocida. `packages/db/drizzle/20261128182310_current_integrity/migration.sql:74-117`. La prueba escrita verifica los conteos y que el baseline no crea lotes ni lecturas: `packages/db/src/migrations.test.ts:17-47`. El conteo 38 se confirmó además en SQLite en memoria.
- Un único centro aceptado por el servicio: `villarroya-01-01`, zona `Europe/Madrid`, ubicación inicial `villarroya-01-01-102` (Salado). `packages/domain/src/production/lots.ts:7-10`.
- Los sensores tienen identidad externa, magnitud, posición 1/2, inicio e inhabilitación, con unicidad del sensor externo activo y de ranura activa por cámara/magnitud. Eso es **capacidad**, no demostración de asignaciones configuradas en producción. `packages/db/src/schema/environment.ts:32-65`.
- El estado inicial de planes es vacío: `versions`, `assignments`, `chambers`, `drafts`, `lotPlans`, `manuals`. No hay un plan operativo de fábrica aprobado que pueda deducirse del baseline. `packages/domain/src/production/setpoints.ts:34-46`.

### 3.2 Lote y cantidad

- El lote tiene UUID, código, cantidad, fecha de inicio, zona horaria, revisión y marca de borrado. La cantidad es un **entero positivo**, hasta el máximo entero seguro de JavaScript. No se modelan aquí unidad de medida, masa decimal, producto o merma. `packages/contracts/src/production.ts:15-57`; `packages/db/src/schema/inventory.ts:14-40`.
- El código de lote tiene índice **no único**; la identidad es el UUID. No debe suponerse unicidad de código para migrar o diseñar claves nuevas. `packages/db/src/schema/inventory.ts:17-36`.
- La creación conserva autor, hora de registro, identidad de comando/evento, correlación y versión; la entrada inicial se genera automáticamente. `packages/domain/src/production/lots.ts:12-40`.

## 4. Movimientos, división y precisión temporal

### 4.1 Sí hay división y ocupación simultánea

Un movimiento parte de una ubicación y distribuye cantidades a **1–100 destinos distintos**; puede dejar remanente en origen. El replay comprueba disponibilidad, cantidades y procedencias antes de aceptar. La prueba escrita divide 100 unidades en **50 en origen, 30 en A y 20 en B**. Evidencia: `packages/domain/src/production/traceability.ts:69-117,158-218`; `packages/domain/src/production/movements.test.ts:93-121`.

No son nuevos lotes hijos: son **porciones del mismo lote**, con padres y cantidades. Al reunir porciones no se pierde automáticamente su identidad. Si se hace una salida parcial con varios orígenes posibles, se exige selección explícita; no se aplica FIFO. Alternativamente se declara mezcla, que mezcla todo el saldo del origen, incluido el remanente, y marca descendientes `mixed` sin recuperar una precisión inexistente. `packages/domain/src/production/traceability.ts:119-218`; pruebas `movements.test.ts:139-238`. **No es un modelo de mezcla entre diferentes lotes**: el replay trabaja sobre un solo lote y sus operaciones (`traceability.ts:250-263`).

La terminal `finalizado` admite entradas y prohíbe salidas. Solo se finaliza completamente el lote cuando toda su cantidad llega allí; un almacén llamado «Producto terminado» no lo finaliza. `traceability.ts:6,69-73,237-247,300-315`; pruebas `movements.test.ts:491-510,574-636`.

### 4.2 Fechas diarias, no instantes registrados por el operario

- El contrato de movimiento contiene `occurredOn: BusinessDay`, no una hora. `packages/contracts/src/production.ts:139-148`.
- Se convierte a `lotCalendar(...).startedAt`: **23:59:59.000 de ese día en la zona del lote**. `packages/domain/src/production/movements.ts:146-158`; `packages/domain/src/calendar.ts:3-12`.
- Para el alta, `startedAt` es el cierre del día de inicio y `entry.occurredAt` es **el cierre del día siguiente**. Las pruebas incluyen cambios de hora de 23/25 horas. `packages/domain/src/production/lots.ts:18-30`; `packages/domain/src/calendar.test.ts:6-19`.
- En empate de instante, se ordena por secuencia de creación; una corrección mantiene esa secuencia. No hay hora física ni campo independiente de orden observado dentro del día. `traceability.ts:27-32`; `movements.ts:146-158`.
- Se permiten movimientos retroactivos y futuros; se comprueba **toda** la historia candidata, incluidas dependencias posteriores. Una anulación/corrección se rechaza si rompe inventario o procedencias ya elegidas. `movements.ts:163-207`; `traceability.ts:250-305`; pruebas `movements.test.ts:240-307,416-489,574-636`.

### 4.3 Estancia reconstruible no equivale a exposición calculada

El replay con `asOf` incluye operaciones cuyo instante sea `<= asOf`; permite calcular el saldo por ubicación, pero devuelve porciones/operaciones/saldos, no intervalos de exposición unidos a lecturas y planes. `traceability.ts:250-318`. Las APIs de stock y porciones usan esa función: `packages/domain/src/production/operations.ts:325-359`.

Además, se rechazan nuevas entradas en ubicaciones actualmente archivadas incluso si el movimiento es antiguo; el propio error reconoce que no se conoce su fecha histórica de archivo. El replay de movimientos ya aceptados no vuelve a aplicar el archivo actual. `packages/domain/src/production/movements.ts:93-126`; prueba `movements.test.ts:383-414`. Es una política conservadora concreta, no una historia temporal completa del catálogo.

## 5. Planes, fases y consignas de cámara

### 5.1 Publicación y copia privada por lote

- Hay borradores editables, copias, publicación y descarte. Editar el identificador de una publicación se rechaza; hay que copiar a otro borrador. Una publicación requiere reglas o tareas y vigencia presente/futura. No se permite publicar retrospectivamente. `packages/domain/src/production/plan-catalogue.ts:24-108,110-159`.
- Las reglas son **por ubicación y día de edad**; no hay dos reglas de una misma ubicación en un mismo día. Un límite nulo retira la consigna. Máximo 200 reglas; día 0–36.500. `packages/contracts/src/plan-management.ts:8-26`.
- Asignar una versión genera una revisión privada con copia de reglas/tareas, versión base, actor, motivo, fecha de registro, vigencia y predecesor. Publicar otra versión no modifica lotes ya asignados. Adaptar cambia el plan privado; rebasar cambia su base explícitamente. `packages/domain/src/production/lot-plans.ts:48-84,118-162`; prueba `plans.test.ts:217-286` en el mismo directorio.
- La asignación inicial entra en vigor **ahora**. Adaptación/rebase pueden ser presentes o futuros, nunca pasados. Se admiten hasta 32 revisiones futuras y se pueden sustituir/cancelar con control de dependencias. `lot-plans.ts:86-162,164-195`.
- Las publicaciones no tienen un `endsAt` global que obligue a abandonar una anterior: el lote queda ligado a su versión/revisión privada. La validación exige que la base esté publicada y haya alcanzado su `effectiveFrom`, no que sea la publicación más reciente. `lot-plans.ts:57-84`.

### 5.2 Qué significa «fase» en el antiguo

La edad se calcula por diferencia de fechas locales desde `lot.startedOn`. Para la cámara ocupada se toma la regla con mayor `day <= edad`. **No se cuenta tiempo desde la entrada en esa cámara, no hay duración de fase confirmada manualmente ni una transición de fase física registrada como tal.** `packages/domain/src/production/setpoints.ts:102-159`.

Se reconcilia al cambiar lotes, movimientos o planes y se programan despertares por medianoches locales, movimientos futuros, revisiones y consignas manuales. `setpoints.ts:261-350`; `packages/domain/src/production/plans.ts:35-91`. La prueba escrita de cambio de zona muestra avance de fase al llegar la nueva medianoche, pero mantiene la consigna anterior hasta confirmar: `plans.test.ts:151-215`.

### 5.3 Cámara: exigencias agregadas, propuesta y confirmación

No se encontró una asignación independiente de un catálogo de planes a la cámara comparable a la asignación del lote. La cámara recibe un resultado derivado:

1. Se reconstruyen los lotes/porciones que la ocupan ahora.
2. Se selecciona la regla de cada lote para esa cámara y edad.
3. Si todos tienen plan/fase y sus rangos se solapan, el ideal es la **intersección** de los rangos, sin ponderación por cantidad. Los márgenes de desviación y plazo de confirmación toman mínimos. Si falta plan/fase o no hay intersección, aparecen `no_plan`, `no_phase` o `conflict`; vacía da `empty`. `setpoints.ts:89-101,110-235`.
4. Un ideal diferente genera una propuesta. Al vencer el plazo queda `overdue`; **no se aplica automáticamente**. Hasta confirmar, `effective` sigue siendo `previous.automatic`. `setpoints.ts:237-259,310-338,509-537`.
5. Un manual vigente prevalece, suprime propuestas y tiene actor/motivo/intervalo. No se admiten solapamientos de manuales por ubicación; al terminar se recupera la automática confirmada. Un comienzo pedido en el pasado se ajusta a ahora. `packages/domain/src/production/manual-setpoints.ts:18-76`; `setpoints.ts:278-280,310-332`.
6. La política envía **la consigna efectiva**, no el ideal privado de cada lote, a `UpdateEnvironmentalLimits`. Con manual, envía `planDeviations: null`. `production/plans.ts:68-78`.

Si cambian márgenes, ocupantes o fase pero no los rangos, se actualiza contexto sin nueva confirmación ni nuevo `automaticId`; el ledger conserva entradas por revisión. **La identidad de consigna automática por sí sola no identifica un contexto histórico completo.** `setpoints.ts:328-331`; `production/plan-ledger.ts:158-210`; prueba `production/automatic-context.test.ts:6-48`.

## 6. Correcciones, atribución y conservación lógica

### 6.1 Movimientos y ficha del lote

- Corregir/anular exige motivo no vacío. La entrada inicial no se corrige como movimiento, sino como parte del lote. Una operación anulada no puede editarse de nuevo. `packages/contracts/src/production.ts:128-170`; `packages/domain/src/production/movements.ts:57-90`.
- El evento de cambio contiene comando, tipo, actor, `recordedAt`, `before`, `after`, snapshot completo y revisión. La operación corregida conserva el actor y fecha originales; el **autor de la corrección está en el evento envolvente**, no reemplaza al original. `movements.ts:146-207`.
- La ficha de lote permite corregir código, cantidad, inicio y zona. Mantiene `original`, genera `LotCorrected`, recalcula entrada y todos los instantes de movimiento a partir de sus fechas locales y valida de nuevo el inventario. `packages/domain/src/production/lot-lifecycle.ts:37-47,73-130`.
- Borrar un lote crea `LotDeleted` y `deletedAt`, y requiere anular antes los movimientos no anulados. No lo elimina de la autoridad ni del diario. La ficha y las historias siguen consultables; inventario/stock normal lo ocultan/rechazan. `lot-lifecycle.ts:64-83,94-128`; `production/operations.ts:200-238,366-429,447-455,496-524`; `packages/db/src/repositories/production.ts:30-39`.
- La identidad de actor puede ser usuario o integración con usuario y `keyId`. `packages/contracts/src/common.ts:6-13`. Se verifican identidad del actor y contenido al repetir comandos; revisión optimista a nivel de centro. `production/operations.ts:100-146,248-267,469-494`; `production/lot-service.ts:23-40`.

### 6.2 El diario conserva, las proyecciones se reemplazan

- `application_events` contiene identidad, stream/secuencia, tipo, sujeto, actor, comando, tiempo efectivo/de registro y JSON. No es la misma tabla que `movement_operations`. `packages/db/src/schema/events.ts:12-36`.
- En un batch D1, la proyección inserta creación original y cambio en `application_events`, **borra** las filas previas de fuentes, orígenes, porciones, movimientos y operaciones del lote, y las reconstruye. Actualiza la ficha y snapshot solo si la versión es posterior. `packages/db/src/repositories/movement-projection.ts:17-28,68-105`.
- Por tanto, las filas SQL de movimientos/porciones son **estado materializado actual**, no revisiones inmutables. Incluso operaciones anuladas pueden seguir en `movement_operations`, sin destinos activos; la marca `annulled` está en el snapshot JSON, no en esa tabla SQL. `movement-projection.ts:28-52,81-104`; `packages/db/src/schema/inventory.ts:43-101`.
- La historia de un movimiento consulta eventos `MovementRecorded/Corrected/Annulled`; la historia de ficha consulta `LotCorrected/Deleted`. `packages/db/src/repositories/production.ts:127-136`; `packages/db/src/repositories/lot-history.ts:16-29`.

### 6.3 Historia de planes y control de proyecciones incompletas

- El ledger conserva borradores/publicaciones, asignaciones, revisiones privadas, manuales, propuestas, automáticas y tareas. Incluye instantes, estado, contenido, actor y comando; se añade `changeActor` y acción causante. `packages/domain/src/production/plan-ledger.ts:35-94,96-126,218-274`; `production/setpoints.ts:441-480`.
- `production_plan_history` guarda entradas por revisión; las vistas actuales se actualizan por revisión y las revisiones privadas mantienen contenido de reglas, cambiando estado/cierre. `packages/db/src/repositories/plan-history.ts:83-134`; `packages/db/src/schema/plan-history.ts:13-25,69-116`.
- Los descartes de borrador eliminan la versión materializada editable, pero permanecen en el ledger; no equivalen a pérdida del historial funcional. `packages/db/src/repositories/plan-materialization.ts:33-40`; `production/plan-ledger.ts:65-94`.
- La lectura de planes comprueba continuidad de la cadena de revisiones y devuelve `pending` si no alcanzó la autoridad; para stock/historia se exige que haya llegado el número esperado de eventos de auditoría. `packages/db/src/repositories/plan-history.ts:138-166`; `production/plans.ts:114-129`; `packages/db/src/repositories/production.ts:110-122`.
- La integración identifica retraso de reconciliación y no devuelve cámaras/tareas como listas listas para usar mientras está pendiente. `packages/domain/src/production/integration.ts:11-33`.
- Cobertura escrita relevante: recuperación, escrituras fuera de orden y rollback en `packages/db/src/repositories/plan-history.d1.test.ts:76-168`; creación original/tombstone/huecos de auditoría en `operations.d1.test.ts:29-95` del mismo directorio. **No se ejecutaron esos tests en esta revisión.**

### 6.4 Actuaciones y límites de la atribución

Las tareas operativas conservan vencimiento, finalización, responsable, resultado y cancelación/reemplazo por cambio de calendario/plan. Las completadas no se sobreescriben por una nueva reconciliación y no se admiten nuevas finalizaciones sobre una completada. `packages/domain/src/production/quality.ts:15-20,73-145,146-183`. Es una base de trazabilidad de actuaciones, no prueba de un sistema completo de medidas correctoras sanitarias.

No todos los cambios exigen **motivo humano**: guardar/copiar/publicar/descartar borrador carecen de campo `reason`; asignar usa el texto fijo «Asignación explícita de versión». `packages/contracts/src/plan-management.ts:89-110`; `production/lot-plans.ts:140-153`. El alcance de «por qué» debe definirse expresamente para la nueva aplicación.

## 7. Inmutabilidad, borrado y retención

### Garantías observadas

| Registro | Comportamiento real del código/esquema |
|---|---|
| Versión de plan publicada y pasos | Inmutables en dominio; SQL bloquea actualización, borrado y reemplazos conflictivos, incluidos pasos. `packages/db/drizzle/20261128182310_current_integrity/migration.sql:2-54`. |
| Borrador | Mutable y descartable en el estado/proyección; diario conserva cambios. `plan-catalogue.ts:77-159`; `plan-ledger.ts:65-94`, ambos bajo `packages/domain/src/production/`. |
| Revisión privada de lote | Contenido conservado por el flujo de aplicación; materialización permite actualizar estado/cierre. La tabla no tiene los triggers de inmutabilidad de publicaciones. `packages/db/src/repositories/plan-history.ts:124-130`; `packages/db/src/schema/plan-history.ts:69-116`. |
| Lote | Mutable por corrección auditada; borrado lógico, sin purga de negocio observada. `packages/domain/src/production/lot-lifecycle.ts:73-130`. |
| Movimiento y porción SQL | Borrado y reconstrucción materializada; los cambios residen en eventos y snapshots. `packages/db/src/repositories/movement-projection.ts:68-105`. |
| `application_events` | Inserciones idempotentes en el flujo inspeccionado, pero sin trigger SQL general que impida UPDATE/DELETE. `packages/db/src/schema/events.ts:12-36`; migración de integridad `:2-72`. |
| `production_plan_history` | Inserciones idempotentes por aplicación; SQL permite borrar/modificar. Borrar historia hace CASCADE sobre `production_plan_view_entries`. `packages/db/src/schema/plan-history.ts:13-24,45-67`. |
| `production_plan_view_entries` | UPDATE bloqueado; DELETE directo/cascada no bloqueado por ese trigger. Migración de integridad `:56-58`; `packages/db/src/migrations.test.ts:96-110`. |
| Adjuntos de incidencias | Los retenidos se preservan; los expirados/no retenidos se pueden purgar físicamente del objeto. No es una política general de conservación de registros emitidos. `packages/domain/src/evidence.ts:165-190,277-318`. |

### Comprobación ejecutada de límites SQL

En una conexión `sqlite3.connect(':memory:')`, con `PRAGMA foreign_keys=ON`, se aplicaron en orden las migraciones versionadas de `packages/db/drizzle/*/migration.sql` y el fixture de integridad ya existente. Se insertaron exclusivamente datos sintéticos en memoria. Resultado:

```text
SQLite memory only: 3.54.1
locations: 38
published update BLOCKED: Published plan versions are immutable
published delete BLOCKED: Published plan versions are retained as history
application_events update: ALLOWED
application_events delete: ALLOWED; remaining: 0
plan history delete: ALLOWED; dependent entries remaining: 0
foreign_key_check: []
```

Esto **no demuestra que la API permita borrar el diario**, ni que se haya perdido historia en producción. Demuestra que la garantía de conservación de esos diarios depende de la autoridad/eventos, permisos y recuperación, no de una restricción SQL uniforme. La propia prueba escrita borra un evento para simular una avería (`packages/db/src/repositories/operations.d1.test.ts:86-94`) y borra historia de planes para reconstruir (`plan-history.d1.test.ts:132-165`).

No se encontró, en los componentes revisados, un plazo sanitario de retención, bloqueo de expedientes emitidos, estrategia de restauración verificada ni catálogo de versiones de informes. No equivale a afirmar ausencia de backups del proveedor: **no se inspeccionaron backups ni políticas remotas**. `docs/deployment.md:3-6,44-46` documenta además un reinicio de datos de desarrollo autorizado; esa nota no acredita continuidad histórica sanitaria ni autoriza repetirlo en el sistema nuevo.

## 8. Contraejemplos de integridad temporal y reproducibilidad

Son consecuencias concretas de contratos y código; salvo §7, no se ejecutaron acciones de escritura ni escenarios de negocio contra producción.

### 8.1 Traslado a las 10:00 que solo puede registrarse a las 23:59:59

Un lote pasa físicamente de A a B a las 10:00. El operario solo puede enviar la fecha. Una lectura de A a las 15:00 seguirá coincidiendo con el inventario reconstruido del lote hasta el fin de día; una de B a las 15:00 no coincidirá. Dos traslados del mismo día comparten instante y se ordenan por secuencia. **La posterior unión perfecta de tablas no recuperaría las horas que nunca se capturaron.** Evidencia: `packages/contracts/src/production.ts:139-148`; `packages/domain/src/production/movements.ts:146-158`; `traceability.ts:27-32,261-275` del mismo directorio.

### 8.2 Una consulta `asOf` cambia después de corregir un movimiento

Se consulta stock de una fecha pasada; hoy se corrige el destino/fecha de un movimiento. La misma consulta `asOf` lee el snapshot más reciente y devuelve la historia corregida. Los eventos anteriores siguen disponibles, por lo que la modificación **sí tiene rastro**, pero no hay selección de «conocimiento hasta revisión X»: `atLeast` es un mínimo de frescura, no fijación de versión. Un informe construido solo con esa consulta sería irreproducible sin capturar revisión y dependencias. Evidencia: `packages/domain/src/production/operations.ts:218-238,325-358`; `packages/contracts/src/production.ts:261-264`.

### 8.3 Fase nueva, pero se sigue evaluando la consigna antigua

A medianoche la regla del lote pasa de 2–6 °C a 8–12 °C. Aparece una propuesta; hasta confirmarla, la cámara conserva 2–6 °C incluso si vence el plazo. Una lectura de 7 °C no tiene la misma interpretación bajo ambos criterios. El histórico debe distinguir **exigencia del lote**, **ideal agregado**, **consigna confirmada** y **manual**, no guardar simplemente `plan_id`. Evidencia: `packages/domain/src/production/setpoints.ts:140-159,237-259,320-331,509-537`; `production/plans.ts:68-78`.

### 8.4 Cambiar la zona del lote cambia movimientos sin un `MovementCorrected` por cada uno

Una corrección de `Europe/Madrid` a `Atlantic/Canary` recalcula `occurredAt` de **todos** los movimientos usando el mismo `occurredOn`. `LotCorrected` conserva el snapshot anterior/posterior, pero `movementDetail.changes` consulta solo eventos de movimientos: no mostrará ese cambio de fecha como corrección individual. Un consumidor que revise únicamente ese array concluiría erróneamente que la hora no cambió. Evidencia: `packages/domain/src/production/lot-lifecycle.ts:92-127`; `packages/db/src/repositories/production.ts:127-134`; `packages/domain/src/production/operations.ts:413-427`. Debe cruzarse también el historial del lote.

### 8.5 Un `automaticId` no fija los márgenes ni todos los ocupantes históricos

Se adapta un margen de 2 a 9 sin cambiar el rango; se conserva el identificador automático y origen de confirmación, pero cambian margen/ocupantes. Leer la vista actual y aplicar su margen a todo el intervalo desde `startsAt` reinterpretaría el pasado. El ledger por revisión sí contiene los cambios; el informe debe consumirlo temporalmente, no solo el ID o última vista. Evidencia: `packages/domain/src/production/automatic-context.test.ts:6-48`; `plan-ledger.ts:158-210`; `packages/db/src/repositories/plan-history.ts:20-42`.

### 8.6 Corregir una estancia no produce una revisión sanitaria emitida

El evento de movimiento/lote dispara reconciliación de consignas usando el tiempo actual, no un replay histórico de todas las lecturas e informes. La API de simulación incluso rechaza el pasado y remite al historial. Se conservan piezas para una reconstrucción futura, **no un proceso ya demostrado de «informe original → revisión por dato atrasado»**. Evidencia: `packages/domain/src/production/plans.ts:35-59,131-143`; composición de APIs `packages/contracts/src/index.ts:74-89`; lectores de producción `packages/domain/src/production/operations.ts:325-429`.

Se buscó composición de exposición/informes/recalculado en `packages/**/*.ts`; no se encontró un módulo ni contrato que emita ese resultado sanitario. La web propia solo expone Cuenta y visor de base de datos (`apps/web/src/routes.ts:1-7`; `apps/web/src/App.ts:92-160`). **No se auditaron aquí clientes externos, tarjetas HA ni exportaciones manuales**, por lo que esta ausencia se delimita al backend/web inspeccionados.

### 8.7 «Append-only por convención» no es retención independiente de la aplicación

Una escritura administrativa SQL puede modificar/eliminar el evento sintético sin violar claves o checks; borrar historia de planes elimina sus entradas dependientes. Esto no es un fallo probado del API ni un incidente real, pero contradice interpretar todos esos registros como intrínsecamente inmutables. Resultado ejecutado en §7; esquema `packages/db/src/schema/events.ts:12-36`, `schema/plan-history.ts:13-24,45-67`.

## 9. Decisiones del sistema anterior que no deben heredarse sin aprobación

1. Un solo centro, ubicación inicial Salado obligatoria y entrada al cierre del día siguiente.
2. Movimientos por fecha diaria; orden intradía por secuencia; fechas futuras tratadas como movimientos aceptados pendientes de efectividad, no como una intención que requiera confirmación física.
3. Cantidad entera, sin unidad explícita/mermas, código no único y «Finalizado» como destino terminal que conserva toda la cantidad.
4. División simultánea entre cámaras, selección explícita de procedencia, mezcla total del saldo del origen y pérdida permanente de precisión `mixed` dentro del mismo lote.
5. Fases por edad global del lote, no por tiempo de estancia ni transición manual; reglas específicas por cámara.
6. Copia privada de un plan publicado por lote y publicación posterior sin adopción automática; solo adaptaciones/rebases presentes o futuros.
7. Intersección no ponderada de exigencias; mínimos de márgenes/plazo; un ocupante sin plan/fase impide un ideal compatible para el conjunto.
8. Toda variación del rango ideal necesita confirmación; vencimiento avisa pero no aplica; consigna manual prevalece y al terminar retorna la última automática.
9. Márgenes/contexto con el mismo rango pueden cambiar sin confirmar otra vez.
10. Rechazo de entradas históricas en cámaras hoy archivadas sin fecha histórica de archivo fiable.
11. Borrado lógico de lote solo después de anular movimientos, con historia accesible; motivos obligatorios para unas acciones y ausentes/generados para otras.
12. Límites operativos de 100 destinos, 200 reglas, 32 revisiones futuras y 100 manuales por centro. Son restricciones antiguas, no requisitos acordados.

Referencias: §3-6 y `packages/domain/src/production/manual-setpoints.ts:58-61`. No se recomienda escoger alternativas aquí: son preguntas de producto para resolver antes de fijar invariantes de PostgreSQL.

## 10. Implicaciones verificables para el diseño PostgreSQL nuevo

Estas son exigencias de diseño derivadas del contraste, **no una aprobación de esquema ni implementación**:

1. **Separar tiempo efectivo y tiempo de registro/revisión.** Para movimientos, planes, asignaciones y correcciones se debe poder responder «qué se considera ocurrido» y «qué se sabía al emitir esta revisión». Una sola pareja `created_at/updated_at` no basta.
2. **Decidir la precisión física antes del tipo de columna.** Si se necesitan horas reales, capturar instantes y conservar zona/precisión declarada. No fabricar una hora exacta a partir de un día sin marcar esa incertidumbre. Definir intervalos, por ejemplo `[entrada,salida)`, y el tratamiento de mediciones exactamente en el límite.
3. **No imponer `un solo lote → una cámara abierta` mientras la división siga abierta.** Si se aprueban porciones, identificar porción, origen, cantidad, unidad y precisión de procedencia, con saldo no negativo y conservación. Separar mezcla dentro de un lote de mezcla entre lotes si esta última llegara a requerirse.
4. **Distinguir catálogo/versiones de plan, asignaciones, revisiones privadas y exigencia efectiva.** La relación cámara/lote y la precedencia manual son decisiones explícitas. Conservar regla/versión que justificó cada evaluación; no deducir todo desde el plan actual.
5. **Conservar revisiones y la causalidad entre cambios.** Una corrección de calendario puede afectar muchos movimientos y fases; debe ser visible desde todos los registros afectados sin inventar autores/horas originales. Actor autenticado, motivo, fecha y referencia a la revisión sustituida son datos de primer nivel.
6. **Separar historia durable y vistas actuales sin depender de Alchemy.** PostgreSQL puede mantener revisión histórica y estado actual en transacciones normales; el patrón antiguo no obliga a trasladar íntegramente Domain/event sourcing. Si se usan proyecciones asíncronas, conservar marcas de avance y no presentar una historia incompleta como completa.
7. **Invariantes SQL proporcionales:** claves/FK, cantidades válidas, límites ordenados, secuencias/revisiones únicas y exclusión de intervalos incompatibles donde proceda. Los índices «una asignación abierta» del antiguo no impiden por sí solos todos los solapamientos históricos (`packages/db/src/schema/plans.ts:99-125`). La semántica de simultaneidad debe decidir qué exclusiones son válidas.
8. **Emitir informes como artefactos versionados.** Guardar identidad, alcance/periodo, instante de emisión, revisión de cálculo, versión del algoritmo, referencias a datos/planes/movimientos y documento/contenido emitido. Un recalculado crea revisión con causa; no reemplaza el original ni reutiliza sus límites actuales.
9. **Diseñar explícitamente conservación y acceso a borrados.** Distinguir retirada del uso operativo, corrección, anulación y purga; fijar política con el usuario. Proteger historia emitida mediante permisos/restricciones apropiados y verificar restauración. No inferir certificación o plazo jurídico no acordado.
10. **Criterios de aceptación a exigir a la fase 2:** traslado intradía; dos porciones simultáneas; mezcla con procedencia incierta; corrección retroactiva que cambia una exposición; cambio de zona; plan publicado nuevo sin cambiar un informe anterior; fase que cambia mientras espera confirmación; mismo `automaticId` con distinto contexto; lectura en frontera de estancia; informe revisado que conserva el original; consulta de un lote retirado y restauración demostrada del historial.

## Conclusión para la síntesis

La aplicación anterior **sí ofrece un núcleo serio de trazabilidad de inventario y planes**, incluyendo correcciones y diarios que conviene estudiar. No debe describirse como una simple CRUD que sobrescribe todo. Tampoco debe presentarse como cumplimiento ya probado de la descripción sanitaria: **la precisión temporal diaria, la separación entre exigencia y consigna confirmada, y la ausencia encontrada de composición/emisión histórica son diferencias funcionales importantes**. La evidencia de producción obtenida acredita el Worker y el commit declarado, no una operación sanitaria completa ni su configuración actual.
