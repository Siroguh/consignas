# Prototipo de interfaz independiente

- Esta carpeta es una aplicación React y Vite autónoma. No reutilizar ni modificar la interfaz de la aplicación principal.
- Usar exclusivamente utilidades de Tailwind para los estilos. Priorizar datos y acciones; dejar el detalle adicional bajo demanda.
- El prototipo consulta datos reales mediante el adaptador de servidor de Vite. Las acciones de edición son pruebas locales en memoria y se descartan al recargar. No enviar escrituras a producción desde este prototipo.
- No sustituir ausencias de lecturas, planes o tramos conocidos por datos inventados. Las credenciales pertenecen al servidor y nunca deben entrar en el código del navegador.
- Antes de usar UI SDK, seguir su skill si está instalada y leer `node_modules/@ui-sdk/react/docs/llms.txt`. Para construir componentes, consultar por encabezados `core.md` y leer `rendering.md` en ese mismo directorio.
