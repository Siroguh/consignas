# Descripción de referencia para la revisión

Plan de implementación consolidado y estado de las migraciones: [../database-plan.es.md](../database-plan.es.md). Este documento conserva la conversación y las aclaraciones que lo fundamentan.

## Estado vigente de las decisiones

Las aclaraciones posteriores del usuario prevalecen sobre el texto de referencia y sobre las alternativas de los informes. La última sección desarrolla estas decisiones:

- Planes de consignas por cámara: mínimos/máximos de temperatura y humedad, días entre cambios y reglas de desviación permitida/sostenida en ventanas de horas.
- Lotes divisibles con cantidades/procedencias; edad desde su fecha de creación/entrada asignada, a precisión de día. No introducir horas de movimiento o edad como requisito.
- Cámara vacía: adopta la edad del entrante y el estado correspondiente de su plan. Cámara ocupada: la llegada no impone consigna; desviación respecto al estado natural del entrante puede generar incidencia.
- Al salir el lote que marcaba el calendario, la cámara adopta el estado del lote más antiguo que permanezca. Si queda vacía, se reinicia. La regla de llegada de un lote aún más antiguo necesita reconciliarse expresamente con «el entrante no impone» si se pretende aplicar prioridad de antigüedad también en las entradas.
- Una excepción manual dura hasta el siguiente cambio programado.
- Ciclo de incidencias pendiente. Detalle de registros sanitarios y avisos aplazado por el usuario.
- Conservar exactamente los reportes que produce Home Assistant, sin muestreo artificial ni colapso de reportes distintos con igual valor. Recuperación con registro durable de datos solicitados/recibidos y trabajo procesado/pendiente; distinguir custodia de procesamiento.

Este documento congela la descripción funcional de esta conversación y su ampliación sobre trazabilidad sanitaria. Es la referencia para comparar la aplicación anterior y evaluar el diseño de la nueva base de datos. No afirma que esas capacidades estén ya implementadas en ninguna aplicación.

Decisiones técnicas confirmadas: Laravel Rust, PostgreSQL alojado externamente y aplicación empaquetada en Docker. Neon es un candidato, no una elección confirmada. El usuario ha descartado Alchemy para la nueva aplicación.

## Descripción funcional

Esta aplicación está pensada para registrar las condiciones de temperatura y humedad de tus cámaras, relacionarlas con los lotes y sus planes de producción, y explicar cuándo las condiciones reales se apartan de las previstas.

Su objetivo es responder a preguntas concretas: **¿Esta cámara ha estado dentro de los límites establecidos? ¿Qué condiciones ha experimentado este lote durante su producción? ¿Cuándo se produjo una desviación, cuánto duró y a quién se avisó?**

### Cámaras y lecturas de sensores

La aplicación recibe los datos de temperatura y humedad de los sensores, inicialmente a través de Home Assistant. Cada sensor se relaciona con la cámara que mide, de manera que puedas consultar sus condiciones registradas y cómo han evolucionado.

Cada lectura conserva el momento en que se produjo y el momento en que llegó a la aplicación. Esta diferencia es importante cuando hay problemas de conexión o se recuperan datos antiguos: una lectura recibida hoy puede corresponder a una medición de ayer y debe aparecer en ese momento del historial.

El objetivo es conservar cada reporte distinto, aunque varios consecutivos tengan exactamente el mismo valor. Que un sensor informe repetidamente de la misma temperatura también aporta información: demuestra que seguía comunicándose. En cambio, reenviar el mismo reporte por un fallo de conexión no debe generar duplicados.

La aplicación también debe distinguir entre una medición válida, un sensor que comunica un estado desconocido y un periodo sin datos. La ausencia de información no puede interpretarse como que todo estaba correcto.

### Lotes y movimientos

La aplicación registra los lotes de producción y su paso por las distintas cámaras. Conserva dónde estuvo cada lote y durante qué periodo, para reconstruir las condiciones que experimentó durante su recorrido.

Por ejemplo, si un lote permanece varios días en una cámara y después se traslada a otra, su informe reúne las mediciones correspondientes a ambas estancias. No le atribuye las condiciones anteriores a su entrada ni las posteriores a su salida.

Todavía tenemos que concretar si un lote puede repartirse entre varias cámaras simultáneamente. Esa decisión afecta a cómo representar sus movimientos y cantidades, pero el objetivo sigue siendo asociar correctamente cada lote, o cada parte de él, con sus condiciones reales.

### Planes de producción

Los planes describen las condiciones que deben cumplirse durante la producción. Pueden incluir distintas fases, cada una con sus límites de temperatura y humedad.

La aplicación compara las mediciones con el plan y la fase que correspondían en ese momento. Queda por definir cómo se relacionan los planes de cámara con los planes de lote y si los cambios de fase son automáticos, manuales o una combinación de ambos.

Los planes conservan sus versiones históricas. Si hoy modificas un límite, ese cambio no debe alterar silenciosamente la interpretación de lo que ocurrió el mes pasado. Los informes deben poder identificar qué condiciones se exigían entonces.

### Desviaciones e informes

A partir de las lecturas, las estancias de los lotes y los planes aplicables, la aplicación identifica los periodos en los que la temperatura o la humedad estuvieron fuera de los límites.

Una desviación debe permitir entender qué ocurrió: qué magnitud se salió del rango, cuándo empezó, cuándo terminó, qué valores alcanzó y a qué cámaras o lotes afectó. Para calcular su duración habrá que definir cuánto tiempo puede considerarse representativa una lectura y cuándo un intervalo debe tratarse como desconocido.

Los informes reúnen esta información por cámara, por lote y por periodo. Pueden mostrar la evolución de las condiciones, los límites aplicables, las desviaciones y los huecos sin datos. Un informe de lote incorpora además su recorrido por las cámaras.

Si llegan datos atrasados o se corrige un movimiento, se puede recalcular el resultado. Cuando un informe ya se haya emitido y guardado, una revisión debe poder distinguirse del documento original.

### Notificaciones

La aplicación permite avisar cuando una situación requiere atención. Las reglas de notificación determinan cuándo enviar el aviso, a quién y por qué canal.

Registrar una desviación y enviar una notificación son decisiones relacionadas, pero diferentes. Por ejemplo, una salida breve del rango puede quedar reflejada en el informe sin provocar necesariamente una alarma. También pueden definirse avisos por persistencia, repetición o recuperación, según lo que necesites.

El sistema conserva el estado de los envíos para saber qué avisos están pendientes, cuáles fueron aceptados por el proveedor y cuáles fallaron.

### Visibilidad del funcionamiento

La aplicación debe mostrar si está recibiendo datos, hasta qué momento tiene lecturas guardadas, cómo avanza la recuperación del histórico y si existen errores o periodos incompletos.

En conjunto, será una herramienta para **documentar y entender las condiciones reales de producción**, compararlas con lo previsto y actuar cuando sea necesario. La base acordada es Laravel Rust, con PostgreSQL alojado externamente y la aplicación empaquetada en Docker.

## Ampliación sanitaria: texto de referencia de la última respuesta

**Conservar el histórico y generar registros para el control sanitario es una de las funciones principales de la aplicación**, y debía haberlo explicado como tal.

La aplicación debe mantener una historia trazable de:

- **Las mediciones originales** de temperatura y humedad, incluidos los estados de error y los periodos sin datos.
- **Los planes y todas sus versiones**, para conocer qué límites y fases correspondían a cada cámara y lote en cada momento.
- **Las estancias y movimientos de los lotes**, para reconstruir las condiciones que experimentaron.
- **Las desviaciones e incidencias detectadas**, indicando cuándo ocurrieron, qué límites se incumplieron, su duración y los lotes afectados.
- **Las actuaciones realizadas**, como observaciones, medidas correctoras, responsables y fechas.
- **Los avisos y los informes generados**, conservando su contenido y sus revisiones.

Esto permite reconstruir lo sucedido y aportar documentación para controles sanitarios, auditorías o investigaciones de una incidencia. No basta con mostrar que ahora la temperatura es correcta: hay que poder demostrar qué se registró, qué condiciones se exigían, qué incumplimientos se detectaron y cómo se gestionaron.

**Una corrección posterior debe dejar rastro.** Si se modifica un movimiento, se corrige un dato o se recalcula una desviación porque llegan lecturas atrasadas, debe conservarse qué cambió, quién lo cambió, cuándo y por qué. Los registros e informes ya emitidos deben seguir siendo identificables y consultables.

La definición central sería:

> **Una aplicación de seguimiento y trazabilidad de las condiciones de producción por cámara y lote, que conserva el histórico de mediciones, planes, desviaciones y actuaciones, genera registros e informes para el control sanitario y notifica las incidencias que requieren atención.**

## Preguntas abiertas: no resolver mediante suposiciones

- División de lotes y ocupación simultánea de varias cámaras.
- Relación y precedencia entre los planes de cámara y los de lote.
- Avance de fases automático, manual o mixto.
- Selección o combinación de varios sensores para una misma magnitud y cámara.
- Regla para cobertura temporal de una lectura y periodos desconocidos.
- Canales, destinatarios y política de repetición de notificaciones.
- Política de conservación, corrección, validación y emisión de registros sanitarios; no se ha especificado un régimen jurídico ni una certificación.

La configuración anterior constituye evidencia para discutir estas preguntas, pero no sustituye la decisión del usuario para el nuevo sistema.

## Decisiones posteriores a la revisión

- El usuario confirma conservar la división de lotes en porciones, cantidades y procedencias, incluida la ocupación simultánea de varias cámaras. Esta decisión resuelve la pregunta de división anterior: el modelo de recorrido debe incorporarla desde su implementación inicial. Los detalles no especificados de unidades, mermas y mezclas siguen pendientes.
- La relación entre requisito de lote y consigna de cámara sigue pendiente: el usuario solicita explicar sus consecuencias antes de decidir.

### Aclaración posterior: cambio manual de consigna

El usuario precisa que, si una consigna manual se aparta del plan de consignas aplicable al lote, la desviación que debe registrarse es **la desviación de la consigna respecto al plan del lote**, no la afirmación de que el producto está a la temperatura seleccionada. Cambiar una consigna no es una medición.

Ese registro se fundamenta en la diferencia entre el plan aplicable y la consigna manual efectiva; no depende de que una lectura alcance el valor seleccionado. Debe conservarse la relación histórica entre plan, consigna y lote/porción afectados. Las lecturas siguen siendo evidencia independiente de las condiciones realmente medidas. Esta aclaración corrige el ejemplo anterior centrado exclusivamente en comparar 8 °C medidos con dos rangos; no define todavía todas las reglas de detección, cierre o aviso de desviaciones medidas.

### Aclaración posterior: plan del lote, días de curación y cámara

El usuario establece: **«todo lote adquiere un plan; el lote entiende de días de curación; la cámara, diferente en cada una, impone las consignas».**

- Todo lote tiene un plan asignado; no se trata como opcional en el modelo funcional.
- Los días de curación son una referencia del lote. No confundirlos con el tiempo de estancia en una cámara.
- La cámara es donde se imponen las consignas, que pueden ser diferentes entre cámaras. No representar una consigna global única del lote independiente de su ubicación.
- Esta precisión, junto con la desviación manual ya definida, sustituye el planteamiento anterior que dejaba indistintamente abiertos planes autónomos de cámara o de lote. El catálogo/regla exactos que relacionan plan, día de curación y cámara deben explicitarse; no se ha acordado una regla de agregación o precedencia entre lotes que comparten cámara.

### Corrección vigente: significado único de plan

El usuario corrige la interpretación del asistente: **«el único plan existente es de consignas y de días entre cada cambio».**

El plan es una secuencia de consignas con los días entre cambios. Todo lote adquiere ese tipo de plan. La conversación no autoriza a introducir otro plan sanitario, otro conjunto independiente de requisitos del lote ni planes autónomos de cámara. La interpretación previa del asistente «plan + día + cámara → consigna prevista» no queda aprobada como una función de tres dimensiones por esa explicación; se conserva únicamente como antecedente corregido. Tampoco se deduce de «único plan» cuántas definiciones o versiones habrá en el catálogo.

La referencia de una desviación manual es la consigna prevista por el plan de consignas vigente para el lote y su momento de curación. Se conserva qué consigna correspondía, cuál se aplicó, cuándo y por qué; las mediciones son evidencia separada. No se inventan reglas de avance, precedencia, agregación entre lotes ni otros umbrales a partir de esta corrección.

### Aclaración vigente: cada cámara impone su plan y los traslados son habituales

El usuario precisa: **«Un lote puede estar en muchas cámaras y cada cámara impone un plan distinto. […] Si movemos un lote de cámara […] el plan de ese lote habría cambiado. Y podría haber regresiones».** Los movimientos frecuentes forman parte del proceso natural del jamón.

- Existe un único concepto de plan: consignas y días entre cambios; puede haber planes distintos impuestos por las cámaras.
- La afirmación anterior que descartaba planes de cámara queda corregida por esta precisión. No se modela un único plan fijo del lote como autoridad suficiente para todo su recorrido.
- El historial debe relacionar cada porción/estancia con la versión del plan de la cámara efectivamente aplicada durante ese periodo. Distintas porciones simultáneas pueden estar sometidas a planes distintos.
- El riesgo de regresión al trasladar requiere definir el reloj y la regla de entrada/reentrada en el plan de destino. No se ha decidido si su fase se determina por edad total de curación, tiempo de estancia, calendario propio de cámara o progreso conservado; tampoco se autoriza asumir un reinicio automático o trasladar el número de fase entre planes diferentes.
- Estas aclaraciones actualizan el significado funcional; las propuestas de los seis revisores siguen siendo antecedentes de diseño que requieren adaptación.

### Regla confirmada de entrada: cámara vacía frente a ocupada

El usuario define dos vías al entrar un lote o una porción en una cámara:

1. **Cámara vacía antes de la entrada:** la cámara toma los días de curación que ya lleva el lote entrante y aplica la consigna programada que le corresponde en el plan de esa cámara. El traslado no reinicia la edad de curación ni comienza automáticamente por la primera fase.
2. **Cámara ya ocupada antes de la entrada:** el entrante no impone ni cambia la consigna por su llegada. Se compara la consigna aplicada con la consigna natural que le habría correspondido al entrante según sus días de curación y el plan de destino. Si queda fuera de lo que le corresponde, se generan incidencias asociadas al lote/porción afectado.

La comparación es entre consignas; no espera a una temperatura medida. Deben conservarse estancia, versión del plan, días de curación considerados, consigna natural, consigna aplicada y la incidencia resultante. Esta regla sustituye las tres alternativas de entrada propuestas anteriormente por el asistente.

No se han definido todavía la tolerancia/rango exacto de comparación, la elección ante varias entradas simultáneas a una cámara vacía ni cómo evoluciona o se reasigna el calendario de la cámara cuando salen los lotes que estaban antes. No inferir automáticamente intersección, promedio, lote más antiguo o último entrante como autoridad.

### Decisiones posteriores: antigüedad, límites, calendario e ingesta

En respuesta a la pregunta sobre la salida del lote que marcaba el calendario, el usuario establece **«la cámara debe adoptar el estado del lote más antiguo»** y confirma que se reinicia si queda vacía. Se aplica al escenario de relevo preguntado; no se da por resuelta silenciosamente la posible tensión con una entrada más antigua a cámara ocupada, donde antes se estableció que el entrante no impone consigna. Los empates de fecha y el efecto de un relevo durante una excepción manual tampoco se han definido.

El usuario confirma además:

1. El ciclo de inicio/finalización y cierre de incidencias sigue **por decidir**.
2. El plan contiene **mínimos y máximos de temperatura y humedad**, además de **rangos de desviación permitidos y desviación sostenida permitida en x/y horas**. No simplificarlo a un valor exacto. La fórmula precisa, continuidad frente a acumulación y tratamiento de huecos deben concretarse antes de implementar el evaluador; no heredar la fórmula anterior por defecto.
3. Las consignas manuales duran **hasta el siguiente cambio programado**. No darles duración indefinida ni pedir al usuario elegir otra regla ya resuelta. La interacción con un cambio de lote de referencia requiere especificación aparte.
4. Los días se cuentan desde la **fecha de creación/entrada asignada al lote**. **Solo días, nada de horas** para la cronología de lotes tratada en esta decisión. No se asigna automáticamente una hora física de traslado. Debe definirse la convención de frontera de día necesaria para relacionar ese calendario con las lecturas, conservando su naturaleza diaria. Esta decisión no autoriza a truncar timestamps originales de Home Assistant; las ventanas de desviación en horas necesitan esa precisión de medición.
5. El detalle de **registros sanitarios y avisos se aplaza**. Sus objetivos generales de conservación siguen vigentes.
6. Las lecturas son **las que produce Home Assistant, ni más ni menos**. Se exige registrar todos los datos recuperados solicitándolos a HA y distinguir cuáles han sido procesados y cuáles no.

### Propuesta técnica para la ingesta solicitada

Terminología propuesta, no implementación: **ingesta durable con registro de recepción (inbox/ledger), checkpoints y procesamiento idempotente**, con spool local persistente cuando el adaptador deba soportar desconexión. Una cola durable desacopla recepción y procesamiento; no es necesario event sourcing de toda la aplicación ni asumir que CDC describe la API de Home Assistant.

- El adaptador conserva identidad y payload antes de enviar; los reintentos reutilizan esa identidad. Un reporte distinto con el mismo valor no es duplicado.
- PostgreSQL confirma custodia con ACK solo tras guardar originales, recibo y obligación de trabajo en la misma transacción. Haber recibido un ACK no significa que la evaluación haya terminado.
- El progreso se conserva por sensor/fuente y página/lote: consultado, recibido durablemente y procesado, con errores/reintentos. Un checkpoint confirmado avanza cuando están resueltos todos los elementos precedentes de esa secuencia; no por el máximo timestamp o ID visto.
- El histórico se pide por páginas reintentables. Captura en directo y recuperación usan presupuestos separados para que el histórico no monopolice la captura; no se inventa una tasa de muestreo del sensor.
- La garantía de reentrega es «al menos una vez» desde el almacenamiento durable del adaptador, con recepción/procesamiento idempotentes. Identidad común live/histórico debe comprobarse; no deduplicar por valor y hora.
- El requisito de conservar todos los reportes requiere capturarlos cuando HA los produce y persistirlos. Según la auditoría anterior, Recorder no conserva necesariamente todos los reportes repetidos y puede purgar historia; pedir histórico no recupera lo que la fuente no guardó. Debe exponerse cualquier periodo no recuperable, sin fabricar muestras ni declarar continuidad.
