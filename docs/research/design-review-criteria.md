# Criterios comunes de la revisión adversarial

## Alcance y autoridad

La referencia normativa de este trabajo es `requirements.es.md`. Los informes `01-live-model-history.md`, `02-live-ingestion.md` y `03-live-sanitary-records.md` aportan evidencia de la aplicación anterior. Una capacidad antigua no se convierte automáticamente en requisito del nuevo sistema. Un defecto antiguo no es comportamiento que deba conservarse.

El usuario solicita una propuesta de base de datos, no su implementación. Laravel Rust y PostgreSQL externo están confirmados; Docker es el empaquetado previsto. No usar Alchemy. No elegir proveedor, canales, políticas sanitarias, reglas de fase ni reglas de precedencia sin señalar la decisión pendiente.

## Entrega requerida a cada revisor de la fase 2

1. Proponer un esquema completo y comprensible con tablas, columnas principales y tipos, claves, restricciones, índices y relaciones. Explicar el propósito de cada tabla y cuáles son necesarias para el primer incremento.
2. Relacionar cada requisito con datos persistidos, operaciones transaccionales y evidencia consultable.
3. Distinguir hechos originales, correcciones, definiciones versionadas, resultados calculados y documentos emitidos. Explicar qué es editable, qué se conserva y cómo se consulta el estado conocido en una fecha frente al estado corregido.
4. Atacar su propia propuesta: al menos cinco contraejemplos concretos, compromisos y límites. No denominarla perfecta sin evidencia.
5. Examinar los escenarios de abajo. Indicar la restricción o prueba que demostraría cada garantía, sin convertir simples recomendaciones en hechos verificados.
6. Contrastar el diseño con las APIs/documentación instaladas de Laravel Rust 0.2.0. Distinguir capacidades nativas, SQL PostgreSQL específico y código de aplicación necesario.
7. Identificar decisiones del usuario imprescindibles y qué partes pueden diseñarse sin tomarlas.
8. Guardar el informe en el archivo asignado, con tablas y Mermaid cuando aporten claridad. No crear código ni migraciones.

## Escenarios adversariales compartidos

| Escenario | Pregunta que debe resolver el diseño |
|---|---|
| Dos reportes distintos, mismo valor y timestamp | ¿Conserva ambos sin confundir identidad con contenido? |
| Reintento de un reporte tras pérdida de la respuesta | ¿Se confirma lo ya persistido sin duplicarlo? |
| Un mismo evento llega por directo y por recuperación histórica | ¿Qué evidencia permite identificarlo como el mismo, y qué ocurre si esa identidad no está disponible? |
| Un mismo identificador llega con contenido contradictorio | ¿Cómo se conserva y resuelve el conflicto sin sobrescribir evidencia? |
| Un sensor cambia de cámara y llega una lectura antigua | ¿La atribución usa el tiempo observado y la asignación histórica? |
| Lectura desconocida, fallo del sensor y silencio de transporte | ¿Se distinguen y se conserva la evidencia de cada caso? |
| Un plan cambia después de detectar una desviación | ¿Se mantiene identificable la definición utilizada originalmente? |
| Movimiento corregido retroactivamente | ¿Pueden consultarse el registro anterior, la corrección, su autor y motivo, y el nuevo resultado? |
| Un lote se divide o tiene estancias simultáneas | ¿Se reconoce la decisión pendiente y se evita imponer una regla de negocio accidental? |
| Cambio de fase o de cámara exactamente en un límite temporal | ¿La semántica de intervalos evita huecos y doble atribución? |
| Datos nuevos cierran un hueco o unen/separan episodios | ¿Se revisan los cálculos conservando la historia y sin duplicar automáticamente alertas? |
| Informe ya emitido, seguido de una corrección histórica | ¿Puede recuperarse el contenido exacto del documento original y distinguir su revisión? |
| Fallo después del commit y antes de encolar | ¿Existe trabajo pendiente persistido que permita la recuperación? |
| Dos trabajadores procesan el mismo intervalo | ¿Se evitan resultados contradictorios y envíos duplicados sin bloquear la captura? |
| Proveedor acepta un aviso y se pierde la respuesta | ¿Se representa la incertidumbre sin prometer entrega exactamente una vez? |
| Importación grande mientras llegan lecturas nuevas | ¿La estrategia de escritura, índices y planificación permite progreso independiente? |
| Archivo o borrado de una cámara, sensor, usuario o plan | ¿Qué restricciones preservan las referencias de los registros sanitarios? |
| Pérdida o sustitución de un archivo emitido | ¿Los metadatos, contenido y almacenamiento permiten verificar y recuperar la evidencia? |
| Cambio de algoritmo de cálculo | ¿El informe identifica la versión utilizada y conserva los resultados anteriores? |
| Crecimiento de lecturas y conservación prolongada | ¿Cuándo particionar o archivar, y qué consecuencias tiene para claves únicas, referencias y consultas? |

## Documentación del framework ya contrastada

Localizador reproducible: `.agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh`. Consultar las guías de la versión realmente instalada, no trasladar APIs de Laravel PHP.

| Hecho documentado en Laravel Rust 0.2.0 | Consecuencia para la revisión |
|---|---|
| `database.md`: PostgreSQL está soportado por SQLx; conexiones mediante `DATABASE_URL`, apertura perezosa y pool configurable | Dimensionar conexiones por proceso; arrancar la aplicación no demuestra que PostgreSQL esté accesible |
| `database.md`: `db::transaction` incorpora consultas de la misma conexión y permite savepoints | Aprovechar una transacción PostgreSQL para los invariantes relacionados |
| `queues.md`, sección Database transactions: el dispatch se realiza después del commit; puede fallar después de guardar datos | No afirmar atomicidad entre guardar datos y encolar por usar dispatch dentro de una transacción |
| `models.md`, secciones Inserting many rows y Which writes run hooks and events: bulk insert/upsert omite hooks y eventos de modelos | Las garantías de ingesta y trabajo derivado no pueden depender únicamente de esos hooks |
| `model-relationships.md`: relaciones explícitas y carga anticipada; no lazy loading | Usar relaciones simples y evitar consultas por cada lectura en el camino de ingesta |
| `migrations.md`: migraciones forward-only; `AnyTransaction` agrupa cambio y registro de migración en PostgreSQL | Diseñar evolución con nuevas migraciones; no editar migraciones desplegadas |
| `schema.md`: claves foráneas, restricciones check, índices compuestos; `.online()` para índices concurrentes fuera de transacción | Indicar SQL específico cuando las garantías temporales excedan el constructor estándar |
| `schema.md` y `database.md`: `timestamp()` genera TIMESTAMP con convención UTC; `Timestamp` acepta también TIMESTAMPTZ | No confundir la API del constructor con el tipo PostgreSQL resultante |
| `time.md` y `database.md`: precisión temporal por defecto de microsegundos | Identidad de observaciones independiente de la precisión del timestamp |
| `queues.md`: intento por defecto 1; concurrencia explícita; trabajos interrumpidos pueden recuperarse | Configurar y probar reintentos; los efectos deben soportar repetición |
| `notifications.md`: un trabajo por destinatario y canal; aceptación del proveedor no acredita entrega final | Persistir los estados de negocio y envío que necesite el historial, distinguiendo su significado |
| `testing.md`: refresh_database crea copias y usa transacciones revertidas; queues sync por defecto | Las pruebas de crash/commit/visibilidad entre procesos necesitan pruebas adicionales reales |
| `migrations.md`: el starter incluye cache, sesiones y tablas de colas; los workflows requieren cinco tablas adicionales | Justificar infraestructura extra por un caso real, no por disponibilidad del framework |

## Criterio de selección

Priorizar correspondencia con los requisitos, integridad histórica demostrable, claridad y pocas operaciones en el camino de escritura. Comparar después extensibilidad, coste de almacenamiento, consultas y operación. Las garantías pendientes de pruebas deben figurar como tales. Las decisiones contradictorias entre revisores se expondrán en la síntesis, no se ocultarán con una votación.
