export function decimal(value: unknown): string {
    const raw = String(value ?? '');
    if (!/^-?\d+(?:\.\d+)?$/.test(raw)) return raw || 'No consta';
    const [whole, fraction = ''] = raw.split('.');
    const grouped = whole!.replace(/\B(?=(\d{3})+(?!\d))/g, '.');
    const significant = fraction.replace(/0+$/, '');
    return significant ? `${grouped},${significant}` : grouped;
}

export function calendarDate(value: string): string {
    const parts = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
    return parts ? `${parts[3]}/${parts[2]}/${parts[1]}` : value;
}

export function sensorName(name: string): string {
    if (!name.startsWith('sensor.')) return name;
    const entity = name.slice(7);
    const metric = entity.endsWith('_temperature')
        ? 'Temperatura'
        : entity.endsWith('_humidity')
          ? 'Humedad'
          : 'Sensor';
    const place = entity
        .replace(/_(temperature|humidity)$/, '')
        .replace(/^camara_/, 'Cámara ')
        .replace(/^secadero_/, 'Secadero ')
        .replaceAll('_', ' ');
    return `${metric} · ${place}`;
}

export const readingFormat = new Intl.NumberFormat('es-ES', { maximumFractionDigits: 2 });
