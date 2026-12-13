import { fg, NativeImage, StyledText } from '@opentui/core';
import { interval, metric, stamp, time, val, type Series } from './views';

const axis = 8;
const grid = '#33485f',
    labels = '#96adc4',
    cursorColor = '#e6fff7';

function timeAxis(from: number, to: number, cols: number) {
    const dated = to - from > 24 * 3600000;
    const steps = cols >= (dated ? 72 : 44) ? 4 : cols >= (dated ? 36 : 22) ? 2 : 1;
    const ticks: string[] = Array(cols).fill(' ');
    for (let i = 0; i <= steps; i++) {
        const instant = from + ((to - from) * i) / steps;
        const label = dated && cols >= 24 ? stamp(instant).slice(0, 5) + ' ' + time(instant) : time(instant);
        const start = Math.max(
            0,
            Math.min(cols - label.length, Math.round(((cols - 1) * i) / steps) - Math.floor(label.length / 2)),
        );
        ticks.splice(start, label.length, ...label);
    }
    return ' '.repeat(axis) + ticks.join('');
}

function scale(values: number[], rows: number) {
    const min = Math.min(...values),
        max = Math.max(...values);
    const span = Math.max(0.2, max - min);
    const step = 10 ** Math.floor(Math.log10(span / 2));
    const low = Math.floor((min - (span - (max - min)) / 2) / step) * step;
    const high = Math.ceil((max + (span - (max - min)) / 2) / step) * step;
    const ticks = new Map<number, string>();
    const levels = rows >= 9 ? 4 : rows >= 5 ? 2 : 1;
    for (let i = 0; i <= levels; i++) {
        const row = Math.round(((rows - 1) * i) / levels);
        const value = high - ((high - low) * row) / (rows - 1);
        ticks.set(row, val(String(Number(value.toFixed(2)))));
    }
    return { ticks, y: (v: number) => ((high - v) / (high - low)) * (rows - 1) };
}

type Point = { x: number; y: number; index: number };

// Text terminals get a connected path made of edges shared by neighbouring cells.
function trace(points: (Point | null)[], cols: number, rows: number) {
    const cells = Array.from({ length: rows }, () => Array<string>(cols).fill(''));
    let previous: { x: number; y: number } | undefined;
    for (let i = 0; i < points.length; i++) {
        const p = points[i];
        if (!p) {
            previous = undefined;
            continue;
        }
        const x = Math.floor(p.x);
        let sum = p.y;
        const first = i;
        while (points[i + 1] && Math.floor(points[i + 1]!.x) === x) sum += points[++i]!.y;
        const y = Math.round(sum / (i - first + 1));
        if (!previous) cells[y]![x] = '─';
        else {
            let last = previous.y;
            for (let col = previous.x + 1; col <= x; col++) {
                const next = Math.round(previous.y + ((y - previous.y) * (col - previous.x)) / (x - previous.x));
                if (next === last) cells[next]![col] = '─';
                else {
                    cells[last]![col] = next > last ? '╮' : '╯';
                    for (let r = Math.min(next, last) + 1; r < Math.max(next, last); r++) cells[r]![col] = '│';
                    cells[next]![col] = next > last ? '╰' : '╭';
                }
                last = next;
            }
        }
        previous = { x, y };
    }
    return cells;
}

export function miniature(values: (number | null)[], cols: number) {
    const numbers = values.filter((v): v is number => v !== null);
    if (!numbers.length || cols < 2) return [];
    const low = Math.min(...numbers),
        high = Math.max(...numbers);
    const labels = high === low ? ['', val(String(low)), ''] : [val(String(high)), '', val(String(low))];
    const axis = Math.max(...labels.map((v) => v.length));
    const showAxis = cols >= axis + 18;
    if (showAxis) cols -= axis + 2;
    const path = values.map((value, index) =>
        value === null
            ? null
            : {
                  index,
                  x: (index * (cols - 1)) / Math.max(1, values.length - 1),
                  y: high === low ? 1 : (2 * (high - value)) / (high - low),
              },
    );
    return trace(path, cols, 3).map(
        (row, i) => (showAxis ? labels[i]!.padStart(axis) + ' │' : '') + row.map((c) => c || ' ').join(''),
    );
}

// On graphics terminals draw the five-minute means at sub-cell resolution.
function raster(
    points: (Point | null)[],
    cols: number,
    rows: number,
    ticks: Map<number, string>,
    color: string,
    selected?: Point | null,
) {
    const width = cols * 10,
        height = rows * 20;
    const pixels = new Uint32Array(width * height);
    const rgba = (hex: string) => {
        const rgb = parseInt(hex.slice(1), 16);
        return (0xff000000 | ((rgb & 255) << 16) | (rgb & 0xff00) | (rgb >>> 16)) >>> 0;
    };
    pixels.fill(rgba('#0c1624'));
    for (const row of ticks.keys()) {
        const start = (row * 20 + 10) * width;
        pixels.fill(rgba(grid), start, start + width);
    }
    const ink = rgba(color);
    const dot = (x: number, y: number, r: number, paint: number) => {
        for (let dy = -r; dy <= r; dy++) {
            const dx = Math.floor(Math.sqrt(r * r - dy * dy));
            const start = (y + dy) * width;
            pixels.fill(paint, start + Math.max(0, x - dx), start + Math.min(width, x + dx + 1));
        }
    };
    let previous: Point | null = null;
    for (const p of points) {
        if (!p) {
            previous = null;
            continue;
        }
        const start = previous ?? p;
        const dx = (p.x - start.x) * 10,
            dy = (p.y - start.y) * 20;
        const n = Math.max(1, Math.ceil(Math.max(Math.abs(dx), Math.abs(dy))));
        for (let i = 0; i <= n; i++)
            dot(Math.round(start.x * 10 + (dx * i) / n), Math.round(start.y * 20 + 10 + (dy * i) / n), 1, ink);
        previous = p;
    }
    if (selected) {
        const x = Math.floor(selected.x * 10),
            y = Math.round(selected.y * 20 + 10);
        for (let i = 0; i < height; i++) if (i % 8 < 4) pixels[i * width + x] = rgba(labels);
        dot(x, y, 5, rgba(cursorColor));
        dot(x, y, 3, ink);
    }
    return NativeImage.fromRgba(new Uint8Array(pixels.buffer), width, height);
}

export function plot(series: Series, width: number, height: number, color: string, cursor?: string) {
    const { sensor, points, from, to } = series;
    const cols = width - axis,
        rows = height - 1;
    const values = points.map((p) => (p?.mean == null ? null : Number(p.mean)));
    const numbers = values.filter((v): v is number => v !== null && Number.isFinite(v));
    const { ticks, y } = scale(numbers.length ? numbers : [0], rows);
    const targets: Point[][] = Array.from({ length: cols }, () => []);
    const x = (index: number) => ((index + 0.5) * cols) / points.length;
    const selected = cursor === undefined ? points.length - 1 : (Number(cursor) - from) / interval;
    const marker = cursor === undefined ? -1 : Math.floor(x(selected));
    const path = values.map((value, index) => {
        if (value == null || !Number.isFinite(value)) return null;
        const point = { x: x(index), y: y(value), index };
        targets[Math.floor(point.x)]!.push(point);
        return point;
    });

    const scaleLabels = Array.from({ length: rows }, (_, i) => [
        fg(labels)((ticks.get(i) ?? '').padStart(axis - 2) + ' '),
        fg(grid)(ticks.has(i) ? '├' : '│'),
    ]);
    const lines: (StyledText | string)[] = trace(path, cols, rows).map((row, i) => {
        if (!numbers.length) return i === Math.floor(rows / 2) ? '  Sin datos' : '';
        const tick = ticks.get(i);
        const chunks = [...scaleLabels[i]!];
        let run = '',
            ink = '';
        for (const [col, stroke] of row.entries()) {
            const highlighted = col === marker;
            const shade = stroke ? (highlighted ? cursorColor : color) : highlighted ? labels : grid;
            if (run && ink !== shade) {
                chunks.push(fg(ink)(run));
                run = '';
            }
            ink = shade;
            run += stroke || (highlighted ? '┆' : tick ? '─' : ' ');
        }
        if (run) chunks.push(fg(ink)(run));
        return new StyledText(chunks);
    });
    lines.push(timeAxis(from, to, cols));
    const entry = points[selected];
    const unit = sensor.metric === 'temperature' ? '°C' : '%';
    const label = entry?.mean == null ? '—' : `${val(entry.mean)} ${unit}`;
    return {
        lines,
        scaleLabels: scaleLabels.map((chunks) => new StyledText(chunks)),
        cols,
        rows,
        image: numbers.length
            ? () => raster(path, cols, rows, ticks, color, cursor ? path[selected] : undefined)
            : undefined,
        title: `${metric(sensor.metric)}  ${label}`,
        legend: cursor && entry ? `${time(entry.starts_at)}–${time(entry.ends_at)}` : `${(to - from) / 3600000} h`,
        at(cell: number, row: number) {
            const col = cell - axis;
            if (col < 0 || col >= cols || row < 0 || row >= height) return;
            const hits = targets[col]!;
            const index = hits.length
                ? hits.reduce((best, p) => (Math.abs(p.y - row) < Math.abs(best.y - row) ? p : best)).index
                : Math.floor(((col + 0.5) * points.length) / cols);
            if (path[index]) return String(from + index * interval);
        },
    };
}
