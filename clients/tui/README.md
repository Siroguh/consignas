# Consignas · Terminal

Cliente independiente de la API, escrito en TypeScript con Bun y [OpenTUI Core](https://opentui.com/docs). El servidor decide permisos, ocupación, referencias, vencimientos y desviaciones. Las fechas civiles y las horas visibles corresponden a `Europe/Madrid`.

## Uso local

Desde `clients/tui`, con Bun ≥ 1.3.14 y la API de esta versión:

```sh
bun install --frozen-lockfile
bun start
bun start lote 2026/422601
```

Define `CONSIGNAS_API_URL` (por defecto `http://127.0.0.1:8000/api`) y `CONSIGNAS_TOKEN` en el entorno o en `clients/tui/.env`. La terminal consulta los permisos en `/operator`. Con servidores que solo anuncian el permiso de producción, `CONSIGNAS_SCOPES=plans,catalogue` muestra esos controles adicionales. La API autoriza cada petición. Los favoritos, borradores de planes y envíos pendientes se guardan por servidor y operador en `XDG_STATE_HOME` o `~/.local/state`.

## Navegación

`F1` o un clic en **Ayuda** abre las teclas de manejo sobre la pantalla actual, también en formularios. Fuera de los campos de texto puedes usar `?`. Desplázate con las flechas, la rueda, `RePág` y `AvPág`. Cierra con `Esc`, `F1` o un clic fuera de la ventana.

`1` Inicio · `2` Cámaras · `3` Lotes · `4` Incidencias · `Ctrl+P` comandos · `/` buscar · `↑↓` o `j/k` elegir · `Enter` abrir · `Tab` cambiar panel · `Esc` volver · `r` actualizar · `n` recepción · `m` mover · `h` histórico · `u` recuperar operación · `?` ayuda · `q` salir. En campos de texto los caracteres se escriben literalmente.

## Edición

Elige una fila y pulsa `e` para editar cuando aparezca el atajo. En formularios usa `↑↓` para elegir, `Enter` para avanzar, `Mayús+Tab` para retroceder y `s` para confirmar desde el resumen. También puedes pulsar los controles y las opciones con el ratón. Si se pierde la respuesta, `u` permite revisar y reenviar el mismo comando con su UUID original.

**Lotes.** `/` busca por código exacto y `f` incluye los finalizados. `n` recibe en 102 con traslado automático a los 15 días naturales. En la ficha, `c` corrige la recepción y `m` mueve las piezas de la porción seleccionada. El resto conserva su procedencia. El almacén 108 mantiene las piezas en curso; Finalizado las retira de la ocupación.

**Recorrido.** `h` abre los hechos del lote. `e` corrige el seleccionado, `x` anula un movimiento o retira una laguna y `a` añade una laguna con fin exclusivo. Cuando hay movimientos posteriores, puedes ajustar sus ramas. Si el servidor devuelve efectos derivados, revisa el antes y el después y confirma de nuevo.

**Altas tardías.** `b` desde Lotes. `a` crea un borrador en el servidor. Añade movimientos, posiciones confirmadas y lagunas. Cada posición requiere una laguna que termine en su fecha. `c` confirma la distribución prevista y `p` publica el lote.

**Cámaras.** `p` abre el plan, `s` las consignas registradas, `c` aplica una consigna manual y `x` la retira.

**Planes.** `P` abre la lista. `e` edita el plan seleccionado o retoma su borrador local. `h` abre el historial: entra en una versión y pulsa `e` para usar sus etapas y reglas como base. `a` crea una plantilla. Desde una cámara sin plan, `o` copia una definición. En el borrador, `a` añade una etapa, `d` añade una regla a la etapa, `x` quita la selección y `w` descarta el borrador. Deja sin duración solo la etapa final. `p` publica una versión nueva con la revisión de partida.

**Catálogo.** `c` desde la lista de cámaras o sensores. `a` crea, `e` renombra y `x` archiva o restaura. En un sensor, `v` edita la asignación fija con su procedencia y evidencia.

**Incidencias.** `f` cambia de filtro y `/` busca por lote. `a` registra una incidencia desde el lote o una actuación desde el expediente. `t` cambia la gestión y el responsable, `e` corrige una anotación manual y `c` corrige la actuación seleccionada. Cerrar la gestión no pone fin al hecho físico.

## Seguimiento

**Sensores:** `g` sensores · `z` 6/24/72 h · `b` anterior · `d` siguiente · `v` ahora.

Las tarjetas con atajo se activan con clic o con `F5`–`F8`. `Tab` alterna entre paneles o abre el detalle a pantalla completa en terminales estrechas. En la búsqueda, `↑↓` recorre las coincidencias de la vista y `Enter` acepta la selección o el texto introducido.

En Inicio, las flechas recorren el mapa y la semana. `Enter` abre la selección. En Sensores o en el histórico, `f` añade o quita un favorito local por operador y servidor. Inicio se actualiza cada cinco minutos.

El mapa usa la última ventana completa: `✓` en rango, `!` fuera, `?` sin cobertura suficiente, `–` sin consigna. La clasificación de 24 horas compara las mediciones con la consigna actual y cuenta una sola vez cada ventana fuera de rango por cámara. Las incidencias conservan la evaluación histórica del plan. La evolución diaria refleja las rutas vigentes y deja huecos en fechas con historial incompleto.
