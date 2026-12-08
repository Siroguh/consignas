# Consignas

Seguimiento de temperatura y humedad durante la curación del jamón, relacionado con los planes de las cámaras y el recorrido de cada lote.

Las reglas acordadas se conservan en [Decisiones de la aplicación](docs/database-plan.es.md).

- Laravel for Rust y PostgreSQL; empaquetado en Docker.
- Servicio solo API: los recursos se exponen bajo `/api` y la comprobación de salud JSON en `/up`. No hay interfaz web.
- PostgreSQL y la aplicación se ejecutan en dos contenedores separados. El contenedor de la aplicación ejecuta también el procesamiento periódico.
- El despliegue en Dokploy utiliza `compose.dokploy.yaml`. Nginx Proxy Manager publica `https://consignas.villarroya.org` y reenvía a `http://192.168.1.4:18080`. PostgreSQL no publica un puerto en el servidor.
- La integración se distribuye desde este repositorio mediante HACS, con el dominio `registros_camaras_v2`.
- Home Assistant captura, conserva y entrega los reportes. La aplicación calcula las condiciones e incidencias.
- Las cantidades se cuentan en piezas. Cada lote conserva su identidad al dividirse entre cámaras y volver a reunirse.
- Las correcciones conservan la evidencia y atribución anteriores.
- El detalle de documentos sanitarios y avisos queda aplazado.

La documentación recoge decisiones estables, no el estado de desarrollo ni el historial de cambios.
