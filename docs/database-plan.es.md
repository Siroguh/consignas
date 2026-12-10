# Decisiones de la aplicación

## Alcance

- Registrar las condiciones de temperatura y humedad de las cámaras y relacionarlas con los planes y el recorrido de los lotes de jamón.
- Usar Laravel for Rust, PostgreSQL y empaquetado en Docker. El proveedor de PostgreSQL no forma parte de las reglas de negocio.
- La aplicación expone una API y una interfaz React con Inertia, protegida por la autenticación de sesión de Laravel. La interfaz ofrece formularios para las operaciones de la API; las validaciones, permisos y reglas de negocio residen en el backend.
- Las operaciones se presentan como creación, consulta, edición y archivo o cancelación según el recurso. Los componentes de cabeceras, acciones, tablas, campos, errores y formularios son compartidos; las reglas específicas y el historial de cada recurso se conservan. Antes de guardar se explica el efecto de la operación.
- Home Assistant captura, conserva y entrega reportes. La aplicación resuelve planes, lotes, consignas, cálculos e incidencias.
- Conservar originales productivos, correcciones y atribución para la trazabilidad del producto; las mediciones se conservan con la resolución indicada en la política de almacenamiento.
- Documentar únicamente decisiones estables; no mantener inventarios del estado de desarrollo, diarios de cambios ni resultados de pruebas.
- Verificar el comportamiento interno de la aplicación y confiar en las dependencias, sin añadir políticas especiales de sospecha de lecturas o relojes.
- El detalle de formularios/documentos sanitarios y avisos queda aplazado.
- PostgreSQL y la aplicación se ejecutan como servicios separados de Docker Compose en Dokploy, en `192.168.1.4`. Nginx Proxy Manager publica `https://consignas.villarroya.org` hacia `http://192.168.1.4:18080`. El repositorio de GitHub se llama `consignas` y distribuye también la integración mediante HACS.
- Operar Home Assistant exclusivamente mediante OpenCode Browse; no usar Visual Studio Code, Studio Code Server, SSH, consolas ni terminales para acceder a Home Assistant.

## Planes, edad y cámaras

- Existe un único concepto de plan: consignas de temperatura y humedad y días entre cambios. Las cámaras pueden imponer planes diferentes.
- Cada etapa contiene mínimos y máximos de ambas magnitudes. Los límites son inclusivos.
- Las etapas anteriores a la última duran un número positivo de días. La última continúa hasta finalizar el lote; no tiene un cambio siguiente inventado.
- La fecha de origen del lote es el día 1. La edad avanza por días naturales a medianoche de Europe/Madrid, también durante los cambios de hora.
- El traslado no reinicia la edad. Cada porción tiene la consigna natural correspondiente a su edad y al plan de la cámara donde está.
- La cámara aplica las condiciones del lote más antiguo presente. Una entrada más antigua sustituye la referencia; una entrada más joven no lo hace.
- Si varios lotes más antiguos tienen la misma fecha, se mantiene la referencia existente cuando sigue entre ellos. En movimientos manuales decide el encargado cuando hace falta elegir entre empatados; en la transición inicial automática se elige de forma determinista el identificador menor entre los más antiguos y se registra la decisión.
- Cuando sale la referencia, se adopta el lote más antiguo restante. Una salida parcial o la salida de otro lote conserva la referencia mientras siga siendo elegible.
- Cuando la cámara queda vacía, se reinicia su control para la siguiente entrada y se conserva la historia anterior.
- `Finalizado` es un destino terminal. `108 Producto terminado` es almacenamiento.
- Cada cámara tiene su propio plan independiente. Copiar otro plan copia sus valores una sola vez; los cambios posteriores no se propagan entre cámaras.
- Publicar una versión de un plan de cámara la aplica automáticamente desde ese instante, también a los lotes que ya estaban dentro. La antigüedad del lote selecciona el paso y nunca se reinicia al cambiar de versión o cámara.
- Los registros anteriores conservan la versión aplicada entonces. Los cambios de versión dividen las evaluaciones en el instante exacto de publicación, incluso dentro de un mismo día.
- Toda versión publicada conserva su contenido, aunque todavía no existan lotes registrados. «Modificar y aplicar plan» crea y aplica una nueva versión desde el instante exacto de publicación, sin alterar condiciones anteriores que puedan necesitar las altas tardías. Cada cambio registra autor, motivo y contenido anterior, y comprueba la revisión esperada.
- La interfaz no requiere administrar calendarios. Las revisiones de asignación anteriores se conservan como evidencia interna; la API antigua de calendarios rechaza cambios en cámaras que ya tienen un plan propio.

## Piezas, división y movimientos

- Toda nueva recepción entra obligatoriamente en la cámara 102. La fecha inicial determina su antigüedad y una estancia fija de 15 días naturales de Europe/Madrid, independiente de las duraciones editables de los planes de condiciones.
- Al registrar la recepción se indica la cámara siguiente, activa y distinta de 102. La salida de 102 y la entrada en destino son la misma fecha calculada: entrada inicial más 15 días. No se introducen ni corrigen de forma independiente.
- La transición inicial mueve la totalidad de las piezas y se registra automáticamente al vencer el plazo. Mientras la fecha sea futura se conserva como programación, sin adelantar la estancia en destino. Los reintentos y la recuperación tras una parada no duplican el traslado.
- La corrección de la admisión conserva sus revisiones y recalcula conjuntamente la entrada inicial, la salida de 102 y la entrada en destino; los movimientos posteriores deben seguir siendo coherentes. Los datos históricos conservan su fecha efectiva y su fecha real de registro.
- Las cantidades se cuentan en piezas enteras, positivas para cada entrada o traslado. No se incluyen kilos, pérdida de peso ni un módulo de mermas.
- Los lotes distintos nunca se unen ni pierden su identidad, aunque compartan cámara.
- Un lote puede dividirse entre varias cámaras y volver a reunirse en una, conservando el total de piezas y el recorrido de cada porción.
- Volver a reunir las piezas en una cámara no borra los recorridos anteriores ni requiere convertir los lotes en otro lote.
- Un traslado parcial conserva el remanente en origen y las piezas trasladadas en destino. No se pueden trasladar más piezas de las disponibles ni consumir dos veces una misma porción.
- Los movimientos se declaran por día. Se conserva el recorrido declarado cuando hay varios movimientos en el mismo día, sin atribuirles horas físicas inventadas.
- Solo se registran traslados realizados; un movimiento futuro no se da por hecho.
- Para relacionar los días con las mediciones se usa la frontera de medianoche de Europe/Madrid. Una porción creada y consumida el mismo día no aporta horas de estancia entre esas operaciones.
- La hora de registro y su autor son datos de auditoría, no la hora física del traslado.
- La corrección de un movimiento conserva sus originales y reconstruye coherentemente los movimientos posteriores, sin perder cantidades ni procedencias. No se infieren uniones de ramas ni se usa FIFO para inventar procedencias.
- Cuando una corrección cambia hechos de movimientos posteriores, se muestran los cambios propuestos y se exige su revisión y confirmación expresa antes de publicarlos. La confirmación corresponde al recorrido y a las revisiones examinadas; si cambian, se debe revisar de nuevo. La coherencia matemática no sustituye la confirmación de los hechos.
- Corregir el código publica otra ficha atribuida, conservando la recepción. En lotes con admisión obligatoria, la fecha de origen se corrige mediante la admisión para mantener las fechas vinculadas. Los lotes anteriores conservan la corrección histórica de origen, que no puede ser posterior a la recepción.
- La fecha de origen corregida rige la edad de todas las porciones, también al reevaluar estancias de lotes finalizados.

### Información parcial y altas tardías

- Se permite guardar la información conocida aunque el registro o el recorrido estén incompletos. Los datos desconocidos quedan vacíos o pendientes, identificados como tales; no se exige inventarlos para conservar el resto.
- Guardar información parcial no equivale a afirmar una recepción, un traslado o una estancia completos. Las operaciones productivas requieren sus datos obligatorios y conservan la regla de entrada en 102, los 15 días naturales y la conservación de piezas.
- Se distinguen el primer destino, la última ubicación conocida, la ocupación actual confirmada y la completitud del recorrido. La ausencia de movimientos aportados no confirma por sí sola la permanencia continua en la última cámara conocida.
- Una ubicación actual confirmada puede coexistir con lagunas históricas. El control actual se basa en ocupación confirmada; un dato pendiente no se convierte en una ocupación supuesta. La distribución puede incluir varias cámaras y piezas finalizadas.
- Una laguna de recorrido no es una cantidad cero, una finalización ni una estancia en una cámara inventada. No se atribuyen lecturas ni desviaciones de una cámara a un tramo cuya presencia allí no se conoce. La ausencia de lecturas durante una estancia conocida mantiene su tratamiento específico.
- Al completar información o corregirla se conservan la declaración anterior, su autor y la fecha real de registro, además de las fechas efectivas de los hechos. Completar la historia no autoriza a inventar consignas registradas ni actuaciones físicas pasadas.

## Consignas manuales

- Consigna aplicada y lectura medida son evidencias diferentes. Una consigna que se aparta de la natural del lote genera su propia incidencia, sin esperar una lectura fuera de rango.
- Una excepción manual conserva condiciones previstas y aplicadas, autor, motivo e inicio.
- Termina en el siguiente cambio de etapa, al entrar en vigor otro plan, al cambiar la referencia, al vaciarse la cámara o al retirarla/sustituirla expresamente.
- En la etapa final no hay un vencimiento de etapa ficticio; siguen aplicándose las otras causas de terminación.
- Una corrección de origen actualiza el control al registrarse. Si cambia la referencia o su etapa, termina la excepción activa. Si conserva ambas, mantiene sus límites hasta la nueva frontera de calendario.
- El vencimiento revisado conserva su atribución y el plazo original. Una excepción ya terminada no se reactiva al corregir la edad.

## Desviaciones e incidencias

- Se usan provisionalmente **ocho horas continuas** fuera de los límites, configurables por plan, etapa y magnitud.
- La elección definitiva de valores y criterio se deja para más adelante. El criterio podrá no basarse únicamente en tiempo; no desarrollar ahora criterios nuevos sin definición del usuario.
- Cada regla publicada conserva su configuración y versión. Si no se indican reglas, se usan ocho horas continuas para temperatura y humedad, sin margen adicional.
- Las reglas configuradas pueden expresar tiempo continuo o tiempo acumulado en una ventana móvil. Los márgenes adicionales deben declararse expresamente.
- El umbral se alcanza al completar la duración configurada. Se mide tiempo transcurrido real, incluidos los cambios de hora.
- En almacenamiento resumido, se evalúa la media de cada intervalo completo de cinco minutos. Mínimo y máximo permiten consultar los picos, pero no atribuirles una duración desconocida. Los cálculos históricos anteriores conservan su política de cobertura original.
- La falta de datos cuenta como tiempo fuera de rango y no reinicia el periodo continuo. Solo una lectura utilizable dentro del rango lo termina. La ausencia se distingue de una medición fuera de rango.
- Todos los sensores asignados son necesarios. La media temporal se calcula por sensor; nunca se promedian sensores distintos ni se usa uno conforme para ocultar otro fuera de rango o sin datos.
- La evaluación usa el plan natural de cada lote. Una consigna manual no sustituye ese requisito.
- Una división dentro de una estancia continua no reinicia el contador. Una nueva regla/etapa o una estancia discontinua inicia su propio cómputo. Las porciones simultáneas no multiplican el tiempo transcurrido.
- Las estancias de cámaras diferentes se evalúan en sus contextos. Una lectura anterior a la instalación del sensor en una cámara no se arrastra a ella.
- El estado del hecho y la gestión humana son independientes. Recuperar las condiciones no cierra automáticamente el expediente humano.
- Un recálculo puede retirar, dividir o unir hechos detectados. Conserva los cálculos anteriores y los enlaces entre resultados; no traslada automáticamente actuaciones ni responsables entre expedientes.
- Los cálculos conservan las versiones exactas de planes, movimientos, fichas, observaciones y decisiones utilizadas. Un trabajo obsoleto no sustituye resultados más recientes.

## Reportes, correcciones y recuperación

### Almacenamiento resumido

- El histórico y las nuevas mediciones se conservan en intervalos UTC de cinco minutos `[inicio, fin)`, por sensor: media aritmética de las muestras numéricas, mínimo, máximo y número de muestras; se distingue el número de muestras no utilizables. La frecuencia física de los sensores no cambia.
- Los resúmenes sustituyen el almacenamiento permanente de los reportes granulares: como máximo 288 intervalos por sensor y día UTC. Un intervalo vacío queda sin datos, nunca como cero ni como repetición del último valor. Los extremos temporales conservan el primer y último instante realmente observado.
- La captura directa tiene prioridad por intervalo; Recorder completa intervalos sin captura directa. No se suman ambas vías ni se deducen equivalencias entre identidades por coincidencia de valor. Recorder solo aporta las filas que conserva y puede carecer de reportes repetidos sin cambio.
- Las entregas contienen resúmenes completos, no incrementos. Un reintento no suma muestras; un resumen anterior no sustituye uno más reciente y una recuperación con menos muestras no reduce el resumen conservado.
- Las evidencias originales referenciadas por cálculos anteriores, las correcciones y las decisiones de identidad se conservan como excepciones de auditoría. Sus referencias no se convierten en referencias ficticias a una media. Los resúmenes con correcciones revisadas no se sobrescriben con una recuperación automática.
- La compactación es reanudable. Al activarla, la fuente pasa al protocolo resumido y deja de admitir entregas granulares. El índice de lecturas originales pasa a representar únicamente la evidencia de auditoría conservada.
- La evaluación usa las medias de intervalos completos. Un intervalo con muestras inválidas, contradictorias o una frontera que impida atribuir su media completa queda explícitamente sin cobertura utilizable. Se mantienen los umbrales de duración y la distinción entre ausencia y medición fuera de rango.

### Evidencia granular anterior a la compactación

- Antes de activar la compactación, conservar los reportes que produce Home Assistant, sin imponer otra frecuencia de muestreo. Dos reportes distintos con igual valor siguen siendo dos reportes.
- La identidad del reporte es independiente de su valor, instante y cámara. Se distingue la fuente, la continuidad de sus identificadores y la vía de captura.
- Un reenvío con la misma identidad y contenido devuelve su recibo original. Un contenido contradictorio conserva sus variantes y conflicto; no sobrescribe el original.
- Conservar el contenido recibido y los instantes observado y de recepción por separado. Una lectura tardía se atribuye según su instante observado y el mapa histórico del sensor.
- La confirmación de custodia se entrega después de guardar originales, recibo y trabajo pendiente en una transacción. No significa que la evaluación haya terminado.
- Captura y recuperación conservan pendientes durables y puntos de avance contiguos. No se avanza saltando páginas pendientes ni usando solo el mayor identificador o timestamp visto.
- La captura directa y el histórico tienen recursos separados. Se recupera lo que Recorder conserve; no se sintetizan lecturas para ocultar huecos.
- Una corrección de interpretación conserva autor, motivo y versión anterior. Las exclusiones y la calidad disputada son decisiones explícitas, no una política automática de desconfianza.
- Excluir una variante no la borra ni prolonga la cobertura de otra lectura más allá de su caducidad. Otra revisión puede restaurarla.
- La equivalencia entre identidades exige evidencia y elección explícita del representante. No se deduce por coincidencia de hora y valor, ni concede por sí sola calidad a una medición.
- Revocar una equivalencia conserva la decisión anterior. Una variante nueva requiere revisar la decisión antes de seguir aplicándola a esa evidencia nueva.
- Las correcciones invalidan los contextos anteriores y nuevos que afecten, conservando la evidencia que justifica cada resultado.
- Las credenciales se guardan en la configuración, no en código, originales de medición ni paquetes.
