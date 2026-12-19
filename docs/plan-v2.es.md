# Consignas v2 · Plan de diseño y migración

## Objetivo y límites

Reconstruir para cada lote dónde estuvo, qué condiciones necesitaba, qué consigna se aplicó, qué registró Home Assistant, cuándo se incumplió una regla y qué actuaciones hubo. Rigen las [reglas de producción](database-plan.es.md). Este plan sustituye el requisito de abrir cada ejecución rutinaria de v1: se consulta un periodo, una desviación o el archivo histórico.

La medición de referencia en producción atribuyó 4,80 de 5,63 GB a `deviation_runs` y `deviation_run_references`. En dos evaluaciones de la cámara 408 coincidían 6.640 de 6.644 intervalos y las 3.339 referencias. La persistencia debe crecer con las mediciones, los hechos y las correcciones, nunca con el número de veces que se consulta el mismo pasado.

## Arquitectura

- PostgreSQL y el servidor Laravel for Rust son los únicos responsables de las reglas de producción, permisos, clasificación, cobertura, umbrales, plazos y consecuencias de las correcciones. Consultar primero los manuales de la versión instalada mediante `.agents/skills/writing-laravel-rust-apps/scripts/docs-path.sh`. Usar migraciones hacia delante, acciones de dominio pequeñas, handlers de recursos y tareas finas.
- Una API de datos y operaciones sirve a clientes independientes. OpenTUI local y web (ttyd) ejecutan el mismo programa. Las tarjetas de Home Assistant presentan los mismos resultados; su integración agrega, envía y recupera mediciones. Ni los clientes ni el transporte deciden si existe una desviación.
- Elegimos evaluar periodos sobre las mediciones canónicas. Un motor incremental ahorraría lecturas, pero necesitaría además reconstruir los contadores por estancia y regla al corregir el pasado. Para 8 horas bastan 96 ventanas por sensor para verificar el umbral actual. Compartir la lectura entre lotes y ampliar hasta las fronteras reales cuando haga falta. Un solo algoritmo para el presente, el histórico y las correcciones; sin contadores persistentes por lote, fotografías, hashes de cálculo, referencias por muestra ni invalidación global.

## Motor de avisos, errores e incidencias

Separar la **condición** observada, la **regla temporal**, la **gravedad** (`warning` o `error`) y la **gestión** (`open_incident`). Un error de captura no prueba daño al producto. Una incidencia es un expediente con actuaciones y cierre humano, no un tercer color. Ocho horas es solo el valor heredado si se omiten las reglas del plan. No hay un plazo universal. Se pueden combinar varios escalones para una misma magnitud y distintos plazos de recuperación.

- Las versiones de planes gobiernan los límites naturales por etapa y lote. Cada regla puede añadir `response` con `severity`, `open_incident`, `recovery_minutes` y `title`. Por compatibilidad la omisión equivale a error con expediente y recuperación inmediata al cesar el hecho. El cruce solo posible se muestra como aviso de incertidumbre sin expediente.
- Las versiones de reglas de cámara se aplican por sensor asignado, incluso sin existencias, sin depender de un plan. Se pueden vigilar temperaturas o humedades por encima, por debajo o fuera de un intervalo absoluto, ausencia de datos válidos y muestras inválidas. No comunicar como exposición de lote los fallos técnicos. La recuperación exige que la condición deje de cumplirse durante el plazo configurado; los huecos no prueban recuperación física. No unir periodos de distintas asignaciones, reglas o versiones.
- Las publicaciones son inmutables, idempotentes por comando y protegidas frente a ediciones concurrentes. Sustituir el conjunto completo de la cámara desde el siguiente límite de cinco minutos; un conjunto vacío desactiva las reglas sin borrar el pasado. Los clientes pueden descubrir las condiciones admitidas y consultar, filtrar y gestionar resultados por API. Incorporar nuevas condiciones implementando su clasificación en el servidor y declarando sus parámetros, sin ejecutar expresiones arbitrarias ni duplicar el cálculo temporal en clientes.
- Guardar una alerta por episodio, con sus límites, configuración, cruce, estado y ámbito. Las rectificaciones y recuperaciones conservan la evidencia anterior; el mero avance del reloj no genera revisiones humanas. La consulta del archivo de ejecuciones es exclusiva de v1.

### Configuración por API

`GET /api/alert-conditions` indica las condiciones y sus límites necesarios, las reglas iniciales de etapa (`plan_rules`) y la respuesta heredada (`plan_response`). Consultar la revisión más reciente con `GET /api/chambers/{id}/alert-rule-versions`. Publicar en la misma ruta con `POST`, un UUID nuevo por cambio y la revisión leída (cero para la primera). En caso de reintento enviar el mismo cuerpo. Ante un conflicto de revisión, revisar la última versión antes de volver a publicar.

Ejemplo ilustrativo para una cámara: avisar tras 15 minutos continuos por encima de 8 °C y abrir una incidencia si se acumula una hora en dos. Cada sensor de temperatura se evalúa por separado. Estos valores no modifican ningún plan.

```json
{
  "command_id": "4e977185-b7e4-4266-aa4f-43101cb8a18e",
  "expected_revision": 0,
  "reason": "Vigilancia de temperatura",
  "rules": [
    {
      "key": "temperatura_aviso", "metric": "temperature", "condition": "above",
      "maximum": "8", "duration_minutes": 15,
      "response": {"severity": "warning", "open_incident": false}
    },
    {
      "key": "temperatura_persistente", "metric": "temperature", "condition": "above",
      "maximum": "8", "duration_minutes": 60, "window_minutes": 120,
      "response": {"severity": "error", "open_incident": true, "recovery_minutes": 10}
    }
  ]
}
```

Para limitar una regla a una sonda, añadir `sensor_id`. En las etapas del plan se mantienen `duration_hours`, `window_hours`, `mode` y los márgenes relativos; `response` tiene el mismo significado. `GET /api/alerts` admite filtros por cámara, lote, sensor, gravedad, condición, actividad, retirada y periodo. `GET /api/alerts/{id}` identifica el expediente si lo hay; `/api/alerts/{id}/measurements` devuelve las mediciones canónicas actuales del episodio.

## Orden de construcción y criterios de aceptación

1. **Observación y calidad.** Confiar en Home Assistant. Conservar indefinidamente una ventana UTC `[inicio, fin)` de cinco minutos por sensor con datos, incluso en cámaras vacías. Guardar suma, recuentos numérico y total, extremos, primera y última observación y procedencia. Usar las muestras válidas, señalar las inválidas. Sin muestras no hay fila, cero, interpolación ni arrastre. Una ventana abierta no se clasifica. Una frontera incompatible con la atribución de la media deja incertidumbre. No confundir una lectura extrema válida con un defecto de captura.
2. **Clasificación y duración.** Comparar la media con límites inclusivos de la etapa más los márgenes explícitos. Mínimo y máximo describen picos, no duraciones. Cualquier sensor requerido válidamente fuera acredita el incumplimiento; para afirmar conformidad deben cumplir todos. El resto es desconocido. Separar visualmente objetivo e intervalo aceptable: si ambos extremos valen 4,5 °C, 4,49 °C queda fuera; no introducir tolerancias sin decisión de producción.
3. **Reglas.** Ocho horas continuas por defecto, configurables por etapa y magnitud. En continuas, una lectura conforme corta ambas rachas, una desconocida corta la cierta y solo prolonga la posible. En acumuladas, sumar tiempo observado fuera en la ventana móvil exacta; la cota superior incluye huecos. Si solo la cota superior alcanza el umbral y hay tiempo medido fuera, advertir incertidumbre. El silencio solo es un problema de captura. Nunca abrir un expediente por una posibilidad. Probar 7 h 55, 8 h exactas, 12 h sin duplicación, 6 h fuera + 1 h desconocida + 2 h fuera y las dos recuperaciones posibles.
4. **Estancia y cámara.** Resolver ocupación conocida, asignaciones históricas y plan natural del lote, sin sustituirlo por la consigna aplicada. Respetar entrada en 102, traslado a los 15 días, referencia más antigua, divisiones, cantidades, altas tardías, finalización y excepciones manuales. Las porciones simultáneas no multiplican tiempo. Una nueva estancia, etapa o regla delimita el cálculo. Edad y movimientos por calendario de Madrid; duraciones por tiempo real, incluidos cambios de hora. No asignar una cámara a un recorrido desconocido.
5. **Episodios y expedientes.** Guardar por separado los episodios confirmados y los avisos de incertidumbre, con ámbito, regla y política, límites, inicio, cruce, fin y estado. Mantener el progreso por cámara. No crear revisiones por el paso del tiempo; la falta de cobertura posterior no demuestra recuperación. Conservar las actuaciones, motivos, correcciones y cierres humanos independientemente de la recuperación física. Vincular retiradas, reapariciones, divisiones y fusiones sin mover actuaciones entre expedientes. Conservar el antes y después de una rectificación significativa, no cada cálculo intermedio. Las incidencias de consigna aplicada siguen siendo independientes.
6. **Cambios y programación.** Evaluar cada cinco minutos hasta el último cierre con dos minutos de cortesía, aun durante el silencio. Retomar desde el último corte correcto tras una parada. Fusionar periodos afectados por lecturas tardías o cambios de estancia, origen, plan o sensor; cubrir origen, destino, descendientes y lotes finalizados. En continuas, extender hasta un reinicio inequívoco; en acumuladas, incluir la ventana previa y propagar su influencia hacia delante. No imponer 48 h a correcciones históricas. Publicar atómicamente y descartar trabajo obsoleto. Sin cambios ni cortes pendientes no escribir. Sincronizar producción al operar, al vencer plazos y al cambiar el día en Madrid; recuperar vencimientos omitidos.
7. **API y clientes.** Mantener contratos de lotes, movimientos, planes, gestión y captura. Exponer condiciones de cámara, cobertura, progreso, episodios, sus mediciones y problemas de datos. Sustituir en OpenTUI el historial de ejecuciones y el cálculo de minutos del mapa por resultados del servidor. Mostrar por separado tiempo medido y desconocido en diagnósticos, terminal y tarjetas. Mantener los campos de inicio, cruce, fin y actividad que consumen las tarjetas. Conservar acceso diferenciado al histórico v1.
8. **Recuperación.** Conservar cola SQLite, envío idempotente y prioridad de captura directa; Recorder completa huecos sin sumar dos fuentes ni degradar una ventana. Mantener el recibo compatible mientras lo valide el emisor. Agrupar huecos contiguos por sensor, revisar cada 15 minutos, reintentar cada hora dentro de la retención, revisar las últimas 48 h cada noche y permitir recuperación por periodo. Identificar huecos no recuperables. Conservar estadísticas ponderadas nativas como histórico auxiliar diferenciado, sin convertirlas en muestras ni duplicar indefinidamente la captura ordinaria.

## Transición verificable

Trabajar en la rama `feat/consignas-v2`, con una base local `consignas_v2` y otra de pruebas `consignas_v2_test` en el mismo PostgreSQL de desarrollo. No importar producción a desarrollo. Ensayar sobre copias y casos internos, también con incidencias gestionadas. Mantener el origen recuperable y el archivo v1 de solo lectura durante el cambio.

- Preservar identificadores, catálogos, asignaciones, mediciones, versiones, lotes, piezas, recorridos, consignas, expedientes y actuaciones. Comparar por sensor y fecha sumas, recuentos y extremos, y por lote cantidades y procedencias. Comprobar vínculos y secuencias además de contar filas.
- Transformar resultados y enlaces de revisiones antes de retirar dependencias protegidas por claves foráneas. Distinguir conclusiones antiguas de las recalculadas; documentar en el expediente las que cambian por la política de ausencias. Nunca atribuir una evaluación histórica a datos que no utilizó. La reproducción exacta de cada ejecución informática deja de ser un requisito.
- Reconstruir progreso, cobertura y episodios desde datos canónicos. Comparar cálculo completo y por tramos, reinicios, correcciones concurrentes y reenvíos. El mismo periodo procesado dos veces debe conservar identidades y actuaciones sin duplicados. Verificar los contratos con pruebas internas de servidor y clientes antes de cambiar el escritor. No retirar el archivo ni desplegar como parte del desarrollo local.
