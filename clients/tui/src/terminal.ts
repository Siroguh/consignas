import {
    BoxRenderable,
    ImageRenderable,
    InputRenderable,
    MouseButton,
    StyledText,
    TextRenderable,
    bg as background,
    bold,
    fg,
    t,
    underline,
    type CliRenderer,
    type Renderable,
} from '@opentui/core';
import { miniature, plot } from './chart';
import {
    tabs,
    type Column,
    type Cell,
    type Detail,
    type Row,
    type Sheet,
    type Series,
    type Stat,
    type Tile,
} from './views';

const bg = '#0c1624',
    panel = '#162638',
    stripe = '#101e2e',
    text = '#e1ecf5',
    muted = '#99b0c7',
    accent = '#63ead2',
    active = '#17424a',
    blue = '#80caff',
    amber = '#ffc577',
    lilac = '#c2abff',
    red = '#ff958c';
const colors = [accent, blue, lilac, amber];
const tones = { temperature: amber, humidity: blue, accent, danger: red, muted, lilac };
const ink = (tone: Detail['tone'], fallback = text) => (tone ? tones[tone] : fallback);
const icons = ['⌂', '▦', '◆', '!'];
export type Control = { key: string; label: string };
export type Item = Detail &
    Pick<Row, 'cells' | 'tiles' | 'spark'> & {
        id?: string;
        target?: unknown;
        option?: number;
        tileWidth?: number;
        plotOffset?: number;
    };
export type Pointer =
    | { kind: 'stat'; index: number }
    | { kind: 'key'; key: string }
    | { kind: 'row'; side: boolean; index: number; open: boolean; tile?: string; option?: number }
    | { kind: 'wheel'; side: boolean; delta: number }
    | { kind: 'chart'; series: Series; id?: string }
    | { kind: 'detail' };
type List = { items: Item[]; selected: number; offset: number };
export type Frame = List & {
    tab: number;
    title: string;
    status: string;
    message: string;
    error?: boolean;
    prompt?: string;
    controls: Control[];
    actions: Control[];
    dialog?: boolean;
    stats?: Stat[];
    side?: List;
    sideFocus?: boolean;
    detail?: Detail[];
    detailTitle?: string;
    detailFocus?: boolean;
    detailOffset?: number;
    charts?: Series[];
    history?: boolean;
    cursor?: string;
};
function clean(s: string) {
    return s.replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ');
}
function clip(s: string, n: number) {
    if (n <= 0) return '';
    const safe = clean(s);
    if (Bun.stringWidth(safe) <= n) return safe;
    let out = '',
        length = 0;
    for (const c of safe) {
        length += Bun.stringWidth(c);
        if (length >= n) break;
        out += c;
    }
    return out + '…';
}

function meter(ratio: number, size: number, color: string) {
    const scale = Math.min(size * 8, Math.max(ratio > 0 ? 1 : 0, Math.round((ratio || 0) * size * 8)));
    const bar = '█'.repeat(Math.floor(scale / 8)) + ' ▏▎▍▌▋▊▉'[scale % 8]!.trim();
    return [fg(color)(bar), fg('#30465c')('─'.repeat(size - bar.length))];
}
function grid(columns: Column[], space: number) {
    const visible = columns.map((c, index) => ({ ...c, index }));
    const needed = () => visible.reduce((n, c) => n + (c.width ?? 14) + 2, -2);
    while (needed() > space && visible.length > 1) {
        const index = visible.findLastIndex((c) => c.optional);
        visible.splice(index < 0 ? visible.length - 1 : index, 1);
    }
    const extra = space - needed();
    const flex = Math.max(
        0,
        visible.findIndex((c) => !c.width),
    );
    return visible.map((c, i) => ({ ...c, width: Math.max(1, (c.width ?? 14) + (i === flex ? extra : 0)) }));
}
function tableLine(columns: ReturnType<typeof grid>, chosen: boolean, cells?: Cell[], actionable = false) {
    const chunks = [fg(chosen ? accent : '#5b93ab')(chosen ? '▌ ' : actionable ? '› ' : '  ')];
    for (const c of columns) {
        const entry = cells?.[c.index];
        const color = ink(entry?.tone, cells ? (chosen ? accent : text) : blue);
        const value = clip(entry?.value ?? c.title.toUpperCase(), c.width);
        const pad = c.width - Bun.stringWidth(value);
        if (entry?.ratio !== undefined && pad >= 4) chunks.push(...meter(entry.ratio, pad - 1, color), fg(muted)(' '));
        chunks.push(fg(color)(!cells || chosen ? bold(value) : value));
        if (entry?.ratio === undefined || pad < 4) chunks.push(fg(muted)(' '.repeat(pad)));
        chunks.push(fg('#38536a')('  '));
    }
    return new StyledText(chunks);
}
function indicatorLine(item: Item, indicator: NonNullable<Item['indicator']>, width: number, chosen: boolean) {
    const color = item.warn ? amber : ink(item.tone, accent);
    const value = clip(indicator.value, width - 4);
    const room = Math.max(0, width - Bun.stringWidth(value) - 2);
    const size =
        indicator.ratio === undefined || room < 16
            ? 0
            : Math.max(0, room - Math.max(12, Math.min(Bun.stringWidth(item.text) + 1, Math.floor(room * 0.55))));
    const name = clip(item.text, room - size);
    const prefix = chosen ? fg(accent)('▌ ') : fg('#5b93ab')(item.target || item.option !== undefined ? '› ' : '  ');
    const space = Math.max(0, room - Bun.stringWidth(name));
    if (indicator.ratio === undefined || !size)
        return t`${prefix}${name} ${' '.repeat(space)} ${fg(item.tone || item.warn ? color : blue)(bold(value))}`;
    const [bar, track] = meter(indicator.ratio, size, color);
    return t`${prefix}${name}${' '.repeat(space - size)} ${bar!}${track!} ${bold(value)}`;
}

const tilePalette: Record<Tile['color'], [string, string]> = {
    normal: [accent, '#103d3c'],
    outside: [red, '#542c38'],
    unknown: [amber, '#483929'],
    idle: [muted, '#1b2c40'],
    scheduled: [blue, '#173857'],
    warning: [amber, '#483929'],
};
function tileLine(tiles: Tile[], size: number, selected?: string) {
    const chunks = [fg(muted)(' ')];
    for (const tile of tiles) {
        const [color, fill] = tilePalette[tile.color];
        const label = clip(tile.text, size - 1);
        const padding = Math.max(0, size - 1 - Bun.stringWidth(label));
        const s = ' '.repeat(Math.floor(padding / 2)) + label + ' '.repeat(Math.ceil(padding / 2));
        chunks.push(
            tile.id === selected ? background(accent)(fg(bg)(bold(s))) : background(fill)(fg(color)(s)),
            fg(muted)(' '),
        );
    }
    return new StyledText(chunks);
}
export function wrap(lines: string[], width: number) {
    const output: string[] = [];
    for (const line of lines.flatMap((s) => s.split('\n'))) {
        let part = '',
            length = 0;
        for (const c of clean(line)) {
            const cells = Bun.stringWidth(c);
            if (length + cells > Math.max(1, width)) {
                output.push(part);
                part = '';
                length = 0;
            }
            part += c;
            length += cells;
        }
        output.push(part);
    }
    return output;
}

function words(value: string, width: number) {
    return value.split('\n').flatMap((line) => {
        const parts: string[] = [];
        let current = '';
        for (const word of clean(line).split(/\s+/)) {
            if (current && Bun.stringWidth(current + ' ' + word) > width) {
                parts.push(current);
                current = '';
            }
            if (Bun.stringWidth(word) > width) {
                const pieces = wrap([word], width);
                current = pieces.pop()!;
                parts.push(...pieces);
            } else current = current ? current + ' ' + word : word;
        }
        return [...parts, current];
    });
}

export function expand<T extends Item>(items: T[], width: number): T[] {
    const space = Math.max(1, width - 5);
    const labelWidth = Math.min(
        18,
        Math.floor(space * 0.4),
        Math.max(12, ...items.map((i) => Bun.stringWidth(i.label ?? ''))),
    );
    return items.flatMap((item) => {
        if (item.tiles) {
            const min = Math.max(5, ...item.tiles.map((c) => Bun.stringWidth(c.text) + 1));
            const cols = Math.max(1, Math.min(item.tiles.length, Math.floor((width - 3) / min)));
            const tileWidth = Math.max(2, Math.floor((width - 3) / cols));
            const rows: T[] = [];
            for (let i = 0; i < item.tiles.length; i += cols) {
                const tiles = item.tiles.slice(i, i + cols);
                const first = tiles.find((t) => t.target);
                rows.push({ ...item, id: first?.id ?? tiles[0]!.id, target: first?.target, tiles, tileWidth });
            }
            return rows;
        }
        if (item.spark) {
            return [
                item,
                ...miniature(item.spark, space).map((text, index) => ({
                    ...item,
                    text,
                    indicator: undefined,
                    spark: undefined,
                    target: undefined,
                    plotOffset: index + 1,
                })),
            ];
        }
        if (item.indicator) return [item];
        if (item.section || ((item.target || item.option !== undefined) && item.label === undefined)) return [item];
        if (item.label === undefined)
            return (item.text.includes('  ') ? wrap([item.text], space) : words(item.text, space)).map((text) => ({
                ...item,
                text,
            }));
        if (item.target || item.option !== undefined)
            return space < 20
                ? [{ ...item, label: undefined, text: item.label + ' ' + item.text }]
                : [
                      {
                          ...item,
                          label: clip(item.label, labelWidth).padEnd(labelWidth),
                          text: clip(item.text, space - labelWidth - 3),
                      },
                  ];
        if (space < 20)
            return wrap([item.label + '  ' + item.text], space).map((text) => ({ ...item, text, label: undefined }));
        const labels = words(item.label, labelWidth);
        const values = words(item.text, space - labelWidth - 3);
        return Array.from({ length: Math.max(labels.length, values.length) }, (_, i) => {
            const label = labels[i] ?? '';
            return {
                ...item,
                label: label + ' '.repeat(Math.max(0, labelWidth - Bun.stringWidth(label))),
                text: values[i] ?? '',
            };
        });
    });
}
function box(renderer: CliRenderer, parent: Renderable, options: ConstructorParameters<typeof BoxRenderable>[1]) {
    const node = new BoxRenderable(renderer, { flexShrink: 0, overflow: 'hidden', ...options });
    parent.add(node);
    return node;
}
function label(renderer: CliRenderer, parent: Renderable, color = text, background = bg) {
    const node = new TextRenderable(renderer, {
        height: 1,
        width: '100%',
        flexShrink: 0,
        fg: color,
        bg: background,
        wrapMode: 'none',
        selectable: false,
    });
    parent.add(node);
    return node;
}
function clickable(node: Renderable, run: ((x: number, y: number) => void) | undefined) {
    node.onMouseDown = run
        ? (event) => {
              if (event.button !== MouseButton.LEFT) return;
              event.preventDefault();
              event.stopPropagation();
              run(event.x - node.x, event.y - node.y);
          }
        : undefined;
}

class Bar {
    private buttons: TextRenderable[] = [];
    readonly box: BoxRenderable;
    constructor(
        private ui: Terminal,
        parent: BoxRenderable,
        private background = panel,
    ) {
        this.box = box(ui.renderer, parent, {
            width: '100%',
            height: 1,
            flexDirection: 'row',
            backgroundColor: background,
        });
    }
    show(controls: Control[], width: number, tab?: number, disabled = false) {
        let used = 0;
        const aliases: Record<string, string> = {
            return: '↵',
            escape: 'Esc',
            'ctrl+p': '^P',
            'shift+tab': '⇧Tab',
            tab: 'Tab',
            pageup: 'RePág',
            pagedown: 'AvPág',
            f1: 'F1',
        };
        const keys = controls.map((c) => aliases[c.key] ?? c.key);
        const sizes = controls.map((c, i) => Bun.stringWidth(`${keys[i]} ${c.label}`) + 2);
        const minimum = keys.map((key) => Bun.stringWidth(key) + 4);
        let overflow = sizes.reduce((a, b) => a + b, 0) - width;
        while (overflow > 0) {
            let widest = -1;
            for (const [i, n] of sizes.entries()) if (n > minimum[i]! && (widest < 0 || n > sizes[widest]!)) widest = i;
            if (widest < 0) break;
            sizes[widest] = sizes[widest]! - 1;
            overflow--;
        }
        for (const [i, c] of controls.entries()) {
            const color = tab === undefined ? accent : colors[i]!;
            const chosen = tab === i;
            const button = (this.buttons[i] ??= label(this.ui.renderer, this.box, muted));
            const key = keys[i]!;
            const size = sizes[i]!;
            const title = clip(c.label, size - Bun.stringWidth(key) - 3);
            if (size > width && i > 0) break;
            button.visible = true;
            button.width = Math.min(width, size);
            button.content = t` ${fg(color)(bold(key))} ${chosen ? underline(bold(title)) : title} `;
            button.fg = chosen ? text : muted;
            const fill = chosen ? '#274057' : this.background;
            button.bg = fill;
            button.onMouseOver = () => {
                if (!disabled) button.bg = active;
            };
            button.onMouseOut = () => {
                button.bg = fill;
            };
            clickable(button, disabled ? undefined : () => this.ui.pointer({ kind: 'key', key: c.key }));
            width -= size;
            used++;
        }
        for (const b of this.buttons.slice(used)) b.visible = false;
    }
}

class Pane {
    readonly box: BoxRenderable;
    private lines: TextRenderable[] = [];
    private image?: ImageRenderable;
    constructor(
        private ui: Terminal,
        parent: BoxRenderable,
        private side = false,
    ) {
        this.box = box(ui.renderer, parent, {
            border: true,
            borderStyle: 'rounded',
            flexDirection: 'column',
            bottomTitleAlignment: 'right',
        });
        this.box.onMouseScroll = (e) => {
            const dir = e.scroll?.direction;
            if (dir === 'up' || dir === 'down') ui.pointer({ kind: 'wheel', side, delta: dir === 'up' ? -1 : 1 });
        };
    }
    private prepare(width: number, height: number, title: string, color: string, foot: string) {
        this.box.width = width;
        this.box.height = height + 2;
        this.box.title = ` ${clip(title, width - 6)} `;
        this.box.titleColor = color;
        this.box.borderColor = color;
        this.box.bottomTitle = foot ? ` ${clip(foot, width - 6)} ` : '';
        while (this.lines.length < height) this.lines.push(label(this.ui.renderer, this.box));
        for (const [i, row] of this.lines.entries()) row.visible = i < height;
        return this.lines.slice(0, height);
    }
    show(
        width: number,
        height: number,
        title: string,
        list: List,
        focused: boolean,
        columns?: Column[],
        detail = false,
    ) {
        const { items, selected, offset } = list;
        const count = items.filter((i) => i.target || i.option !== undefined).length;
        const position =
            selected < 0 ? 0 : items.slice(0, selected + 1).filter((i) => i.target || i.option !== undefined).length;
        const foot = [
            offset > 0 ? '↑' : '',
            count ? `${position || '–'} / ${count}` : '',
            offset + height < items.length ? '↓' : '',
        ]
            .filter(Boolean)
            .join(' ');
        const labels = this.prepare(
            width,
            height + Number(!!columns),
            title.toUpperCase(),
            focused ? accent : '#56738f',
            foot,
        );
        const layout = columns && grid(columns, width - 5);
        if (layout) {
            const heading = labels.shift()!;
            heading.content = tableLine(layout, false);
            heading.fg = blue;
            heading.bg = panel;
            clickable(heading, undefined);
            heading.onMouseOver = heading.onMouseOut = undefined;
        }
        for (const [i, node] of labels.entries()) {
            const index = i + offset,
                item = items[index];
            const actionable = !!item?.target || item?.option !== undefined || !!item?.plotOffset;
            const chosen = index === selected && actionable;
            const fill = chosen
                ? active
                : item?.section
                  ? panel
                  : (actionable || item?.label !== undefined) && index % 2
                    ? stripe
                    : bg;
            node.bg = fill;
            node.fg = item?.warn
                ? amber
                : chosen
                  ? accent
                  : item?.section
                    ? lilac
                    : actionable || detail
                      ? text
                      : muted;
            if (item?.tone && !item.warn && !chosen) node.fg = ink(item.tone);
            const s = clip(item?.text ?? '', width - 5);
            if (layout && item?.cells) node.content = tableLine(layout, chosen, item.cells, actionable);
            else if (item?.tiles) node.content = tileLine(item.tiles, item.tileWidth!, chosen ? item.id : undefined);
            else if (item?.plotOffset)
                node.content = t`  ${fg(item.tone === 'humidity' ? blue : item.tone === 'temperature' ? amber : accent)(s)}`;
            else if (item?.section)
                node.content = t` ${bold(s.toUpperCase())} ${fg('#39516b')('─'.repeat(Math.max(0, width - 5 - Bun.stringWidth(s))))}`;
            else if (item?.indicator) node.content = indicatorLine(item, item.indicator, width - 5, chosen);
            else if (item?.label !== undefined) {
                const color = item.warn ? amber : ink(item.tone);
                const prefix = chosen ? fg(accent)('▌ ') : actionable ? fg('#5b93ab')('› ') : '  ';
                node.content = t`${prefix}${fg(chosen ? accent : muted)(item.label)} ${fg('#45617a')('│')} ${fg(color)(bold(s))}`;
            } else if (chosen) node.content = t`▌ ${bold(s)}`;
            else node.content = t`${actionable ? fg('#5b93ab')('› ') : '  '}${s}`;
            node.onMouseOver = actionable
                ? () => {
                      node.bg = '#233c54';
                  }
                : undefined;
            node.onMouseOut = actionable
                ? () => {
                      node.bg = fill;
                  }
                : undefined;
            clickable(
                node,
                actionable
                    ? (x) => {
                          const size = item.tileWidth ?? 1;
                          const tile = item.tiles?.[Math.floor((x - 1) / size)];
                          if (item.tiles && (!tile?.target || (x - 1) % size === size - 1)) return;
                          this.ui.pointer({
                              kind: 'row',
                              side: this.side,
                              index: index - (item.plotOffset ?? 0),
                              option: item.option,
                              tile: tile?.id,
                              open: !!tile || !!item.plotOffset || x < 2 || chosen,
                          });
                      }
                    : undefined,
            );
        }
        clickable(this.box, detail ? () => this.ui.pointer({ kind: 'detail' }) : undefined);
    }
    chart(series: Series, width: number, height: number, history: boolean, cursor?: string) {
        const color = series.sensor.metric === 'temperature' ? amber : blue;
        const chart = plot(series, width - 2, height - 2, color, history ? cursor : undefined);
        const labels = this.prepare(width, height - 2, chart.title, color, chart.legend);
        for (const [i, node] of labels.entries()) {
            node.fg = muted;
            node.content = chart.lines[i] ?? '';
        }
        if (!this.image) {
            this.image = new ImageRenderable(this.ui.renderer, {
                position: 'absolute',
                top: 0,
                right: 0,
                zIndex: 1,
                fit: 'fill',
                visible: false,
            });
            this.box.add(this.image);
        }
        const image = this.image;
        image.visible = false;
        if (chart.image && image.effectiveProtocol !== 'blocks') {
            image.width = chart.cols;
            image.height = chart.rows;
            image.onLoad = () => {
                chart.scaleLabels.forEach((value, i) => {
                    labels[i]!.content = value;
                });
                image.visible = true;
            };
            const source = chart.image();
            try {
                image.source = source;
            } finally {
                source.dispose();
            }
        } else image.source = undefined;
        clickable(this.box, (x, y) => this.ui.pointer({ kind: 'chart', series, id: chart.at(x - 1, y - 1) }));
    }
}

export class Terminal {
    private backdrop: BoxRenderable;
    private popup: BoxRenderable;
    private guide: Pane;
    private guideBar: Bar;
    private guideLines: Item[] = [];
    private guideOffset = 0;
    private restoreInput = false;
    private nav: Bar;
    private actions: Bar;
    private footer: Bar;
    private brand: TextRenderable;
    private status: TextRenderable;
    private notice: TextRenderable;
    private stats: BoxRenderable;
    private cards: { box: BoxRenderable; value: TextRenderable }[] = [];
    private body: BoxRenderable;
    private left: Pane;
    private right: Pane;
    private graphs: BoxRenderable;
    private plots: Pane[] = [];
    private field: BoxRenderable;
    private fieldLabel: TextRenderable;
    readonly input: InputRenderable;
    pointer: (event: Pointer) => void = () => {};
    constructor(readonly renderer: CliRenderer) {
        const root = box(renderer, renderer.root, {
            width: '100%',
            height: '100%',
            backgroundColor: bg,
            flexDirection: 'column',
        });
        const heading = box(renderer, root, { height: 1, flexDirection: 'row', backgroundColor: panel });
        this.brand = label(renderer, heading, accent, panel);
        this.nav = new Bar(this, heading);
        this.status = label(renderer, heading, muted, panel);
        this.stats = box(renderer, root, { height: 3, flexDirection: 'row' });
        for (const [i, color] of colors.entries()) {
            const card = box(renderer, this.stats, {
                border: true,
                height: '100%',
                flexDirection: 'row',
                borderColor: color,
                titleColor: color,
                backgroundColor: stripe,
            });
            const value = label(renderer, card, text, stripe);
            this.cards.push({ box: card, value });
        }
        this.body = box(renderer, root, { flexGrow: 1, flexShrink: 1, minHeight: 0, flexDirection: 'row' });
        this.left = new Pane(this, this.body);
        this.right = new Pane(this, this.body, true);
        this.graphs = box(renderer, this.body, { flexDirection: 'column' });
        this.field = box(renderer, root, { height: 1, flexDirection: 'row', backgroundColor: panel, visible: false });
        this.fieldLabel = label(renderer, this.field, accent, panel);
        this.input = new InputRenderable(renderer, {
            flexGrow: 1,
            focusedTextColor: text,
            focusedBackgroundColor: active,
            cursorColor: accent,
        });
        this.field.add(this.input);
        this.notice = label(renderer, root, muted, stripe);
        this.actions = new Bar(this, root, stripe);
        this.footer = new Bar(this, root);
        this.backdrop = box(renderer, root, {
            position: 'absolute',
            top: 0,
            left: 0,
            width: '100%',
            height: '100%',
            zIndex: 20,
            visible: false,
            alignItems: 'center',
            justifyContent: 'center',
            backgroundColor: '#050b1599',
        });
        clickable(this.backdrop, () => this.pointer({ kind: 'key', key: 'escape' }));
        this.popup = box(renderer, this.backdrop, { flexDirection: 'column', backgroundColor: bg });
        clickable(this.popup, () => {});
        this.guide = new Pane(this, this.popup);
        this.guideBar = new Bar(this, this.popup);
    }
    get helping() {
        return this.guideLines.length > 0;
    }
    openHelp(lines: Item[]) {
        this.restoreInput = this.input.focused;
        if (this.restoreInput) this.input.blur();
        this.guideLines = lines;
        this.backdrop.visible = true;
        this.scrollHelp('home');
    }
    closeHelp() {
        this.backdrop.visible = false;
        this.guideLines = [];
        if (this.restoreInput) this.input.focus();
    }
    scrollHelp(key = '', delta = 0) {
        const width = Math.max(1, Math.min(78, this.width - (this.width > 40 ? 6 : 0)));
        const items = expand(this.guideLines, width);
        const height = Math.max(
            1,
            Math.min(32, items.length, this.renderer.height - (this.renderer.height > 12 ? 7 : 3)),
        );
        const max = Math.max(0, items.length - height);
        const step = key === 'pageup' ? -height : key === 'pagedown' ? height : delta;
        this.guideOffset =
            key === 'home' ? 0 : key === 'end' ? max : Math.max(0, Math.min(max, this.guideOffset + step));
        this.popup.width = width;
        this.popup.height = height + 3;
        this.guide.show(width, height, '⌨ Teclas de manejo', { items, selected: -1, offset: this.guideOffset }, true);
        this.guideBar.show(
            [
                { key: 'escape', label: 'Cerrar' },
                { key: 'pageup', label: 'Anterior' },
                { key: 'pagedown', label: 'Siguiente' },
            ],
            width,
        );
    }
    get width() {
        return this.renderer.width;
    }
    get wide() {
        return this.width >= 110;
    }
    layout(sheet?: Sheet, history = false) {
        const roomCharts = !!sheet?.charts?.length && !history;
        const side = this.width >= 80 && !!sheet?.side;
        const splitCharts = this.wide && roomCharts && this.renderer.height >= 12;
        const hasDetail =
            !sheet?.side &&
            !history &&
            !roomCharts &&
            !!(sheet?.detail?.length || sheet?.rows.some((r) => r.detail?.length));
        const detail = this.wide && hasDetail;
        const listWidth =
            side || detail || splitCharts ? Math.floor(this.width * (side ? 0.54 : detail ? 0.59 : 0.51)) : this.width;
        const stats = sheet?.stats?.length && this.renderer.height >= 17 && this.width >= 54 ? 3 : 0;
        const space = this.renderer.height - 5 - Number(this.field.visible) - stats;
        const topHeight =
            !splitCharts && sheet?.charts?.length && space >= 10 && this.width >= 34
                ? Math.min(history ? 26 : 16, Math.max(6, Math.floor(space * (history ? 0.64 : 0.55))))
                : 0;
        const columns = sheet?.side && !side ? undefined : sheet?.columns;
        const sideHeight = Math.max(1, space - topHeight);
        return {
            side,
            detail,
            hasDetail,
            detailWidth: detail ? this.width - listWidth : this.width,
            stats,
            splitCharts,
            topHeight,
            columns,
            listWidth,
            sideHeight,
            height: Math.max(1, sideHeight - Number(!!columns)),
        };
    }
    startInput(value: string, limit = 255) {
        this.field.visible = true;
        this.input.maxLength = limit;
        this.input.value = value;
        this.input.focus();
    }
    stopInput() {
        this.input.blur();
        this.field.visible = false;
    }
    render(f: Frame, layout: ReturnType<Terminal['layout']>) {
        const w = this.width,
            { stats, side, detail, splitCharts, topHeight, columns, listWidth, height, sideHeight } = layout;
        const brand = w >= 72 ? 13 : 0;
        this.brand.width = brand;
        this.brand.content = t` ${bold('CONSIGNAS')}  │`;
        const status = w >= 80 ? clip(f.status, w - brand - 55) : '';
        this.status.width = status ? Bun.stringWidth(status) + 1 : 0;
        this.status.content = status;
        const navWidth = Math.max(1, w - brand - (status ? Bun.stringWidth(status) + 1 : 0));
        this.nav.box.width = navWidth;
        this.nav.show(
            tabs.map((name, i) => ({
                key: String(i + 1),
                label: (w >= 76 ? icons[i] + ' ' : '') + (w >= 56 ? name.toUpperCase() : name.slice(0, 3)),
            })),
            navWidth,
            f.tab,
            !!f.dialog,
        );
        this.notice.visible = !!f.message;
        this.actions.box.visible = !f.message;
        this.notice.fg = f.error ? red : muted;
        this.notice.content = ' ' + clip(f.message, w - 2);
        this.stats.visible = stats > 0;
        if (stats && f.stats) {
            this.stats.height = stats;
            const size = Math.floor(w / f.stats.length);
            this.cards.forEach((card, i) => {
                const stat = f.stats![i];
                card.box.visible = !!stat;
                if (!stat) return;
                const width = i === f.stats!.length - 1 ? w - size * i : size;
                card.box.width = width;
                const title = width < 20 ? (stat.short ?? stat.label) : stat.label;
                const color = ink(stat.tone, colors[i]);
                const linked = stat.target || stat.jump || stat.tab !== undefined;
                card.box.borderColor = color;
                card.box.titleColor = color;
                clickable(card.box, linked ? () => this.pointer({ kind: 'stat', index: i }) : undefined);
                card.box.onMouseOver = linked
                    ? () => {
                          card.box.borderColor = text;
                      }
                    : undefined;
                card.box.onMouseOut = linked
                    ? () => {
                          card.box.borderColor = color;
                      }
                    : undefined;
                card.box.title = ` ${clip(title.toUpperCase(), width - 4)} `;
                card.box.bottomTitle = linked ? ` F${i + 5} ` : '';
                card.box.bottomTitleAlignment = 'right';
                const n = stat.delta;
                const delta = n === undefined ? '' : n === 0n ? '  =' : `  ${n > 0 ? '▲' : '▼'}${n > 0 ? n : -n}`;
                const suffix = Bun.stringWidth(stat.value + delta) <= width - 4 ? delta : '';
                card.value.content = t` ${fg(color)(bold(clip(stat.value, width - 4)))}${fg(!n ? muted : n > 0 ? accent : amber)(suffix)}`;
            });
        }
        this.body.flexDirection = topHeight ? 'column-reverse' : 'row';
        const fullDetail = layout.hasDetail && !detail && !!f.detailFocus;
        this.left.box.visible = !fullDetail;
        const showDetail = fullDetail || (detail && !!f.detail?.length);
        if (!fullDetail)
            this.left.show(
                detail && !showDetail ? w : listWidth,
                height,
                f.title,
                f,
                !f.sideFocus && !f.detailFocus,
                columns,
            );
        this.right.box.visible = side || showDetail;
        if (side && f.side) this.right.show(w - listWidth, sideHeight, '◉ SEGUIMIENTO', f.side, !!f.sideFocus);
        if (showDetail) {
            const lines = f.detail ?? [];
            this.right.show(
                layout.detailWidth,
                sideHeight,
                `▤ ${f.detailTitle ?? 'Detalle'}`,
                {
                    items: lines,
                    offset: Math.min(f.detailOffset ?? 0, Math.max(0, lines.length - sideHeight)),
                    selected: -1,
                },
                !!f.detailFocus,
                undefined,
                true,
            );
        }
        this.graphs.visible = splitCharts || topHeight > 0;
        if (this.graphs.visible && f.charts?.length) {
            const paired = !splitCharts && !f.history && w >= 76 && f.charts.length > 1;
            const chartWidth = splitCharts ? w - listWidth : w;
            const total = splitCharts ? sideHeight + 2 : topHeight;
            this.graphs.flexDirection = paired ? 'row' : 'column';
            this.graphs.width = chartWidth;
            this.graphs.height = total;
            const count = Math.min(f.charts.length, splitCharts ? Math.max(1, Math.floor(total / 7)) : paired ? 2 : 1);
            const selected = f.charts.findIndex((c) => 'sensor' + c.sensor.id === f.cursor);
            const start = Math.max(0, selected - count + 1);
            const size = Math.floor(total / count);
            for (let i = 0; i < count; i++) {
                const pane = (this.plots[i] ??= new Pane(this, this.graphs));
                pane.box.visible = true;
                pane.chart(
                    f.charts[start + i]!,
                    paired ? Math.floor((chartWidth + i) / 2) : chartWidth,
                    paired ? total : i === count - 1 ? total - i * size : size,
                    !!f.history,
                    f.cursor,
                );
            }
            for (const pane of this.plots.slice(count)) pane.box.visible = false;
        }
        if (f.prompt) {
            const name = clip('  ' + f.prompt + '   ', Math.floor(w / 2));
            this.fieldLabel.width = Bun.stringWidth(name);
            this.fieldLabel.content = name;
        }
        this.actions.show(f.actions, w);
        this.footer.show(f.controls, w);
        if (this.helping) this.scrollHelp();
    }
}
