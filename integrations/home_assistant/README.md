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
title: 407 Postsalado
```

Las tarjetas `custom:consignas-lot-card`, `custom:consignas-movement-card` y `custom:consignas-app-card` solo requieren la conexión. Cada tarjeta define sus propios controles y usa el servicio de administración `registros_camaras_v2.request` para acceder a la API. Si se pierde la confirmación, **Reintentar** conserva el comando exacto en la misma pestaña.

## Captura

La integración agrupa las muestras por sensor en intervalos UTC de cinco minutos. La cola SQLite guarda resúmenes completos hasta verificar el recibo y su SHA-256. Recorder aporta intervalos ausentes sin sumar sus muestras a las de captura directa. Una vez guardado el catálogo, la captura puede arrancar sin conexión al servidor. **Estado de captura** indica entregas pendientes, bloqueos y huecos.

## Desarrollo

Desde la raíz, `npm ci` y `npm run cards:build` compilan las tarjetas. Desde este directorio, `uv sync --frozen --group dev` instala el entorno, `uv run pytest -q` ejecuta las pruebas y `uv run python package.py` prepara el ZIP de HACS con el módulo compilado.
