# Captura desde Home Assistant

## Decisiones

- La integración se limita a capturar los reportes de los sensores elegidos, conservarlos localmente y entregarlos a la aplicación.
- Planes, lotes, consignas e incidencias se resuelven en Laravel/PostgreSQL.
- Cada reporte distinto conserva su identidad y contenido, aunque repita el valor de otro. Un reenvío conserva los mismos bytes y claves.
- La cola local es durable. El receptor confirma custodia después de guardar los datos y el trabajo pendiente.
- La captura directa y la recuperación del histórico tienen recursos separados.
- Cuando la aplicación activa la política de cinco minutos, se entregan resúmenes completos por sensor con suma, mínimo, máximo, muestras totales y numéricas; la media se obtiene de suma/muestras numéricas. La captura directa tiene prioridad por intervalo y Recorder aporta intervalos ausentes, sin sumar ambas vías.
- El protocolo resumido conserva una cola durable independiente para captura e histórico. Se confirma el contenido exacto por su hash; los reintentos reemplazan un resumen completo y nunca añaden sus muestras otra vez. Los intervalos vacíos no generan mediciones.
- Las entregas congeladas del formato anterior continúan hasta recibir confirmación exacta. El servidor conserva sus originales, completa los intervalos compactados y respeta los resúmenes completos y la prioridad de captura directa. Un recibo ya compactado se reconoce por el hash original y una indicación explícita de revisión; el cambio de política por sí solo no confirma una entrega.
- Se recupera el histórico que conserve Recorder; no se inventan reportes ausentes ni se fusionan identidades por coincidencia de hora y valor.
- Las credenciales pertenecen a la configuración, nunca al código ni al paquete.
- Se confía en las dependencias; las pruebas propias verifican el comportamiento de la aplicación.

Reglas compartidas: [Decisiones de la aplicación](../../docs/database-plan.es.md).
