# Consignas en Home Assistant

## Instalación

1. Añade `https://github.com/Siroguh/consignas` en HACS como integración, instala **Consignas** y reinicia Home Assistant.
2. En **Ajustes → Dispositivos y servicios**, añade la integración. Indica la URL HTTPS del servidor, la clave de captura, la época y los sensores físicos inscritos.
3. En **Configurar**, introduce la clave de operador para consultar y gestionar los lotes, las cámaras y las incidencias. Las dos claves permanecen en la integración.
4. Recarga el navegador y añade una tarjeta. Elige la conexión en el editor. En paneles administrados en YAML, registra `/consignas/consignas-cards.js` como módulo JavaScript.

```yaml
type: custom:consignas-camera-card
entry_id: ID_DE_LA_CONEXION
chamber_code: villarroya-01-01-407
```

Las tarjetas `custom:consignas-lot-card`, `custom:consignas-movement-card` y `custom:consignas-app-card` solo requieren la conexión. Todos los usuarios activos autenticados en Home Assistant, incluidas las cuentas de solo lectura, pueden usar `registros_camaras_v2.request` y `registros_camaras_v2.recover`. Las consultas y escrituras en la API usan los permisos de la clave de operador configurada. Si se pierde la confirmación, **Reintentar** conserva el comando exacto en la misma pestaña.

En **Lotes → Recibir lote**, indica código, piezas, fecha y motivo. El lote queda en la 102. Al cumplir 15 días naturales, abre su ficha y selecciona **Repartir entre cámaras**. Indica la fecha real y las piezas de cada destino con **Añadir cámara**. Comprueba el saldo y pulsa **Registrar reparto**. Las piezas pendientes siguen en origen hasta el siguiente reparto.

## Aplicar una consigna

La **102 Salado** mantiene 1–3 °C y 80–100 % HR durante toda la estancia, incluso después del día 15 si aún no se ha repartido el lote. Muestra las piezas y las alertas climáticas sin pedir ajustes. En una instalación nueva, configura las tolerancias y los plazos en **Alertas por lote en salado**. La salida se registra con el reparto o se realiza en la fecha programada si ya tenía destino.

En las demás cámaras, compara **Aplicada** con **Según el plan**. Tras ajustar el equipo, pulsa **Aplicar consigna del plan**, indica la **Fecha de ajuste**, revisa los valores de ese día y pulsa **Aplicar**. Para otros límites usa **Aplicar otros valores**. La tarjeta registra lo que hiciste en la cámara; no acciona el equipo.

Hoy cuenta desde el momento de guardar. Para un día anterior se usa la medianoche de Madrid o la primera recepción si la cámara estaba vacía. Se respetan las intervenciones posteriores. Los cambios de etapa, plan o lote de referencia conservan el ajuste anterior hasta que registres el cambio o se vacíe la cámara. Si hoy está vacía, usa **Aplicar consigna del plan de otra fecha** para registrar una intervención durante una estancia conocida.

**Retirar consigna manual** termina el ajuste manual vigente y deja la consigna del plan **pendiente de aplicar**. La cámara conserva los últimos valores físicos. Si ya has ajustado el equipo al plan, basta con **Aplicar consigna del plan**. **Historial de consignas manuales** permite consultar ajustes anteriores y corregir su fecha de retirada.

## Alertas

En **Reglas de cámara** se publica el conjunto completo de reglas por sensor o magnitud. Se aplica incluso sin lotes desde el próximo corte de cinco minutos. Para desactivarlo, quita las reglas y publica con un motivo. La edición del plan permite configurar por etapa los márgenes, el plazo y la respuesta. Tanto un aviso como un error pueden abrir una incidencia si así se indica.

**Alertas** permite consultar episodios activos y finalizados, sus mediciones actuales y la incidencia vinculada. El tiempo desconocido no cuenta como desviación demostrada. La recuperación de las condiciones no cierra un expediente humano.

## Captura

La integración agrupa las muestras por sensor en intervalos UTC de cinco minutos. La cola SQLite guarda resúmenes completos hasta verificar el recibo y su SHA-256. Recorder aporta intervalos ausentes sin sumar sus muestras a las de captura directa. Una vez guardado el catálogo, la captura puede arrancar sin conexión al servidor. **Estado de captura** indica entregas pendientes, bloqueos y huecos.

Cada 15 minutos se consulta al servidor qué intervalos cerrados carecen de datos válidos. Se vuelven a revisar los pendientes cada hora mientras estén dentro de la retención de Recorder y las últimas 48 horas al cambiar de día UTC. Las ventanas mixtas se señalan y se aprovechan sus muestras válidas. Para solicitar una reconstrucción concreta, usa la acción `registros_camaras_v2.recover` con `config_entry_id`, `entity_id`, `from` y `to` en ISO 8601 con zona horaria, alineados a cinco minutos, hasta 31 días por solicitud. El fin es exclusivo y debe haber transcurrido el margen de dos minutos.

Si falla la lectura o el procesamiento de una página de Recorder, se conserva el último cursor confirmado del sensor y se reintenta con esperas de 1 a 15 minutos. Una consulta correcta sin estados cierra el intervalo sin fabricar mediciones. `recorder_failures` muestra los fallos pendientes y `recovery_checkpoints` indica las ventanas vacías o con muestras inválidas del último bloque completado.

Los lotes de resúmenes rechazados se conservan y se reenvían sin cambios tras 5 minutos, 30 minutos y 6 horas. Si el rechazo persiste, quedan bloqueados sin impedir el envío de otros lotes mientras haya capacidad local. `rejected_batches` muestra hasta diez lotes afectados. **Reintentar recuperación y envíos** adelanta los reintentos y desbloquea las entregas sin repetir intervalos ya procesados.

### Estadísticas históricas

Para actualizar el histórico auxiliar usa `registros_camaras_v2.recover` con `config_entry_id` y `statistics: true`. Se lee `statistics_short_term` en bloques de hasta siete días desde el cursor de cada sensor o desde la primera estadística disponible. Solo se aceptan medias de cinco minutos en la unidad del catálogo. Los envíos pendientes se reanudan al arrancar; las nuevas consultas requieren una solicitud. `native_statistics` en **Estado de captura** indica los sensores al día, el cursor más antiguo y los errores.

En `reading-windows`, `lane=ha_statistics` identifica una media ponderada por tiempo. Los recuentos e instantes de muestra son nulos. Solo aparece cuando falta el resumen de muestras: incluso un resumen inválido tiene prioridad. Las estadísticas no acreditan observaciones físicas en `coverage`, ocupación ni desviaciones. Sin resumen ni estadística se mantiene el hueco.

## Desarrollo

Desde la raíz, `npm ci` y `npm run cards:build` compilan las tarjetas. Desde este directorio, `uv sync --frozen --group dev` instala el entorno, `uv run pytest -q` ejecuta las pruebas y `uv run python package.py` prepara el ZIP de HACS con el módulo compilado.
