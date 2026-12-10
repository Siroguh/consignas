# Plan de implementación y despliegue: recepción obligatoria en 102

## Objetivo

Completar el CRUD y la interfaz compartida de Consignas, imponer el proceso inicial de los lotes, publicarlo e instalarlo en Dokploy. Después del despliegue se pedirán nuevamente los datos de los lotes antes de introducirlos en producción.

## 1. Regla de negocio

- Toda recepción nueva entra en la cámara **102**. El usuario no elige otra cámara inicial.
- La estancia inicial es de **15 días naturales**, utilizando el calendario de **Europe/Madrid**.
- **Salida de 102 = fecha de entrada + 15 días.**
- **Entrada en la cámara siguiente = fecha de salida de 102.**
- Las fechas de salida y de entrada en destino se calculan en el backend y no son editables por separado.
- Al registrar el lote se indica la cámara siguiente, que debe estar activa y ser distinta de 102.
- La transición inicial traslada todas las piezas del lote. No admite divisiones ni salidas manuales anticipadas.
- El cambio de cámara conserva la identidad, las piezas y la antigüedad del lote.
- La duración obligatoria de esta estancia no se modifica al editar un plan de temperatura y humedad.

### Cómo se cuentan los días

Desde un jueves de entrada hasta el jueves siguiente transcurren 7 días; hasta el segundo jueves, 14; hasta el viernes siguiente, **15**. Contar ambos extremos produce 16 fechas de calendario, pero el tiempo transcurrido entre las fechas es de 15 días.

El cálculo es por fechas civiles, no por bloques de 360 horas. Los cambios de hora no alteran la fecha de salida. La pauta jueves–viernes confirma el intervalo; no añade una restricción que impida registrar una entrada real en otro día de la semana.

## 2. Datos de referencia pendientes de nueva confirmación

| Lote | Piezas | Entrada en 102, jueves | Salida de 102, viernes | Entrada en destino | Destino |
|---|---:|---|---|---|---|
| 2026/422601 | 555 | 15/10/2026 | 30/10/2026 | 30/10/2026 | 407 |
| 2026/432601 | 776 | 22/10/2026 | 06/11/2026 | 06/11/2026 | 407 |
| 2026/462601 | 747 | 12/11/2026 | 27/11/2026 | 27/11/2026 | 407 |

Las tres salidas coinciden con entrada más 15 días naturales. Suman **2.078 piezas**, conservadas como **tres lotes independientes**.

**Esta tabla es una referencia para el plan, no una autorización para cargar los datos ahora.** Después de instalar y verificar la aplicación en Dokploy, se pedirán nuevamente los lotes, cantidades, fechas iniciales y destinos. La carga esperará la respuesta del usuario.

## 3. Modelo y API

1. Registrar una admisión por lote con cámara inicial, fecha de entrada, destino y vencimiento calculado.
2. Conservar la admisión original y sus correcciones como revisiones atribuidas a un autor, con motivo y fecha de registro.
3. Hacer que el alta de la API utilice obligatoriamente este proceso. Rechazar cámaras iniciales alternativas y fechas independientes incompatibles, incluso cuando se envíen directamente a la API.
4. Exponer consulta de la admisión, corrección conjunta y su historial mediante recursos propios.
5. Proteger la transición inicial frente a los endpoints de movimientos y sus correcciones antiguas, incluidas las modificaciones indirectas de descendientes.
6. Mantener las operaciones posteriores de traslado, división, finalización y corrección de los lotes, conservando cantidades y procedencias.
7. Conservar la historia de los lotes anteriores a la nueva regla sin inventarles una recepción o un recorrido distintos.

## 4. Automatismo de los 15 días

1. Mientras el vencimiento sea futuro, mantener las piezas en 102 y mostrar la transición como programada.
2. Procesar las transiciones vencidas mediante el programador de la aplicación, que ejecuta `production:sync` cada minuto.
3. Guardar movimiento, consumo de la porción inicial y resultado de procesamiento en una misma transacción.
4. Reutilizar la identidad de la transición para que dos ejecuciones o un reintento no dupliquen piezas ni movimientos.
5. Recuperar vencimientos pendientes después de una parada conservando su fecha calculada, aunque se registren más tarde.
6. Admitir registros históricos con entradas intercaladas, sin exigir que el orden de introducción coincida con el orden de todas las operaciones de las cámaras.
7. Sincronizar el control actual sin presentar a los ocupantes actuales como si hubieran estado presentes en una instantánea histórica.
8. Mantener una referencia de cámara elegible; cuando el automatismo deba resolver un empate de antigüedad, seleccionar de forma determinista y conservar la atribución.

## 5. Correcciones e integridad

- La fecha inicial y el destino se corrigen mediante la admisión, no cambiando aisladamente la salida de 102.
- Una corrección recalcula el vencimiento y reconstruye la transición y los movimientos posteriores compatibles.
- Antes de publicar una corrección que afecte a hechos de movimientos posteriores, mostrar cada cambio y obtener su revisión y confirmación expresa. Vincular la confirmación a las revisiones examinadas y rechazarla si el recorrido cambia entretanto.
- Si una corrección deja una salida posterior antes de su entrada o rompe las cantidades, rechazarla íntegramente y explicar el conflicto.
- Si la fecha corregida deja el vencimiento en el futuro, conservar la transición anterior en el historial y dejar la transición vigente programada hasta su nuevo vencimiento.
- Incrementar las revisiones necesarias para que un formulario abierto antes de la corrección no pueda sobrescribirla silenciosamente.
- Conservar el borrador ante conflictos. Cargar el estado actual exige una acción explícita del usuario.
- Impedir archivar la cámara 102 y las cámaras necesarias como destino de admisiones todavía pendientes.

### Información incompleta

- Permitir guardar los datos conocidos con campos o tramos pendientes; conservar información no exige declarar un recorrido completo.
- Diferenciar el guardado parcial de la publicación de operaciones productivas, que siguen requiriendo datos suficientes para validar fechas, cantidades y procedencias.
- Distinguir primer destino, última ubicación conocida y distribución actual confirmada. Una distribución actual puede estar confirmada aunque falten tramos históricos; no rellenar estos tramos como estancias continuas por defecto.
- Calcular el control desde la ocupación actual confirmada, incluidas sus posibles divisiones. No convertir ubicaciones desconocidas en ocupación supuesta ni piezas pendientes de localizar en cantidades cero o finalizadas.
- Evaluar únicamente las estancias conocidas con los planes y asignaciones efectivos. Separar falta de recorrido, falta de plan y falta de lecturas, conservando la política de ausencia de lecturas cuando sí existe una estancia evaluable.

## 6. Interfaz y componentes compartidos

1. Mantener los componentes comunes de cabeceras, acciones, tablas, campos, formularios, validación y resultados.
2. En el alta solicitar código del lote, piezas, fecha de entrada en 102, cámara siguiente y motivo.
3. Explicar en el formulario la estancia fija y que el servidor calcula las fechas vinculadas.
4. Mostrar en la ficha la entrada inicial, el vencimiento, el destino, el estado programado o trasladado y el acceso al historial.
5. Ofrecer una corrección de admisión con sus valores precargados y revisiones vinculadas al mismo estado del registro.
6. Mostrar las acciones que correspondan a los permisos y al estado del recurso, conservando las operaciones específicas de cada dominio.
7. Mantener toda validación y regla de negocio en el backend, compartida por API e interfaz.
8. Conservar el diseño basado en `https://vercel.com/design.md` y verificar su uso en escritorio y móvil.

## 7. Planes independientes por cámara

- Mantener un plan propio para cada cámara, con copias independientes y sin propagación posterior entre cámaras.
- Conservar el plan inicial existente de la cámara 103.
- Tras el despliegue, copiar el plan inicial a las demás cámaras de producción que aún no tengan uno propio, verificando antes el catálogo vigente.
- Realizar la creación, copia y asignación de los planes productivos exclusivamente mediante OpenCode Browse.
- Conservar los ocho pasos acordados, incluido el último provisional e indefinido. La publicación activa una versión desde ese instante y conserva las versiones aplicadas anteriormente.
- Cambiar de plan o de cámara nunca reinicia la antigüedad del lote.

## 8. Verificación antes de publicar

### Pruebas internas

- Entrada exclusiva en 102 y rechazo de fechas de salida independientes.
- Cantidades enteras, positivas y conservadas durante la transición completa.
- Vencimientos antes, durante y después del día 15.
- Cálculo correcto en ambos cambios de hora y en la frontera de medianoche de Madrid.
- Una sola transición efectiva ante reintentos o ejecuciones concurrentes.
- Recuperación de vencimientos atrasados y registros históricos intercalados.
- Correcciones antes y después del traslado, historial completo y rollback ante descendientes incompatibles.
- Rechazo de modificaciones indirectas que eludan la regla.
- Bloqueo del archivo de 102 y de destinos pendientes.
- Permisos, validación de formularios y conflictos de revisión.
- Conservación del funcionamiento de los lotes históricos y de los planes independientes.

### Comprobaciones de la aplicación

- Ejecutar la suite de pruebas sobre los cambios de la publicación, preservando el trabajo local ajeno.
- Ejecutar Clippy, comprobación de tipos, formato, lint y compilación del frontend.
- Verificar en Browse los formularios, la ficha, las fechas calculadas, las correcciones y la presentación responsive usando datos sintéticos locales.
- Mantener intacta la aplicación original `https://registros.villarroya.app` y su integración con Home Assistant.

## 9. Publicación e instalación en Dokploy

1. Confirmar únicamente los cambios correspondientes a este trabajo.
2. Publicar la versión y esperar el resultado correcto de CI y de la construcción de la imagen.
3. Desplegar Consignas en Dokploy con `compose.dokploy.yaml`, manteniendo aplicación y PostgreSQL como servicios separados.
4. Ejecutar las migraciones hacia delante y comprobar el arranque de la aplicación y del programador.
5. Verificar salud, acceso HTTPS, sesión, formularios y disponibilidad de la nueva regla en la instalación productiva.
6. Completar y verificar los planes independientes por cámara mediante Browse.
7. Comunicar que la instalación está lista y **pedir nuevamente los datos de los lotes antes de introducirlos**.

## 10. Carga de lotes, únicamente después de la respuesta del usuario

1. Recibir nuevamente los datos y confirmar su correspondencia con los lotes que se quieren registrar.
2. Buscar los códigos existentes para evitar duplicar lotes o transiciones.
3. Registrar o corregir cada admisión con las cantidades, fechas iniciales y destinos confirmados.
4. Dejar que el backend derive las salidas y entradas en destino; no introducir fechas independientes para forzar el resultado.
5. Verificar por lote las piezas, ambas cámaras, las fechas efectivas, la antigüedad, el movimiento y su historial.
6. Entregar un resumen de los registros introducidos y de sus fechas calculadas.

## Criterio de finalización

La implementación estará terminada cuando la regla sea obligatoria en API e interfaz, las transiciones sean automáticas y trazables, las pruebas pasen y la versión esté instalada y verificada en Dokploy. La carga de los lotes constituye el paso posterior y requiere que el usuario responda a la nueva petición de datos.
