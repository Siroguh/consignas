import type { Data, Json } from './client.ts';

export type Field = {
    name: string;
    label: string;
    kind: string;
    required: boolean;
    value: Json;
    help: string;
    options: { value: string; label: string }[];
    children: Field[];
    rows: Field[][];
    constraints: {
        min: string | null;
        max: string | null;
        step: string | null;
        min_length: number | null;
        max_length: number | null;
        pattern: string | null;
        max_items: number | null;
    };
};
export function element<K extends keyof HTMLElementTagNameMap>(
    tag: K,
    text?: string,
    className?: string,
): HTMLElementTagNameMap[K] {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
}
export function button(text: string, action: () => void | Promise<void>, className = ''): HTMLButtonElement {
    const node = element('button', text, className);
    node.type = 'button';
    node.addEventListener('click', () => {
        void action();
    });
    return node;
}

export function fields(container: HTMLElement, definitions: Field[], saved?: Data): () => Data {
    const reads = definitions.map((field) => [field.name, input(container, field, saved?.[field.name])] as const);
    return () => Object.fromEntries(reads.map(([name, read]) => [name, read()]));
}

function input(container: HTMLElement, field: Field, saved?: Json): () => Json {
    const value = saved === undefined ? field.value : saved;
    if (field.kind === 'hidden') return () => value;
    if (field.kind === 'object' || field.kind === 'list') {
        const box = element('fieldset');
        box.append(element('legend', field.label));
        if (field.help) box.append(element('p', field.help, 'muted'));
        container.append(box);
        if (field.kind === 'object') {
            const enabled = element('input');
            enabled.type = 'checkbox';
            enabled.checked = field.required || value !== null;
            const label = element('label');
            label.append(enabled, document.createTextNode(` Especificar ${field.label.toLowerCase()}`));
            if (!field.required) box.append(label);
            const body = element('fieldset');
            body.style.border = '0';
            body.disabled = !enabled.checked;
            body.hidden = !enabled.checked;
            box.append(body);
            const read = fields(
                body,
                field.children,
                value && typeof value === 'object' && !Array.isArray(value) ? value : undefined,
            );
            enabled.addEventListener('change', () => {
                body.disabled = !enabled.checked;
                body.hidden = !enabled.checked;
            });
            return () => (enabled.checked ? read() : null);
        }
        const rows: { node: HTMLElement; read: () => Data }[] = [];
        const list = element('div');
        box.append(list);
        const add = (defs: Field[], data?: Data) => {
            const node = element('div', undefined, 'row');
            const heading = element('h3', `${field.label}`);
            node.append(heading);
            const read = fields(node, defs, data);
            const row = { node, read };
            rows.push(row);
            node.append(
                button('Quitar fila', () => {
                    rows.splice(rows.indexOf(row), 1);
                    node.remove();
                    update();
                }),
            );
            list.append(node);
            update();
        };
        const addButton = button('Añadir fila', () => add(field.children));
        box.append(addButton);
        const update = () => {
            addButton.disabled = field.constraints.max_items !== null && rows.length >= field.constraints.max_items;
            rows.forEach((row) => {
                const remove = row.node.lastElementChild as HTMLButtonElement;
                if (remove?.tagName === 'BUTTON') remove.disabled = field.required && rows.length <= 1;
            });
        };
        if (Array.isArray(saved)) saved.forEach((row) => add(field.children, row as Data));
        else if (field.rows.length) field.rows.forEach((row) => add(row));
        else if (field.required) add(field.children);
        return () => rows.map((row) => row.read());
    }
    const label = element('label', undefined, 'field');
    label.append(element('span', field.label + (field.required ? '' : ' (opcional)')));
    let control: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
    if (field.kind === 'select' || (field.kind === 'lookup' && field.options.length)) {
        const select = element('select');
        select.append(new Option('Seleccionar…', ''));
        for (const option of field.options) select.append(new Option(option.label, option.value));
        control = select;
    } else if (field.kind === 'textarea') control = element('textarea');
    else {
        control = element('input');
        control.type = ['decimal', 'lookup'].includes(field.kind) ? 'number' : field.kind;
        if (field.kind === 'decimal') control.inputMode = 'decimal';
        const constraints = field.constraints;
        for (const [key, val] of Object.entries({
            min: constraints.min,
            max: constraints.max,
            step: constraints.step,
            minlength: constraints.min_length,
            maxlength: constraints.max_length,
            pattern: constraints.pattern,
        })) {
            if (val !== null) control.setAttribute(key, String(val));
        }
    }
    if (control instanceof HTMLTextAreaElement && field.constraints.max_length !== null)
        control.maxLength = field.constraints.max_length;
    control.required = field.required;
    control.value = value === null ? '' : String(value);
    label.append(control);
    if (field.help) label.append(element('small', field.help));
    container.append(label);
    return () => (control.value === '' ? null : control.value);
}
