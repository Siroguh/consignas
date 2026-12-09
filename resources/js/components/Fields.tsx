import { useId, useState } from 'react';

export type Field = {
    name: string;
    label: string;
    kind: string;
    required: boolean;
    value: unknown;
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
type Props = { fields: Field[]; errors: Record<string, string>; prefix?: string };

export default function Fields({ fields, errors, prefix = '' }: Props) {
    return (
        <>
            {fields.map((field) => (
                <Input
                    key={field.name}
                    field={field}
                    errors={errors}
                    name={prefix ? `${prefix}[${field.name}]` : field.name}
                />
            ))}
        </>
    );
}

function Input({ field, errors, name }: { field: Field; errors: Record<string, string>; name: string }) {
    const id = useId();
    const errorKey = name.replaceAll('[', '.').replaceAll(']', '');
    const error = errors[errorKey];
    if (field.kind === 'hidden') return <input type="hidden" name={name} value={String(field.value ?? '')} />;
    if (field.kind === 'list') return <Rows field={field} errors={errors} name={name} />;
    if (field.kind === 'object') return <ObjectFields field={field} name={name} errors={errors} />;
    const common = {
        id,
        name,
        required: field.required,
        min: field.constraints.min ?? undefined,
        max: field.constraints.max ?? undefined,
        step: field.constraints.step ?? undefined,
        minLength: field.constraints.min_length ?? undefined,
        maxLength: field.constraints.max_length ?? undefined,
        pattern: field.constraints.pattern ?? undefined,
        defaultValue: field.value === null ? '' : String(field.value),
        'aria-invalid': Boolean(error),
        'aria-describedby': `${id}-help ${id}-error`,
    };
    return (
        <div className="vbg-field">
            <label className="vbg-label" htmlFor={id}>
                {field.label}
                {!field.required && <span className="vbg-meta"> · Opcional</span>}
            </label>
            {field.kind === 'textarea' ? (
                <textarea {...common} rows={3} />
            ) : field.kind === 'select' || field.kind === 'lookup' ? (
                <select {...common}>
                    <option value="">{field.required ? 'Seleccionar…' : 'Sin selección'}</option>
                    {field.options.map((option) => (
                        <option key={option.value} value={option.value}>
                            {option.label}
                        </option>
                    ))}
                </select>
            ) : (
                <input
                    {...common}
                    type={field.kind === 'decimal' ? 'number' : field.kind}
                    inputMode={field.kind === 'decimal' ? 'decimal' : undefined}
                />
            )}
            <p id={`${id}-help`} className="vbg-helper">
                {field.help}
            </p>
            <p id={`${id}-error`} className="vbg-error">
                {error}
            </p>
        </div>
    );
}

function Rows({ field, errors, name }: { field: Field; errors: Record<string, string>; name: string }) {
    const [rows, setRows] = useState<{ key: number; fields: Field[] }[]>(
        field.rows.length
            ? field.rows.map((fields, key) => ({ key, fields }))
            : field.required
              ? [{ key: 0, fields: field.children }]
              : [],
    );
    const [nextKey, setNextKey] = useState(Math.max(field.rows.length, 1));
    const errorKey = name.replaceAll('[', '.').replaceAll(']', '');
    return (
        <fieldset className="vbg-custom-fieldset">
            <legend className="vbg-heading-20">{field.label}</legend>
            {field.help && <p className="vbg-helper">{field.help}</p>}
            {errors[errorKey] && <p className="vbg-error">{errors[errorKey]}</p>}
            {rows.map((row, index) => (
                <div className="vbg-custom-repeat" key={row.key}>
                    <div className="vbg-custom-row-heading">
                        <h3 className="vbg-heading-16">
                            {field.label} · {index + 1}
                        </h3>
                        <button
                            type="button"
                            className="vbg-custom-text-button"
                            disabled={field.required && rows.length === 1}
                            onClick={() => setRows(rows.filter((item) => item.key !== row.key))}
                        >
                            Quitar fila {index + 1}
                        </button>
                    </div>
                    <div className="vbg-custom-fields">
                        <Fields fields={row.fields} prefix={`${name}[${index}]`} errors={errors} />
                    </div>
                </div>
            ))}
            <button
                type="button"
                className="vbg-button"
                disabled={field.constraints.max_items !== null && rows.length >= field.constraints.max_items}
                onClick={() => {
                    setRows([...rows, { key: nextKey, fields: field.children }]);
                    setNextKey(nextKey + 1);
                }}
            >
                Añadir fila
            </button>
        </fieldset>
    );
}

function ObjectFields({ field, name, errors }: { field: Field; name: string; errors: Record<string, string> }) {
    const [enabled, setEnabled] = useState(field.required || field.value !== null);
    const errorKey = name.replaceAll('[', '.').replaceAll(']', '');
    return (
        <fieldset className="vbg-custom-fieldset">
            <legend className="vbg-heading-20">{field.label}</legend>
            {field.help && <p className="vbg-helper">{field.help}</p>}
            {errors[errorKey] && <p className="vbg-error">{errors[errorKey]}</p>}
            {!field.required && (
                <label>
                    <input type="checkbox" checked={enabled} onChange={(event) => setEnabled(event.target.checked)} />{' '}
                    Especificar {field.label.toLowerCase()}
                </label>
            )}
            {enabled && (
                <div className="vbg-custom-fields">
                    <Fields fields={field.children} prefix={name} errors={errors} />
                </div>
            )}
        </fieldset>
    );
}
