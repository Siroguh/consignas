# Plan de trabajo · OpenTUI y API de Consignas

Para el motor de condiciones, el tratamiento de ausencias y la migración prevalece el [plan de Consignas v2](docs/plan-v2.es.md).

## Objetivo

Cubrir desde OpenTUI las operaciones de negocio que admite la API. Mantener independientes el cliente de terminal y la integración de Home Assistant. Del apartado 8 de la auditoría se incluyen solo la eliminación de incidencias, la corrección de cantidades y el cambio de nombre de plantillas.

## Orden de trabajo y criterios de aceptación

1. **Operaciones sin autoría ni responsables.** Separar los permisos de acceso de los hechos de negocio. Ninguna operación nueva debe identificar a la persona que la realizó. Las consultas, revisiones y comprobantes tampoco deben exponer esa identidad ni permitir asignar responsables. Conservar los registros históricos, fechas, motivos, versiones y evidencias.
2. **Trazabilidad de producción.** Desde el lote, consultar la recepción, las revisiones originales y posteriores, las lagunas, las porciones consumidas y vigentes y los movimientos. Recorrer operaciones y consignas con cursores independientes. Abrir la historia de altas tardías, incidencias y actuaciones, incluida la de una actuación concreta.
3. **Cámaras, planes y evaluaciones.** Consultar el plan por día o instante, los sensores por instante, las consignas manuales y sus finalizaciones, las ediciones de planes y los cambios de catálogo y asignaciones. Configurar reglas de cámara y de etapa. Consultar avisos y errores, incluso sin incidencia, con su evidencia y mediciones. Separar el progreso de la evaluación actual del archivo de ejecuciones v1.
4. **Mediciones y diagnóstico.** Permitir periodos pasados de hasta 31 días. Mostrar los resúmenes originales de cinco minutos, su procedencia y la cobertura física. Analizar desviaciones con límites y duración configurables, distinguiendo tiempo medido y desconocido. Consultar fuentes, sensores por fuente y procesamiento, también de elementos archivados. No interpolar ni convertir estadísticas recuperadas en muestras físicas.
5. **Filtros y edición avanzada.** Combinar filtros de incidencias. Editar altas incompletas, insertar, quitar y reordenar movimientos preservando sus ramas. Corregir campos o descendientes con revisión de efectos. Copiar directamente un plan vigente sin perder borradores. Mantener la asignación fija como opción habitual y ofrecer por separado periodos, incertidumbre, huecos y desvinculación completa.
6. **Correcciones de negocio.** Eliminar incidencias de la gestión conservando su evidencia. Corregir la cantidad inicial con revisión previa de traslados completos, parciales y restos. Renombrar una plantilla sin cambiar el código ni sus versiones publicadas.
7. **Verificación y entrega.** Probar lecturas con permisos de consulta, navegación, paginación, cambios de ramas, validación de intervalos, confirmaciones, revisiones concurrentes y reintentos. Comprobar tipos, formato, pruebas y análisis estático del cliente y del servidor con datos internos. Fusionar tras superar la CI y desplegar las imágenes publicadas en Dokploy.

## Límites

No modificar los datos de producción, importar datos reales al entorno local, cambiar asignaciones existentes automáticamente ni alterar la configuración de Home Assistant. Conservar los lotes locales y las referencias previstas para los sensores pendientes de instalación.
