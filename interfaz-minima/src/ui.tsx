import type { ReactNode, ButtonHTMLAttributes } from 'react';
import { SegmentedControl, SegmentedControlItem } from '@ui-sdk/react/segmented-control';
import { Check, ChevronDown, X } from 'lucide-react';

export function Segments({
    label,
    value,
    onChange,
    options,
    navigation = false,
}: {
    label: string;
    value: string;
    onChange: (value: string) => void;
    options: { value: string; label: ReactNode }[];
    navigation?: boolean;
}) {
    return (
        <SegmentedControl
            aria-label={label}
            value={value}
            onValueChange={(next) => next && onChange(next)}
            className={
                navigation
                    ? 'flex items-stretch gap-4 sm:gap-6'
                    : 'inline-flex rounded-lg bg-zinc-100 p-0.5 ring-1 ring-inset ring-zinc-200'
            }
        >
            {options.map((option) => (
                <SegmentedControlItem
                    key={option.value}
                    value={option.value}
                    className={
                        navigation
                            ? 'flex h-11 items-center gap-1.5 border-b-2 border-transparent px-1 text-[13px] font-medium text-zinc-500 hover:text-black data-checked:border-zinc-950 data-checked:text-zinc-950 sm:h-14'
                            : 'rounded-md px-3 py-1 text-xs font-medium text-zinc-500 hover:text-black data-checked:bg-white data-checked:text-zinc-950 data-checked:shadow-sm'
                    }
                >
                    {option.label}
                </SegmentedControlItem>
            ))}
        </SegmentedControl>
    );
}

const buttons = {
    primary: 'border-zinc-950 bg-zinc-950 text-white shadow-xs hover:bg-zinc-800',
    secondary: 'border-zinc-200 bg-white text-zinc-800 shadow-xs hover:bg-zinc-50',
    text: 'border-transparent text-zinc-600 hover:bg-zinc-100 hover:text-zinc-950',
};

export function Button({
    children,
    variant = 'primary',
    className = '',
    ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: 'primary' | 'secondary' | 'text' }) {
    return (
        <button
            type="button"
            className={`inline-flex shrink-0 items-center justify-center gap-1.5 rounded-md border px-3 py-1.5 text-[13px] font-medium transition-colors ${buttons[variant]} ${className}`}
            {...props}
        >
            {children}
        </button>
    );
}
export const control =
    'h-9 w-full min-w-0 rounded-md border border-zinc-200 bg-white px-2.5 text-[13px] font-normal text-zinc-900 shadow-xs transition-colors hover:border-zinc-300 focus:border-blue-500';

export function Field({
    label,
    children,
    className = '',
    hint,
}: {
    label: string;
    children: ReactNode;
    className?: string;
    hint?: string;
}) {
    return (
        <label className={`flex min-w-0 flex-col gap-1.5 ${className}`}>
            <span className="text-xs font-medium text-zinc-600">{label}</span>
            {children}
            {hint && <span className="text-xs text-zinc-500">{hint}</span>}
        </label>
    );
}
export function Select({
    label,
    value,
    onChange,
    options,
    className = '',
}: {
    label: string;
    value: string;
    onChange: (value: string) => void;
    options: { value: string; label: string }[];
    className?: string;
}) {
    return (
        <div className={`relative min-w-0 ${className}`}>
            <select
                className={`${control} appearance-none pr-8!`}
                aria-label={label}
                value={value}
                onChange={(event) => onChange(event.target.value)}
            >
                {options.map((option) => (
                    <option key={option.value} value={option.value}>
                        {option.label}
                    </option>
                ))}
            </select>
            <ChevronDown
                className="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 text-zinc-500"
                size={14}
                aria-hidden="true"
            />
        </div>
    );
}
const tones = {
    green: 'bg-emerald-50 text-emerald-700 ring-emerald-200/70',
    amber: 'bg-amber-50 text-amber-800 ring-amber-200/80',
    gray: 'bg-zinc-50 text-zinc-600 ring-zinc-200',
    blue: 'bg-blue-50 text-blue-700 ring-blue-200',
};

export function Badge({
    children,
    tone = 'green',
}: {
    children: ReactNode;
    tone?: 'green' | 'amber' | 'gray' | 'blue';
}) {
    return (
        <span
            className={`inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium whitespace-nowrap ring-1 ring-inset ${tones[tone]}`}
        >
            {children}
        </span>
    );
}
export function SectionTitle({ title, children, eyebrow }: { title: string; children?: ReactNode; eyebrow?: string }) {
    return (
        <div className="mb-3 flex items-center justify-between gap-3 text-sm font-semibold">
            <div>
                {eyebrow && <p className="mb-2 text-xs text-zinc-500">{eyebrow}</p>}
                <h2>{title}</h2>
            </div>
            {children}
        </div>
    );
}
export function ErrorMessage({ children }: { children: string }) {
    return children ? (
        <p className="mt-2 text-xs text-red-600" role="alert">
            {children}
        </p>
    ) : null;
}
export function Toast({ message, onClose }: { message: string; onClose: () => void }) {
    return (
        <div
            className="fixed bottom-5 left-1/2 z-20 flex w-max max-w-[94vw] -translate-x-1/2 items-center gap-3 rounded-lg bg-zinc-950 px-4 py-3 text-sm text-white shadow-lg"
            role="status"
        >
            <Check size={17} />
            <span>{message}</span>
            <button aria-label="Cerrar confirmación" onClick={onClose}>
                <X size={15} />
            </button>
        </div>
    );
}
