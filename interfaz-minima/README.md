# Consignas · interfaz mínima

Prototipo autónomo de React, TypeScript, Tailwind CSS y Vite. Usa UI SDK para los controles segmentados accesibles, Recharts para las curvas y Lucide para los iconos. Consulta la API real mediante un adaptador de servidor propio, sin reutilizar la interfaz de la aplicación existente.

## Arrancar

```sh
cd interfaz-minima
npm install
npm run dev
```

Abrir **http://localhost:5174**. El puerto es fijo y no sustituye al servidor de la aplicación principal.

```sh
npm run build
npm test
```

## Diseño

- **Lotes:** selector de lote y cámara, reparto actual, recepción, movimientos completos o parciales con fecha, correcciones, curvas y recorrido histórico.
- **Cámaras:** lecturas, atribución a los lotes presentes, plan editable por etapas, rangos, duración, umbrales de aviso y ajustes manuales con motivo.
- **Avisos:** desviaciones sostenidas y retrasos, con enlaces a los lotes y cámaras afectados. Revisar un aviso no elimina el hecho.

Los formularios aparecen junto al dato que modifican. El reparto tiene una fila de destino y piezas por cámara; se pueden añadir más destinos. Los desplegables sirven para elegir lotes, cámaras, porciones y filtros. Las cámaras ocupadas aparecen primero, con acceso al catálogo completo mediante selector.

## Datos y alcance

Los lotes, recorridos efectivos, correcciones, planes, asignaciones de sensores, lecturas e incidencias se consultan en la aplicación real. Los días y las fechas se interpretan en `Europe/Madrid`. El botón de recarga vuelve a consultar los datos y descarta las pruebas locales.

Los formularios de alta, movimientos, correcciones, lecturas, consignas, planes y revisión de avisos son **pruebas locales en memoria**. No escriben en producción. Una corrección que invalidaría movimientos posteriores se bloquea en vez de inventar su reconstrucción.

Se mantienen las decisiones de dominio: recepción en 102, transición a los 15 días, edad desde la recepción, planes propios de cámara, referencia del lote más antiguo y etapa final sin vencimiento artificial. Las porciones reunidas mantienen sus procedencias.

Las curvas usan los resúmenes reales de cinco minutos. Cada punto conserva la media almacenada de su ventana de cinco minutos, sin reagrupar ni rellenar huecos. Cada sensor pertenece a una cámara con independencia de su fecha de alta. Solo se atribuyen sus ventanas al lote durante las estancias conocidas en esa cámara. El periodo de siete días se cuenta desde el final de la estancia hacia atrás. El rango del plan se muestra desde la asignación vigente, sin inventar sus límites antes de esa fecha. Los valores ausentes se muestran como «—».

El adaptador de Vite ofrece únicamente `GET /prototype-api/snapshot` y `GET /prototype-api/readings`. La instantánea tiene una caché de 30 segundos y las consultas paginadas se recorren completas. Las incidencias proceden de los cálculos del backend; el prototipo no ejecuta su propio motor ni entrega notificaciones.

## Conexión del servidor

Por defecto se consulta `http://192.168.1.4:18080` con la cabecera de host `consignas.villarroya.org`, usando la credencial local existente en `../.local/production-api-token.txt`. La credencial se lee en el servidor; nunca se envía al navegador ni se incluye en el paquete compilado.

Se pueden configurar `CONSIGNAS_API_ORIGIN`, `CONSIGNAS_API_HOST` y `CONSIGNAS_TOKEN_FILE`, o proporcionar `CONSIGNAS_API_TOKEN` al proceso del servidor. Son variables del servidor, no variables `VITE_*`. `npm run preview` también instala el adaptador; un alojamiento puramente estático necesitaría su propio servicio de lectura.
