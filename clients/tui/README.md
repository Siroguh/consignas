# Consignas · Terminal

Cliente independiente de la API, escrito en TypeScript con Bun y [OpenTUI Core](https://opentui.com/docs). El servidor decide permisos, ocupación, referencias, vencimientos y desviaciones. Las fechas civiles y las horas visibles corresponden a `Europe/Madrid`.

## Uso local

Desde `clients/tui`, con Bun ≥ 1.3.14 y la API de esta versión:

```sh
bun install --frozen-lockfile
bun start
bun start lote 2026/422601
```

Define `CONSIGNAS_API_URL` (por defecto `http://127.0.0.1:8000/api`) y `CONSIGNAS_TOKEN` en el entorno o en `clients/tui/.env`. Al usar una clave de API, la terminal consulta sus permisos en `/operator`. Los favoritos, borradores de planes y envíos pendientes se guardan en `XDG_STATE_HOME` o `~/.local/state`, separados por servidor y espacio de trabajo.

## Terminal web

La terminal web es de uso individual. Iniciar sesión da acceso completo a producción, planes y catálogo. El proveedor de identidad controla el acceso; Consignas no requiere altas de usuario ni claves de API para la terminal web. Todas las pestañas comparten el espacio de trabajo de la terminal.

El puente Nginx consulta `POST /api/terminal-sessions` antes de servir la terminal y al abrir el WebSocket. Rust comprueba la identidad y emite una clave opaca por sesión que solo viaja internamente a ttyd. La sesión dura como máximo una hora y nunca más que la identidad verificada. Pulsa `q` para cerrar la sesión de esa pestaña. Para entrar de nuevo, recarga la página.

### Desarrollo con Tailscale Serve

En Linux con Docker Compose, Tailscale, `jq` y OpenSSL, usa `APP_ENV=local`. El script limita el acceso a la cuenta propietaria del equipo en Tailscale. Con la base de desarrollo en marcha:

```sh
cargo run -- migrate
clients/tui/dev.sh
```

Abre la URL HTTPS que muestra Serve (puerto `8443`). El script usa una API en `127.0.0.1:8011`, ttyd en `127.0.0.1:7681` y el puente en `127.0.0.1:7682`. Solo el puente local recibe la clave temporal para acreditar la cabecera de Serve. `Ctrl+C` cierra esta instancia. Para ocultar las barras del navegador usa `F11`.

### Producción con Cloudflare Access

1. Antes de proteger el dominio, crea una aplicación de Access para `consignas.villarroya.org/api` y `consignas.villarroya.org/up` con política **Bypass** para todos. Estas rutas más específicas mantienen la autenticación propia de la API y evitan redirecciones en Home Assistant.
2. Protege `consignas.villarroya.org` como aplicación web autohospedada. Limita la política al correo del administrador y selecciona [Passkeys](https://developers.cloudflare.com/cloudflare-one/integrations/identity-providers/passkeys/) como único método. Para la primera entrada, selecciona **Sign in with a passkey** y **Don't have a passkey? Set one up** y verifica el correo.
3. En Dokploy, `compose.dokploy.yaml` usa los identificadores públicos `CF_ACCESS_TEAM` y `CF_ACCESS_AUD` de la aplicación de terminal. Nginx Proxy Manager debe conservar el Host y admitir WebSockets hacia `192.168.1.4:18080`. El puente dirige `/api` y `/up` a Rust y protege la terminal en `/`, `/token` y `/ws`. Solo el puente puede abrir sesiones.
4. Abre la terminal e inicia sesión en Access. Rust verifica la firma RS256, el emisor, la audiencia y la vigencia del JWT de Access. La identidad de desarrollo no se acepta en producción.

## Navegación

`F1` o un clic en **Ayuda** abre las teclas de manejo sobre la pantalla actual, también en formularios. Fuera de los campos de texto puedes usar `?`. Desplázate con las flechas, la rueda, `RePág` y `AvPág`. Cierra con `Esc`, `F1` o un clic fuera de la ventana.

`1` Inicio · `2` Cámaras · `3` Lotes · `4` Incidencias · `Ctrl+P` comandos · `/` buscar · `↑↓` o `j/k` elegir · `Enter` abrir · `Tab` cambiar panel · `Esc` volver · `r` actualizar · `n` recepción · `m` mover · `h` histórico · `u` recuperar operación · `?` ayuda · `q` salir. En campos de texto los caracteres se escriben literalmente.

## Edición

Elige una fila y pulsa `e` para editar cuando aparezca el atajo. En formularios usa `↑↓` para elegir, `Enter` para avanzar, `Mayús+Tab` para retroceder y `s` para confirmar desde el resumen. También puedes pulsar los controles y las opciones con el ratón. Si se pierde la respuesta, `u` permite revisar y reenviar el mismo comando con su UUID original.

**Lotes.** `/` busca por código exacto y `f` incluye los finalizados. `n` recibe en la 102 sin pedir destino. En la ficha, `c` corrige la recepción. A partir de los 15 días naturales, selecciona la porción pendiente y pulsa `m` para indicar fecha, número de cámaras y piezas por cámara. El resto queda en la 102. En otras porciones, `m` permite mover o finalizar y `d` repartir entre cámaras. El almacén 108 mantiene las piezas en curso; Finalizado las retira de la ocupación.

**Recorrido.** `h` abre los hechos del lote. `e` envía los campos modificados y `x` permite anular un movimiento. Si ya está anulado, `x` corrige la fecha y `e` lo reactiva. `a` añade una laguna con fin exclusivo y `x` la retira. `d` corrige solo un descendiente. Revisa los efectos derivados antes de confirmar. `v` abre las revisiones de la recepción o el movimiento y `b` su comprobante. `y` abre la trazabilidad del lote, las porciones consumidas, las lagunas y las revisiones originales. Operaciones y consignas se pueden paginar por separado.

**Altas tardías.** `H` abre la lista y `a` crea un borrador en el servidor. En el alta, `h` abre revisiones. Puedes añadir movimientos parciales antes de completar la recepción. Sobre un movimiento, `d` edita datos parciales y origen, `i` inserta antes, `o` reordena y `x` retira. Al quitar el origen de una rama, elige otro antes de publicar. `b` abre la edición conjunta: cambia varias ramas, la recepción y las lagunas y pulsa `s` para guardar una sola revisión. Salir de la edición conjunta descarta los cambios locales. Cada posición confirmada requiere una laguna que termine en su fecha. `c` confirma la distribución prevista y `p` publica el lote.

**Cámaras.** `p` abre el plan y `s` las consignas registradas. La 102 Salado mantiene 1–3 °C y 80–100 % HR hasta la salida de las piezas y no requiere ajustes. En su plan, `d` abre las alertas por lote. En las demás cámaras, tras ajustar el equipo, pulsa `a`, indica la fecha y revisa los valores del plan antes de pulsar **Aplicar**. `c` registra otros valores. `x` retira el ajuste manual vigente y deja el plan pendiente de aplicar. Se conservan los últimos valores físicos hasta el siguiente ajuste o vaciado. `X` corrige la fecha de una retirada anterior. Hoy cuenta desde el registro; los días anteriores, desde medianoche de Madrid o desde la primera recepción si la cámara estaba vacía. `y` consulta planes por día o instante, sensores por instante, ajustes manuales y cambios de catálogo. La ficha muestra los cambios pendientes, la evaluación y sus alertas.

**Planes.** `P` abre la lista. `e` edita el plan seleccionado o retoma su borrador local. `h` abre el historial: entra en una versión y pulsa `e` para usar sus etapas y reglas como base. `a` crea una plantilla. Desde una cámara sin plan, `o` copia una definición. En el borrador, `a` añade una etapa, `d` añade una regla a la etapa, `x` quita la selección y `w` descarta el borrador. Deja sin duración solo la etapa final. `p` publica una versión nueva con la revisión de partida.

En la lista de planes, `x` incluye archivados y `v` abre el registro de ediciones. Al copiar, `Enter` carga una copia editable y `c` copia directamente la versión vigente al confirmar.

**Catálogo.** `c` desde la lista de cámaras o sensores. `a` crea, `e` renombra, `x` archiva o restaura e `y` abre el historial. En sensores, `o` consulta las fuentes y su procesamiento. `v` edita la asignación fija. `t` abre la edición avanzada: `a` añade periodos, `Enter` modifica, `x` retira, `p` publica la lista completa y `d` desvincula para todo el historial. El fin es exclusivo y los huecos quedan sin asignar. Los cambios sin publicar se descartan al salir.

**Incidencias.** `f` cambia de filtro, `/` busca por lote y `g` combina hecho, gestión, evidencia, cámara y lote. `a` registra una incidencia desde el lote o una actuación desde el expediente. `t` cambia el estado de gestión, `e` corrige una anotación manual y `c` corrige la actuación seleccionada. `h` abre revisiones, `b` todas las actuaciones y `v` el historial de la elegida. Cerrar la gestión no pone fin al hecho físico.

En la ficha de incidencia, `x` elimina la incidencia de la gestión y conserva la evidencia. En `P`, `t` renombra una plantilla activa sin publicar una versión ni cambiar su código.

En la ficha del lote, `t` corrige las piezas iniciales. «Mantener recorrido» ajusta los traslados completos y conserva el número de piezas de los parciales. Si faltan piezas, elige «Ajustar movimientos y ramas». Revisa las salidas y los restos calculados antes de confirmar con `s`.

## Seguimiento

**Sensores:** `g` sensores · `z` 6/24/72 h · `b` anterior · `d` siguiente · `v` ahora.

En la gráfica, `t` elige hasta 31 días, `c` consulta cobertura física, `a` analiza desviaciones para los límites y la duración indicados e `y` abre el diagnóstico. Los instantes se introducen en UTC o en formato ISO con zona; los días civiles son de Madrid. `Enter` abre el resumen original de cinco minutos. Las estadísticas recuperadas de Home Assistant no acreditan cobertura física. El análisis distingue tiempo medido fuera de rango y tiempo desconocido.

Las tarjetas con atajo se activan con clic o con `F5`–`F8`. `Tab` alterna entre paneles o abre el detalle a pantalla completa en terminales estrechas. En la búsqueda, `↑↓` recorre las coincidencias de la vista y `Enter` acepta la selección o el texto introducido.

En Inicio, las flechas recorren el mapa y la semana. `Enter` abre la selección. En Sensores o en el histórico, `f` añade o quita un favorito local por operador y servidor. Inicio se actualiza cada cinco minutos.

El mapa usa la última ventana completa: `✓` en rango, `!` fuera, `?` sin cobertura suficiente, `–` sin consigna. La clasificación de 24 horas compara las mediciones con la consigna actual y cuenta una sola vez cada ventana fuera de rango por cámara. Las incidencias conservan la evaluación histórica del plan. La evolución diaria refleja las rutas vigentes y deja huecos en fechas con historial incompleto.
