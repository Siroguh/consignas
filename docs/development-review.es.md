# Revisión de cierre del desarrollo

Revisión del 8 de diciembre de 2026 sobre el código del commit `69daa3f` y las instrucciones posteriores del usuario. La autoridad de negocio sigue siendo [database-plan.es.md](database-plan.es.md). Este documento registra estado de desarrollo, no nuevas reglas de negocio.

## Alcance vigente y rectificación

El trabajo actual es terminar y verificar la aplicación. El despliegue y la activación están detenidos por indicación expresa del usuario. La afirmación anterior de que solo faltaba desplegar fue prematura.

En el chat se completaron ingesta, interpretación, catálogos, planes, producción, incidencias y recuperación. Después se preparó y verificó un contenedor local. A continuación se inició indebidamente trabajo de infraestructura: se consultaron accesos y se creó un proyecto vacío en Dokploy. Se comprobó que no contenía aplicaciones, bases de datos ni servicios y se eliminó tras la corrección del usuario. No se creó el receptor HTTPS, su túnel ni su base de datos de producción.

Anteriormente se habían copiado los archivos de la integración 0.2.0 a Home Assistant, sin activarla. Esa copia no acredita captura real contra el backend nuevo. El uso anterior de Studio Code Server fue seguido por una prohibición expresa de utilizarlo para instalación o despliegue, registrada en `AGENTS.md`.

## Implementación y evidencia localizada

| Bloque | Implementación | Verificación existente |
|---|---|---|
| Custodia, bytes originales, reintentos, conflictos y cuarentena | `src/actions/ingestion.rs`, migraciones de ingesta | `tests/ingestion_batches.rs`, `tests/ingestion_schema.rs` |
| Interpretación, correcciones, resolución de identidades y leases | `ingestion_processing.rs`, `observation_versions.rs`, `report_identity_resolutions.rs` | `tests/ingestion_processing.rs`, `tests/evidence_review.rs`, `tests/deviation_processing.rs` |
| Catálogo y atribución histórica | Acciones de sensores, mapas e importación | `tests/sensor_api.rs`, `tests/sensor_mappings.rs`, `tests/catalogue_api.rs` |
| Planes versionados, asignación fechada, día 1 y cambios de hora | `plans.rs`, `chamber_plans.rs`, `plan_stages.rs` | `tests/plan_api.rs`, `tests/chamber_plans.rs` |
| Recepción, división, movimientos, referencia y consignas manuales | `production.rs`, `movement_revisions.rs`, `chamber_control.rs`, `manual_setpoints.rs` | `tests/production_control.rs` |
| Cobertura, desviaciones e incidencias persistentes | `sensor_coverage.rs`, `deviation_context.rs`, `deviation_episodes.rs`, `deviation_processing.rs` | `tests/sensor_coverage.rs`, `tests/sensor_deviations.rs`, `tests/deviation_processing.rs` |
| Gestión humana e historial de actuaciones | `incidents.rs`, `setpoint_incidents.rs` | `tests/incidents.rs`, `tests/production_control.rs` |
| Recuperación Recorder, spool, páginas y eventos | `src/actions/recovery.rs`, integración HA | `tests/recovery.rs`, pruebas Python y `test_backend_e2e.py` |

El chat registra 143 pruebas Rust y 40 Python aprobadas, incluida la prueba E2E optativa. Esta revisión no vuelve a ejecutarlas: inspecciona el alcance de las pruebas y no convierte esos resultados en garantía de todos los criterios del plan.

Verificación posterior del bloque de reconstrucción de movimientos: 151 pruebas Rust aprobadas, incluyendo ocho casos nuevos; Clippy con `-D warnings` y comprobación de diferencias sin errores. Tras optimizar el recorrido del grafo se repitieron las 49 pruebas de producción y evaluación afectadas. La migración nueva se verifica en las bases aisladas de pruebas. Esto no sustituye los ensayos de concurrencia real, carga y restauración pendientes.

Verificación posterior de fichas de lote: 161 pruebas Rust aprobadas, incluyendo diez casos nuevos de revisión de código/origen, historiales, permisos, referencias de cámaras, consignas manuales, lotes finalizados y recálculo con evidencias fijadas. Clippy con `-D warnings` pasa; la migración se verifica en las bases aisladas de pruebas.

Verificación posterior de correcciones de evidencia e identidades: 171 pruebas Rust aprobadas, incluyendo diez casos nuevos de API, permisos, idempotencia, calidad/exclusión, equivalencia/revocación, evidencia sobrevenida, restricciones PostgreSQL y recálculo con referencias exactas. Clippy con `-D warnings`, formato y comprobación de diferencias pasan. La migración se verifica en bases aisladas; los ensayos reales entre conexiones y de fallos siguen pendientes.

## Diferencias y puntos de cierre

1. **Correcciones de producción.** La revisión inicial detectó que se rechazaba corregir un movimiento con descendientes. El trabajo posterior añade reconstrucción transaccional de todas sus ramas, selección explícita de procedencias cuando una rama desaparece, revisiones esperadas del recorrido, validación de cantidades/fechas y recálculo de las estancias. Los originales se conservan; cada revisión reconstruida identifica el comando raíz de la corrección. La API y las restricciones PostgreSQL impiden publicar recorridos parciales. La ficha de código y fecha de origen también dispone de `lot_revisions` y API de publicación/consulta: conserva la recepción, actualiza edades y referencias y fija la revisión utilizada por los nuevos cálculos. Las cantidades y unidades siguen siendo evidencia de producción; las decisiones P7 sobre mermas y mezclas permanecen abiertas.
2. **Resolución explícita de identidades.** La revisión inicial detectó que faltaba el flujo I2. Ahora `report_identity_resolutions` ofrece publicación/consulta autenticada de equivalencias y revocaciones, selección expresa del representante, evidencia, revisión esperada y comprobación de las variantes revisadas. Las cadenas rechazan ciclos y representantes incompatibles, también en PostgreSQL. Una variante nueva suspende la equivalencia hasta nueva revisión. Directo y Recorder conservan sus originales; no se deduplican por hora/valor.
3. **Corrección operativa de observaciones.** La revisión inicial encontró soporte de esquema y pruebas SQL, sin acción operativa. Ahora existe API de corrección y consulta histórica de valor, unidad, instante, calidad y exclusión, con autor, motivo, revisión esperada e idempotencia. La cobertura aplica la revisión vigente y los cálculos sellados conservan referencias tipadas, también a evidencia excluida y resoluciones. Las pruebas HTTP verifican recálculo, rechazo de publicaciones obsoletas, retirada y reaparición de hechos, preservando actuaciones y cálculos anteriores.
4. **Pruebas de concurrencia y fallos.** Las pruebas actuales cubren fencing, rollback, reenvío tras ACK perdido, concurrencia del spool y salida abrupta del proceso local después de persistir. La prueba E2E usa PostgreSQL y HTTP reales, con Recorder de prueba. Falta acreditar carreras del backend entre conexiones independientes y caídas en sus fronteras de commit; no basta con simular secuencialmente leases vencidos.
5. **Capacidad y restauración.** No se han acreditado carga sostenida con directo e histórico simultáneos, latencia ACK, crecimiento de datos/WAL, autonomía ni recuperación de una base restaurada por detrás de ACKs emitidos. El plan exige medir y probar estas propiedades; los ensayos aislados pueden prepararse durante desarrollo, sin activar producción. Las medidas reales de HA y las decisiones de retención/RPO siguen pendientes.
6. **Documentación desactualizada.** El README aún afirmaba que faltaba el worker de producción/evaluación; se corrigió contrastándolo con las acciones y el scheduler existentes. El diccionario del plan es propuesto: sus nombres no son un inventario de migraciones ya implementadas.

## Decisiones que no deben inventarse

- P2 conserva preguntas sobre orden intradía y fechas futuras. Actualmente se rechazan movimientos futuros y se exige selección explícita al relevar una referencia entre varios lotes más antiguos empatados; ello no resuelve toda la decisión de negocio.
- P5 mantiene las ocho horas como valor provisional configurable.
- P6 tiene separación implementada entre estado del hecho y gestión humana; el detalle sanitario permanece aplazado.
- P7 conserva pendientes mermas y mezclas; división con cantidades exactas no implementa por sí sola esas operaciones.
- P8 conserva pendientes políticas especializadas de relojes y redundancia.
- Formularios/documentos sanitarios detallados y avisos siguen aplazados. La interfaz operativa fue descartada por el usuario.

## Orden de continuación

1. Añadir verificación de concurrencia real y fallos del backend en entornos aislados. Las correcciones de producción, ficha y evidencia ya tienen pruebas de revisiones esperadas y rollback; esto no acredita por sí solo las carreras entre conexiones.
2. Preparar ensayos reproducibles de capacidad y restauración y registrar qué decisiones operativas siguen abiertas.

El desarrollo no debe declararse terminado por tener el contenedor preparado ni sustituirse por trabajo de despliegue.
