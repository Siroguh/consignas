# Consignas · Plan de la interfaz de terminal

## Objetivo y límites

Inicio al arrancar y producción a una tecla. La terminal es un cliente independiente de la API, escrito en TypeScript con Bun y [OpenTUI Core](https://opentui.com/docs). No importa código de las tarjetas ni accede a PostgreSQL. El servidor decide permisos, ocupación, referencias, vencimientos y desviaciones. Las fechas civiles y las horas visibles corresponden a `Europe/Madrid`.

## Primera entrega

1. **Contrato HTTP.** Consultar el operador autenticado. Filtrar incidencias por estado del hecho, gestión, evidencia posterior al cierre y lote, antes de paginar. Buscar lotes por código exacto. Los filtros son de dominio, la organización visual corresponde al cliente.
2. **Navegación.** En 80×24, alternar entre lista y detalle. Con suficiente anchura, mantener ambos visibles. Conservar selección por identidad, filtro y desplazamiento al volver. Ofrecer paleta de comandos, ayuda contextual y acceso directo a un lote. Mostrar hora de consulta, paginación y errores sin confundir una desconexión con una lista vacía.
3. **Inicio e incidencias.** Enlazar la ocupación actual, consignas registradas, lecturas, cambios conocidos y expedientes. Contar una sola vez cada lote repartido y excluir las piezas finalizadas. En Incidencias abrir los hechos activos con cualquier gestión, incluso cerrados. Separar hechos, seguimiento humano y evidencia nueva. Registrar observaciones y actuaciones. Distinguir tiempo medido y supuesto, resultados históricos y ventanas vigentes. Las notificaciones son independientes.
4. **Lotes.** Distinguir distribución confirmada, porciones finalizadas, movimientos, confirmaciones de posición y lagunas. Conservar procedencia e identificador aunque dos ramas compartan cámara. Registrar recepciones en 102 con fecha, piezas, siguiente cámara y motivo; mostrar la transición automática a los 15 días naturales.
5. **Cámaras.** Mostrar ocupación y referencia, plan y etapa, límites nominales y aplicados, evaluación pendiente y medidas por sensor. Presentar intervalos completos de cinco minutos, con media, extremos, número de muestras y huecos explícitos. No interpolar ni recalcular desviaciones en la terminal.
6. **Traslados.** Elegir la porción exacta, destino, cantidad, fecha y motivo. Revisar origen, destino y remanente; mover 30 de 80 deja 50. Diferenciar almacenamiento de finalización. Releer la porción antes del envío y resolver los empates de referencia cuando proceda.
7. **Confirmación y recuperación.** Exigir una confirmación expresa. Antes del envío, guardar localmente el comando con su UUID, servidor y operador, sin credenciales. Ante resultado incierto ofrecer el mismo envío tras reiniciar. Nunca sustituir una porción ni generar otro UUID automáticamente. Una respuesta de conflicto requiere volver a consultar los datos.

## Segunda entrega

Las correcciones retrospectivas requieren revisión de consecuencias y versiones. Los borradores de altas tardías conservan información parcial sin confirmar estancias. La edición de planes publica versiones inmutables. La gestión de incidencias y las excepciones manuales conservan autor, motivos y revisiones.

## Uso local

Desde `clients/tui`, con Bun ≥ 1.3.14 y la API de esta versión:

```sh
bun install --frozen-lockfile
bun start
bun start lote 2026/422601
```

Define `CONSIGNAS_API_URL` (por defecto `http://127.0.0.1:8000/api`) y `CONSIGNAS_TOKEN` (clave de operador) en el entorno o en `clients/tui/.env`. Para registrar operaciones hace falta permiso de producción. La recuperación utiliza el directorio de estado del usuario (`XDG_STATE_HOME` o `~/.local/state`).

`1` Inicio · `2` Cámaras · `3` Lotes · `4` Incidencias · `Ctrl+P` comandos · `/` buscar · `↑↓` o `j/k` elegir · `Enter` abrir · `Tab` cambiar panel · `Esc` volver · `r` actualizar · `n` recepción · `m` mover · `h` histórico · `u` recuperar operación · `?` ayuda · `q` salir. En campos de texto los caracteres se escriben literalmente.

En Lotes, `/` busca por código exacto y `f` abre también los finalizados. Abre el lote, elige una porción y pulsa `m`. Para repartir, escribe las piezas que salen; el resto conserva su procedencia en origen. Elige el destino con `↑↓`. `Enter` avanza, `Mayús+Tab` retrocede y `s` confirma desde el resumen. Si se pierde la respuesta, `u` permite revisar y reenviar la misma operación con el mismo operador.

En Incidencias, `f` cambia de filtro y `/` busca por lote. Los grupos de Inicio pueden solaparse; `10+` indica que hay más resultados. `a` registra una incidencia desde el lote o una actuación desde el expediente. En una cámara, `p` abre el plan, `s` las consignas registradas y `Enter` sobre un sensor abre su histórico. `b` retrocede 24 horas y `v` vuelve a las últimas 24 horas.
