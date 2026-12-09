import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

type Props = {
    title: string;
    description?: ReactNode;
    group?: string;
    back?: { href: string; label: string };
    children?: ReactNode;
};

export default function PageHeader({ title, description, group, back, children }: Props) {
    return (
        <header className="vbg-custom-title">
            {back && <Link href={back.href}>{back.label}</Link>}
            {group && group !== title && <p className="vbg-meta">{group}</p>}
            <h1 className="vbg-title">{title}</h1>
            {description && <p>{description}</p>}
            {children}
        </header>
    );
}
