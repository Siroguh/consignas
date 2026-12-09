import { Link } from '@inertiajs/react';

export type NavLink = { label: string; href: string; write?: boolean };

export default function ActionLinks({
    links,
    label = 'Acciones',
    className = 'vbg-custom-actions',
}: {
    links: NavLink[];
    label?: string;
    className?: string;
}) {
    if (!links.length) return null;
    return (
        <nav className={className} aria-label={label}>
            {links.map((link) => (
                <Link key={link.href} href={link.href} className={link.write ? 'vbg-button' : undefined}>
                    {link.label}
                </Link>
            ))}
        </nav>
    );
}
