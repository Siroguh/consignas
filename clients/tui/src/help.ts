import type { Control, Item } from './terminal';

export function shortcuts(title: string, controls: Control[]): Item[] {
    const lines: Item[] = [];
    function group(name: string, entries: [string, string][], tone: Item['tone'] = 'humidity') {
        if (!entries.length) return;
        lines.push({ section: true, text: name });
        for (const [label, text] of entries) lines.push({ label, text, tone });
    }
    const aliases: Record<string, string> = { return: 'Enter', escape: 'Esc', 'shift+tab': 'Mayús+Tab', tab: 'Tab' };
    group(
        title,
        controls.map((c) => [aliases[c.key] ?? c.key.replace(/^f(\d+)$/, 'F$1'), c.label]),
        'accent',
    );
    group('Navegación', [
        ['F1 · ?', 'Abrir o cerrar la ayuda'],
        ['1 · 2 · 3 · 4', 'Inicio · Cámaras · Lotes · Incidencias'],
        ['↑ ↓ · k j', 'Fila anterior o siguiente'],
        ['← →', 'Cambiar de panel o de casilla'],
        ['Tab', 'Alternar entre paneles'],
        ['RePág · AvPág', 'Subir o bajar una página'],
        ['Inicio · Fin', 'Ir al principio o al final'],
        ['Enter', 'Abrir la selección'],
        ['Esc', 'Volver, quitar el filtro o cancelar'],
        ['F5 – F8', 'Abrir el indicador correspondiente'],
        ['Ctrl+P', 'Buscar un comando'],
        ['/', 'Buscar o filtrar la vista'],
        ['l', 'Ir a un lote por código'],
        ['r', 'Actualizar'],
        ['u', 'Recuperar una operación pendiente'],
        ['q · Ctrl+C', 'Salir de Consignas'],
    ]);
    group(
        'Accesos directos · Mayús + letra',
        [
            ['P', 'Planes'],
            ['G', 'Catálogo de ubicaciones'],
            ['S', 'Catálogo de sensores'],
            ['H', 'Altas tardías'],
        ],
        'lilac',
    );
    group('Formularios y búsquedas', [
        ['F1', 'Ayuda mientras escribes'],
        ['↑ ↓', 'Elegir opción o resultado'],
        ['Enter · Tab', 'Avanzar al siguiente campo'],
        ['Mayús+Tab', 'Volver al campo anterior'],
        ['Enter', 'Aceptar un resultado o ejecutar un comando'],
        ['s', 'Confirmar la operación en el resumen'],
        ['Esc', 'Revisar campos o cancelar'],
    ]);
    group('Cámaras y sensores', [
        ['p · s', 'Plan · Consignas'],
        ['c · x', 'Aplicar o retirar consigna manual'],
        ['X', 'Corregir fecha de retirada anterior'],
        ['i', 'Incidencias de la cámara'],
        ['b · g', 'Planes · Sensores'],
        ['c', 'Catálogo desde la lista'],
        ['a · e', 'Crear o renombrar'],
        ['h · f', 'Histórico del sensor · Favorito'],
        ['b · d', 'Intervalo anterior o siguiente'],
        ['z', 'Alternar entre 6, 24 y 72 horas'],
        ['v', 'Volver a ahora en el histórico'],
        ['y', 'Historial de cámara o diagnóstico de sensor'],
        ['t · c · a', 'En gráfica: periodo · cobertura · desviaciones'],
        ['o', 'Fuentes y procesamiento desde sensores'],
        ['h', 'En consignas: intervenciones manuales'],
        ['v', 'Asignación fija en la lista de sensores'],
    ]);
    group('Lotes y recorrido', [
        ['n', 'Recibir lote'],
        ['f', 'Alternar en curso y todos'],
        ['m', 'Mover o finalizar una porción'],
        ['h · i', 'Recorrido · Incidencias'],
        ['y', 'Trazabilidad, revisiones y porciones'],
        ['v · b', 'En movimiento: revisiones · comprobante'],
        ['d', 'Corregir un movimiento posterior'],
        ['e · c', 'Editar lote · Corregir recepción'],
        ['t', 'Corregir cantidad inicial y revisar los parciales'],
        ['a', 'Anotar incidencia en el lote'],
        ['a', 'Añadir laguna en el recorrido'],
        ['e · x', 'Corregir o anular un movimiento o una laguna'],
        ['b', 'Altas tardías'],
    ]);
    group('Altas tardías', [
        ['a · e', 'Crear o editar un alta'],
        ['h', 'Revisiones del alta'],
        ['b · s', 'Edición conjunta · Guardar una única revisión'],
        ['d · i · o', 'Datos parciales · Insertar antes · Reordenar'],
        ['x', 'Retirar un movimiento o una laguna'],
        ['c · p', 'Confirmar distribución · Publicar'],
    ]);
    group('Incidencias', [
        ['f', 'Siguiente filtro'],
        ['g', 'Combinar hecho, gestión, evidencia, cámara y lote'],
        ['h · b · v', 'Revisiones · Actuaciones · Actuación elegida'],
        ['y · d', 'Ficha completa · Mediciones de la alerta'],
        ['A · B · C', 'Activos · Abiertas · Seguimiento'],
        ['D · E · F', 'Evidencia nueva · Cerradas · Todas'],
        ['t', 'Cambiar estado de gestión'],
        ['e', 'Editar incidencia manual'],
        ['x', 'Eliminar incidencia'],
        ['a · c', 'Añadir o corregir una actuación'],
    ]);
    group('Planes', [
        ['a · e', 'Crear o editar plan'],
        ['t', 'Renombrar plantilla'],
        ['h', 'Historial de versiones'],
        ['v · x', 'Ediciones · Incluir u ocultar archivados'],
        ['c', 'Al copiar: aplicar la versión vigente del servidor'],
        ['b', 'Planes o versión vigente'],
        ['o', 'Copiar un plan a una cámara sin plan'],
        ['a · d', 'Añadir etapa o regla al borrador'],
        ['e · x', 'Editar o quitar la etapa o regla'],
        ['w · p', 'Descartar borrador · Publicar versión'],
    ]);
    group('Catálogo', [
        ['g', 'Alternar ubicaciones y sensores'],
        ['a · e', 'Crear o renombrar'],
        ['x', 'Archivar o restaurar'],
        ['v', 'Editar asignación fija'],
        ['y', 'Historial, también de elementos archivados'],
        ['t', 'Asignación avanzada de un sensor'],
        ['a · x · p · d', 'Añadir periodo · Quitar · Publicar · Desvincular'],
    ]);
    return lines;
}
