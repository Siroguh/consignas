import { BoxRenderable, InputRenderable, TextRenderable, type CliRenderer } from '@opentui/core';
import { tabs } from './views';

const bg = '#10161e',
    panel = '#182331',
    text = '#dce6ee',
    muted = '#96a9bc',
    accent = '#65d8c8',
    active = '#183e45',
    amber = '#f4bf72',
    red = '#ff9086';
export type Item = { text: string; warn?: boolean };
export type Frame = {
    tab: number;
    title: string;
    items: Item[];
    selected: number;
    offset: number;
    detail?: string[];
    detailFocus?: boolean;
    detailOffset?: number;
    hint: string;
    message: string;
    error?: boolean;
    status: string;
    prompt?: string;
};

function clean(s: string) {
    return s.replace(/[\u0000-\u001f\u007f-\u009f]/g, ' ');
}
function clip(s: string, n: number) {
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
export function wrap(lines: string[], width: number) {
    const output: string[] = [];
    for (const line of lines.flatMap((s) => s.split('\n'))) {
        let part = '',
            length = 0;
        for (const c of clean(line)) {
            const cells = Bun.stringWidth(c);
            if (length + cells > width) {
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

function label(renderer: CliRenderer, parent: BoxRenderable, fg: string, background = bg) {
    const view = new TextRenderable(renderer, {
        height: 1,
        width: '100%',
        flexShrink: 0,
        fg,
        bg: background,
        wrapMode: 'none',
        selectable: false,
    });
    parent.add(view);
    return view;
}

class Pane {
    readonly box: BoxRenderable;
    private lines: TextRenderable[] = [];
    constructor(
        private renderer: CliRenderer,
        parent: BoxRenderable,
    ) {
        this.box = new BoxRenderable(renderer, {
            height: '100%',
            border: true,
            borderStyle: 'rounded',
            borderColor: panel,
            flexDirection: 'column',
            overflow: 'hidden',
        });
        parent.add(this.box);
    }
    show(width: number, height: number, items: Item[], selected: number, offset: number, focused: boolean) {
        this.box.width = width;
        this.box.borderColor = focused ? '#497982' : '#314355';
        while (this.lines.length < height) this.lines.push(label(this.renderer, this.box, text));
        for (const [index, row] of this.lines.entries()) {
            row.visible = index < height;
            if (!row.visible) continue;
            const item = items[index + offset];
            const chosen = selected === index + offset && !!item;
            row.fg = chosen ? accent : item?.warn ? amber : text;
            row.bg = chosen ? active : bg;
            row.content = item ? (chosen ? '▸ ' : '  ') + clip(item.text, width - 5) : '';
        }
    }
}

export class Terminal {
    private heading: TextRenderable;
    private title: TextRenderable;
    private left: Pane;
    private right: Pane;
    private notice: TextRenderable;
    private footer: TextRenderable;
    private field: BoxRenderable;
    private fieldLabel: TextRenderable;
    readonly input: InputRenderable;

    constructor(readonly renderer: CliRenderer) {
        const root = new BoxRenderable(renderer, {
            width: '100%',
            height: '100%',
            backgroundColor: bg,
            flexDirection: 'column',
        });
        renderer.root.add(root);
        this.heading = label(renderer, root, accent, panel);
        this.title = label(renderer, root, text);
        const body = new BoxRenderable(renderer, { width: '100%', flexGrow: 1, flexDirection: 'row', minHeight: 0 });
        root.add(body);
        this.left = new Pane(renderer, body);
        this.right = new Pane(renderer, body);
        this.field = new BoxRenderable(renderer, {
            height: 1,
            flexDirection: 'row',
            backgroundColor: panel,
            visible: false,
        });
        root.add(this.field);
        this.fieldLabel = label(renderer, this.field, accent, panel);
        this.input = new InputRenderable(renderer, {
            flexGrow: 1,
            focusedTextColor: text,
            focusedBackgroundColor: active,
            cursorColor: accent,
        });
        this.field.add(this.input);
        this.notice = label(renderer, root, muted);
        this.footer = label(renderer, root, muted, panel);
    }
    get width() {
        return this.renderer.width;
    }
    get height() {
        return Math.max(1, this.renderer.height - 6 - (this.field.visible ? 1 : 0));
    }
    get wide() {
        return this.width >= 112;
    }
    get listWidth() {
        return Math.max(56, Math.floor(this.width * 0.55));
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
    render(f: Frame) {
        const width = this.width;
        const nav = tabs.map((name, i) => (f.tab === i ? `[${i + 1} ${name}]` : ` ${i + 1} ${name} `)).join(' ');
        const brand = ` CONSIGNAS   ${nav}`;
        this.heading.content = clip(
            brand + ' '.repeat(Math.max(1, width - Bun.stringWidth(brand + f.status) - 2)) + f.status,
            width,
        );
        const count = f.selected >= 0 && f.items.length ? `${f.selected + 1}/${f.items.length}` : '';
        const title = clip(f.title, width - count.length - 5);
        this.title.content = `  ${title}${' '.repeat(Math.max(1, width - Bun.stringWidth(title) - count.length - 4))}${count}`;
        const split = this.wide && !!f.detail?.length;
        this.right.box.visible = split;
        this.left.show(split ? this.listWidth : width, this.height, f.items, f.selected, f.offset, !f.detailFocus);
        if (split) {
            const w = width - this.listWidth;
            const lines = wrap(f.detail!, w - 5).map((text) => ({ text }));
            this.right.show(
                w,
                this.height,
                lines,
                -1,
                Math.min(f.detailOffset ?? 0, Math.max(0, lines.length - this.height)),
                !!f.detailFocus,
            );
        }
        if (f.prompt) {
            const name = clip('  ' + f.prompt + '   ', Math.floor(width / 2));
            this.fieldLabel.width = Bun.stringWidth(name);
            this.fieldLabel.content = name;
        }
        this.notice.fg = f.error ? red : muted;
        this.notice.content = '  ' + clip(f.message, width - 3);
        this.footer.content = '  ' + clip(f.hint, width - 3);
    }
}
