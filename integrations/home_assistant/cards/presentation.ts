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

export const readingFormat = new Intl.NumberFormat('es-ES', { maximumFractionDigits: 2 });
