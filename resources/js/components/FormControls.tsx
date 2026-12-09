import { useId, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode } from 'react';

type ControlAttributes = { id: string; 'aria-invalid': boolean; 'aria-describedby': string | undefined };
type FieldProps = {
    id?: string;
    label: string;
    help?: string;
    error?: string;
    optional?: boolean;
    children: (attributes: ControlAttributes) => ReactNode;
};

export function FormField({ id: suppliedId, label, help, error, optional, children }: FieldProps) {
    const generatedId = useId();
    const id = suppliedId ?? generatedId;
    const describedBy = [help && `${id}-help`, error && `${id}-error`].filter(Boolean).join(' ');
    return (
        <div className="vbg-field">
            <label className="vbg-label" htmlFor={id}>
                {label}
                {optional && <span className="vbg-meta"> · Opcional</span>}
            </label>
            {children({ id, 'aria-invalid': Boolean(error), 'aria-describedby': describedBy || undefined })}
            {help && (
                <p id={`${id}-help`} className="vbg-helper">
                    {help}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="vbg-error">
                    {error}
                </p>
            )}
        </div>
    );
}

export function InputField({
    label,
    help,
    error,
    id,
    ...input
}: InputHTMLAttributes<HTMLInputElement> & { label: string; help?: string; error?: string }) {
    return (
        <FormField id={id} label={label} help={help} error={error} optional={!input.required}>
            {(attributes) => <input {...input} {...attributes} />}
        </FormField>
    );
}

export function SubmitButton({
    processing,
    pendingLabel = 'Procesando…',
    children,
    disabled,
    ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { processing: boolean; pendingLabel?: string }) {
    return (
        <button className="vbg-button" type="submit" disabled={processing || disabled} {...props}>
            {processing ? pendingLabel : children}
        </button>
    );
}

export function ValidationErrors({ errors }: { errors: Record<string, string> }) {
    if (Object.keys(errors).length === 0) return null;
    return (
        <div className="vbg-error" role="alert">
            <p>No se ha completado la operación. Revisa los campos indicados.</p>
            <ul>
                {Object.entries(errors).map(([field, error]) => (
                    <li key={field}>{error}</li>
                ))}
            </ul>
        </div>
    );
}
