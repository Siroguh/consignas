# Revisión en dos fases

Referencia: `requirements.es.md`.

## Fase 1: tres revisores de la aplicación anterior

1. Modelo de datos, planes, movimientos y conservación histórica.
2. Ingesta, Home Assistant, identidad de reportes y garantías operativas.
3. Desviaciones, informes, actuaciones, notificaciones y evidencia sanitaria.

Cada revisor debe distinguir configuración comprobada, implementación en código, evidencia de ejecución y capacidad no demostrada. No debe asumir que la aplicación anterior cumple la descripción. Sus conclusiones deben citar rutas y líneas o pruebas reproducibles. Acceso de solo lectura al código y a la producción anterior; puede escribir exclusivamente su informe asignado en este directorio.

Base local de la aplicación anterior al iniciar la revisión: `/home/hugo/Projects/registros_camaras`, commit `98debc317c9346697382e0fa581f958003c3bfbd`. La coincidencia con el despliegue actual debe verificarse y no darse por supuesta. Home Assistant y las tarjetas tienen sus propios repositorios y versiones.

## Fase 2: tres revisores adversariales de PostgreSQL

Comenzará únicamente cuando los tres revisores de la fase 1 hayan terminado. Cada uno recibirá la descripción de referencia y los tres informes anteriores.

4. Integridad temporal, trazabilidad sanitaria y reproducibilidad.
5. Ingesta, concurrencia, rendimiento y recuperación ante fallos.
6. Sencillez, mantenibilidad, extensibilidad y compatibilidad real con Laravel Rust.

Los tres deben proponer y cuestionar un diseño completo, explicando los compromisos de sus decisiones. Ningún diseño se calificará de perfecto sin evidencias. No implementar tablas, migraciones, infraestructura ni cambios de producción.

## Entrega

Una síntesis contrastará los seis informes con la descripción de referencia, recogerá desacuerdos y preguntas pendientes, y propondrá un esquema de PostgreSQL con tablas, relaciones, restricciones y criterios verificables.

Total solicitado: seis subagentes, tres en cada fase.

## Estado final

Las dos fases están completadas, con exactamente seis subagentes. La segunda comenzó después de recibir los tres informes de la primera.

| Revisor | Informe terminado |
|---|---|
| 1 | [Modelo e historia](01-live-model-history.md) |
| 2 | [Ingesta](02-live-ingestion.md) |
| 3 | [Registros sanitarios](03-live-sanitary-records.md) |
| 4 | [Integridad temporal](04-design-temporal-integrity.md) |
| 5 | [Fiabilidad de ingesta](05-design-ingestion-reliability.md) |
| 6 | [Mantenibilidad](06-design-maintainability.md) |

La comparación y recomendación final están en [07-synthesis.es.md](07-synthesis.es.md). Las propuestas siguen siendo diseño; sus escenarios de aceptación no se han ejecutado como implementación nueva.
