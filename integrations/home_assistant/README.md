# Captura desde Home Assistant

## Decisiones

- La integración se limita a capturar los reportes de los sensores elegidos, conservarlos localmente y entregarlos a la aplicación.
- Planes, lotes, consignas e incidencias se resuelven en Laravel/PostgreSQL.
- Cada reporte distinto conserva su identidad y contenido, aunque repita el valor de otro. Un reenvío conserva los mismos bytes y claves.
- La cola local es durable. El receptor confirma custodia después de guardar los datos y el trabajo pendiente.
- La captura directa y la recuperación del histórico tienen recursos separados.
- Se recupera el histórico que conserve Recorder; no se inventan reportes ausentes ni se fusionan identidades por coincidencia de hora y valor.
- Las credenciales pertenecen a la configuración, nunca al código ni al paquete.
- Se confía en las dependencias; las pruebas propias verifican el comportamiento de la aplicación.

Reglas compartidas: [Decisiones de la aplicación](../../docs/database-plan.es.md).
