# Decisiones de la aplicación

## Alcance

- Registrar las condiciones de temperatura y humedad de las cámaras y relacionarlas con los planes y el recorrido de los lotes de jamón.
- Usar Laravel for Rust, PostgreSQL y empaquetado en Docker. El proveedor de PostgreSQL no forma parte de las reglas de negocio.
- El servidor expone una API de datos y operaciones. La validación, los permisos y las reglas de negocio pertenecen al servidor.
- Home Assistant agrega las mediciones y realiza las peticiones autenticadas. Las tarjetas definen sus propias pantallas y controles. Cada cliente es independiente.
- Conservar originales productivos, correcciones y atribución para la trazabilidad del producto; las mediciones se conservan con la resolución indicada en la política de almacenamiento.
- Documentar únicamente decisiones estables; no mantener inventarios del estado de desarrollo, diarios de cambios ni resultados de pruebas.
- Verificar el comportamiento interno de la aplicación y confiar en las dependencias, sin añadir políticas especiales de sospecha de lecturas o relojes.
- PostgreSQL y la aplicación se ejecutan como servicios separados de Docker Compose en Dokploy, en `192.168.1.4`. Nginx Proxy Manager publica `https://consignas.villarroya.org` hacia `http://192.168.1.4:18080`. El repositorio de GitHub se llama `consignas` y distribuye también la integración mediante HACS.
- Operar Home Assistant exclusivamente mediante OpenCode Browse; no usar Visual Studio Code, Studio Code Server, SSH, consolas ni terminales para acceder a Home Assistant.

## Planes, edad y cámaras

- Existe un único concepto de plan: consignas de temperatura y humedad y días entre cambios. Las cámaras pueden imponer planes diferentes.
- Cada etapa contiene mínimos y máximos de ambas magnitudes. Los límites son inclusivos.
- Las etapas anteriores a la última duran un número positivo de días. La última continúa hasta finalizar el lote; no tiene un cambio siguiente inventado.
- La fecha de origen del lote es el día 1. La edad avanza por días naturales a medianoche de Europe/Madrid, también durante los cambios de hora.
- El traslado no reinicia la edad. Cada porción tiene la consigna natural correspondiente a su edad y al plan de la cámara donde está.
- En las cámaras de consigna variable, el lote más antiguo presente determina la consigna nominal. Una entrada más antigua sustituye la referencia; una entrada más joven no lo hace.
- Si varios lotes más antiguos tienen la misma fecha, se mantiene la referencia existente cuando sigue entre ellos. En movimientos manuales decide el encargado cuando hace falta elegir entre empatados; en la transición inicial automática se elige de forma determinista el identificador menor entre los más antiguos y se registra la decisión.
- Cuando sale la referencia, se adopta el lote más antiguo restante. Una salida parcial o la salida de otro lote conserva la referencia mientras siga siendo elegible.
- Cuando la cámara queda vacía, se reinicia su control para la siguiente entrada y se conserva la historia anterior.
- `Finalizado` es un destino terminal. `108 Producto terminado` es almacenamiento.
- Cada cámara tiene su propio plan independiente. Copiar otro plan copia sus valores una sola vez; los cambios posteriores no se propagan entre cámaras.
- Publicar una versión de un plan de cámara actualiza los objetivos y las reglas desde ese instante, también para los lotes que ya estaban dentro. La antigüedad del lote selecciona el paso y nunca se reinicia al cambiar de versión o cámara.
- Los registros anteriores conservan la versión aplicada entonces. Los cambios de versión dividen las evaluaciones en el instante exacto de publicación, incluso dentro de un mismo día.
- Toda versión publicada conserva su contenido, aunque todavía no existan lotes registrados. «Modificar y aplicar plan» crea y aplica una nueva versión desde el instante exacto de publicación, sin alterar condiciones anteriores que puedan necesitar las altas tardías. Cada cambio registra motivo y contenido anterior, y comprueba la revisión esperada.

## Piezas, división y movimientos

- Toda recepción entra en la cámara 102. La fecha inicial determina su antigüedad y una estancia mínima de 15 días naturales de `Europe/Madrid`, independiente de las duraciones editables de los planes de condiciones.
- La recepción se confirma sin elegir destino. Al cumplir el plazo, las piezas permanecen en la 102 hasta registrar la salida con su fecha real. El reparto puede ser total o parcial. Solo el remanente de la estancia inicial queda pendiente; un regreso posterior a la 102 se trata como otra estancia.
- Cada reparto especifica una cantidad entera positiva por cámara activa, distinta del origen y de los demás destinos. Se registra un movimiento por destino con la misma fecha y un comprobante común. Las piezas sobrantes permanecen en origen. El reparto se confirma completo o se descarta entero; repetir el mismo comando recupera el comprobante.
- Las recepciones con destino programado mantienen el traslado automático íntegro a los 15 días, también tras una parada. La publicación histórica conserva el primer destino declarado y las ubicaciones confirmadas.
- Corregir la entrada recalcula la fecha mínima y, si existía una programación, la fecha del traslado automático. Un reparto manual conserva su fecha y se rechazan correcciones incompatibles con la estancia mínima. Se conservan las revisiones, la fecha efectiva y la fecha real de registro.
- Las cantidades se cuentan en piezas enteras, positivas para cada entrada o traslado. No se incluyen kilos, pérdida de peso ni un módulo de mermas.
- Los lotes distintos nunca se unen ni pierden su identidad, aunque compartan cámara.
- Un lote puede dividirse entre varias cámaras y volver a reunirse en una, conservando el total de piezas y el recorrido de cada porción.
- Volver a reunir las piezas en una cámara no borra los recorridos anteriores ni requiere convertir los lotes en otro lote.
- Un traslado parcial conserva el remanente en origen y las piezas trasladadas en destino. No se pueden trasladar más piezas de las disponibles ni consumir dos veces una misma porción.
- Los movimientos se declaran por día. Se conserva el recorrido declarado cuando hay varios movimientos en el mismo día, sin atribuirles horas físicas inventadas.
- Solo se registran traslados realizados; un movimiento futuro no se da por hecho.
- Para relacionar los días con las mediciones se usa la frontera de medianoche de Europe/Madrid. Una porción creada y consumida el mismo día no aporta horas de estancia entre esas operaciones.
- La hora de registro es un dato de auditoría, no la hora física del traslado. Las operaciones de negocio no se atribuyen a personas.
- La corrección de un movimiento conserva sus originales y reconstruye coherentemente los movimientos posteriores, sin perder cantidades ni procedencias. No se infieren uniones de ramas ni se usa FIFO para inventar procedencias.
- Cuando una corrección cambia hechos de movimientos posteriores, se muestran los cambios propuestos y se exige su revisión y confirmación expresa antes de publicarlos. La confirmación corresponde al recorrido y a las revisiones examinadas; si cambian, se debe revisar de nuevo. La coherencia matemática no sustituye la confirmación de los hechos.
- Corregir el código publica otra ficha atribuida, conservando la recepción. La fecha de origen se corrige mediante la admisión para mantener las fechas vinculadas.
- La fecha de origen corregida rige la edad de todas las porciones, también al reevaluar estancias de lotes finalizados.

### Información parcial y altas tardías

- Se permite guardar la información conocida aunque el registro o el recorrido estén incompletos. Los datos desconocidos quedan vacíos o pendientes, identificados como tales; no se exige inventarlos para conservar el resto.
- Guardar información parcial no equivale a afirmar una recepción, un traslado o una estancia completos. Las operaciones productivas requieren sus datos obligatorios y conservan la regla de entrada en 102, los 15 días naturales y la conservación de piezas.
- Se distinguen el primer destino, la última ubicación conocida, la ocupación actual confirmada y la completitud del recorrido. La ausencia de movimientos aportados no confirma por sí sola la permanencia continua en la última cámara conocida.
- Una ubicación actual confirmada puede coexistir con lagunas históricas. El control actual se basa en ocupación confirmada; un dato pendiente no se convierte en una ocupación supuesta. La distribución puede incluir varias cámaras y piezas finalizadas.
- Una laguna de recorrido no es una cantidad cero, una finalización ni una estancia en una cámara inventada. No se atribuyen lecturas ni desviaciones de una cámara a un tramo cuya presencia allí no se conoce. La ausencia de lecturas durante una estancia conocida mantiene su tratamiento específico.
- Al completar información o corregirla se conservan la declaración anterior y la fecha real de registro, además de las fechas efectivas de los hechos. Completar la historia no autoriza a inventar consignas registradas ni actuaciones físicas pasadas.

## Aplicación de consignas

- La consigna nominal, el ajuste físico registrado y la lectura medida son evidencias diferentes. Una consigna aplicada fuera del rango natural del lote genera su propia incidencia, sin esperar una lectura fuera de rango.
- La 102 Salado tiene consigna fija de 1–3 °C y 80–100 % HR durante toda la estancia. Conserva las reglas climáticas del primer paso incluso si la salida se retrasa. No admite ajustes ni genera aplicaciones de operador. Si sale la referencia y hay empate en salado, se toma el identificador menor de los lotes más antiguos sin pedir una elección. En destino se usa la edad real desde la recepción.
- Las demás cámaras recién ocupadas quedan pendientes, sin límites aplicados. Los valores automáticos heredados se muestran como consigna anterior. El historial distingue la fecha de ajuste de la de registro.
- Aplicar la consigna registra los límites del plan correspondientes a la fecha elegida (`applied_on`), previa consulta del paso y comprobación de la revisión. Para otros valores se registra una intervención manual. Ninguna operación acciona el equipo.
- Una excepción manual conserva condiciones previstas y aplicadas, motivo, vigencia efectiva y momento real de registro. El alta permite indicar el inicio (`starts_on`) y una retirada opcional (`ends_on`). Se puede adelantar la retirada de una excepción ya terminada identificándola por `manual_id`.
- Hoy se aplica el cambio al registrarlo; una fecha pasada empieza a las 00:00 de Europe/Madrid. Si la cámara estaba vacía a medianoche y la primera recepción tiene hora registrada, el ajuste empieza con esa recepción. Cada lote participa desde su entrada. Se rechazan fechas futuras, periodos vacíos y retiradas posteriores al final del ajuste.
- Retirar la consigna manual termina la excepción y deja pendiente la consigna del plan, incluso cuando los límites coinciden. Se conservan los valores y la fecha del último ajuste físico hasta registrar otro ajuste o vaciar la cámara. Si se aplica el plan directamente, la excepción termina en ese mismo instante.
- Para un inicio pasado se usan las estancias conocidas, la referencia y la versión del plan vigentes entonces, aunque hoy la cámara esté vacía. Para reconstruir las consignas se respetan las horas de entrada y salida registradas en el historial de la cámara cuando corresponden al día efectivo del movimiento. Sin hora registrada se usa la medianoche de Madrid. Se respetan las elecciones entre lotes empatados, las divisiones, las lagunas de recorrido y los cambios de versión dentro del día.
- Los cambios de etapa, plan, referencia o edad conservan los últimos valores aplicados. Si el nuevo objetivo requiere un cambio, se indica desde cuándo está pendiente.
- Registrar un ajuste tardío conserva las intervenciones posteriores y no reactiva el ajuste sustituido. El historial efectivo y las incidencias de consigna se reconstruyen conservando las revisiones originales, las actuaciones y la gestión humana. El resumen de cámara compara las mediciones con los límites efectivos de cada intervalo de cinco minutos. Si los límites cambian dentro del intervalo, su resultado es desconocido.
- Una excepción ya terminada no se reactiva al corregir la edad.

## Desviaciones e incidencias

- Una regla distingue condición, duración, gravedad (aviso o error), plazo de recuperación y apertura opcional de expediente. Se pueden definir varios escalones para la misma magnitud. La gravedad no determina por sí sola si se abre una incidencia.
- Las reglas independientes de cámara se aplican por sensor asignado, incluso sin lotes. Permiten vigilar límites absolutos, ausencia de datos válidos y muestras inválidas. La publicación reemplaza el conjunto desde el siguiente corte de cinco minutos; un conjunto vacío lo desactiva.
- Cada etapa requiere reglas para temperatura y humedad. Es obligatorio indicar duración y respuesta (`severity`, `open_incident`, `recovery_minutes` y, opcionalmente, `title`). Cada publicación conserva su configuración y versión.
- Las reglas configuradas pueden expresar tiempo continuo o tiempo acumulado en una ventana móvil. Los márgenes adicionales deben declararse expresamente.
- El umbral se alcanza al completar la duración configurada. Se mide tiempo transcurrido real, incluidos los cambios de hora.
- Se evalúa la media de cada intervalo completo de cinco minutos. Mínimo y máximo permiten consultar los picos, pero no atribuirles una duración desconocida. Los cálculos históricos anteriores conservan su política de cobertura original.
- Un hueco interrumpe la continuidad demostrada y solo prolonga la exposición posible. En una ventana móvil se suman por separado el tiempo medido fuera y el desconocido. Si únicamente se alcanza el umbral posible y hay medición fuera, se emite un aviso de incertidumbre sin expediente. El silencio por sí solo no prueba una desviación física.
- Una vez confirmado el hecho, la falta de datos no demuestra recuperación. Un plazo de recuperación positivo exige tiempo conforme ininterrumpido.
- Todos los sensores asignados son necesarios. La media temporal se calcula por sensor; nunca se promedian sensores distintos ni se usa uno conforme para ocultar otro fuera de rango o sin datos.
- La evaluación usa el plan natural de cada lote. Una consigna manual no sustituye ese requisito.
- Una división dentro de una estancia continua no reinicia el contador. Una nueva regla/etapa o una estancia discontinua inicia su propio cómputo. Las porciones simultáneas no multiplican el tiempo transcurrido.
- El sensor fijo pertenece a su cámara durante todo el histórico, independientemente de cuándo se registró. Se atribuyen al lote solo las ventanas de sus estancias conocidas. Si hay un traslado físico documentado del sensor se respetan los tramos de cada cámara.
- El estado del hecho y la gestión humana son independientes. Recuperar las condiciones no cierra automáticamente el expediente humano.
- Un recálculo puede retirar, dividir o unir hechos detectados. Se conservan las conclusiones anteriores, las revisiones significativas y los enlaces entre expedientes; no se trasladan automáticamente actuaciones.
- Se guarda la evidencia compacta del episodio con su política, regla, ámbito y tiempos. La consulta de mediciones muestra las ventanas canónicas actuales del periodo. El avance del reloj no genera revisiones por sí solo. Un trabajo obsoleto no sustituye resultados más recientes.
- `GET /api/alert-conditions` ofrece las condiciones y plantillas de reglas. El cliente completa la duración antes de publicar. `GET /api/chambers/{id}/alert-rule-versions` muestra las versiones; `POST` recibe el conjunto completo, la revisión de partida y un UUID por cambio. Los reintentos envían el mismo cuerpo.
- `GET /api/alerts` admite filtros por cámara, lote, sensor, gravedad, condición, actividad, retirada y periodo. `GET /api/alerts/{id}` identifica el expediente si lo hay; `/api/alerts/{id}/measurements` devuelve las mediciones del episodio.

## Mediciones y recuperación

- El histórico y las nuevas mediciones se conservan indefinidamente en intervalos UTC de cinco minutos `[inicio, fin)`, por sensor, incluso sin lotes: suma, recuento numérico y total, mínimo, máximo, instantes extremos y procedencia. La media aritmética se calcula con las muestras numéricas. La frecuencia física de los sensores no cambia.
- Los resúmenes sustituyen el almacenamiento permanente de los reportes granulares: como máximo 288 intervalos por sensor y día UTC. Un intervalo vacío queda sin datos, nunca como cero ni como repetición del último valor. Los extremos temporales conservan el primer y último instante realmente observado.
- La captura directa utilizable tiene prioridad por intervalo; Recorder completa huecos o sustituye intervalos sin valores válidos. No se suman ambas vías ni se deducen equivalencias entre identidades por coincidencia de valor. Recorder solo aporta las filas que conserva y puede carecer de reportes repetidos sin cambio.
- Las entregas contienen resúmenes completos, no incrementos. Un reintento no suma muestras; un resumen anterior no sustituye uno más reciente y una recuperación con menos muestras no reduce el resumen conservado.
- La evaluación usa las medias de intervalos completos. Se marcan las muestras inválidas sin descartar los valores válidos del intervalo. Sin valores utilizables o con una frontera que impida atribuir la media completa, el tiempo es desconocido. Las estadísticas nativas son auxiliares y no acreditan exposición.
