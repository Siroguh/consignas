import { Form, Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { NavLink } from '../components/ActionLinks';
export type { NavLink } from '../components/ActionLinks';
type Shared = { user: { name: string; email: string } | null; navigation: NavLink[]; [key: string]: unknown };

export default function Layout({ title, children }: { title: string; children: ReactNode }) {
    const { props, url, flash } = usePage<Shared>();
    return (
        <div className="vbg-report">
            <div className="vbg-custom-app">
                <a className="vbg-skip-link" href="#main">
                    Ir al contenido
                </a>
                <Head title={title} />
                <header className="vbg-custom-header">
                    <Link href="/" className="vbg-heading-20">
                        Consignas
                    </Link>
                    {props.user && (
                        <div className="vbg-custom-user">
                            <Link href="/account">{props.user.name}</Link>
                            <Form action="/logout" method="post">
                                <button className="vbg-custom-text-button" type="submit">
                                    Cerrar sesión
                                </button>
                            </Form>
                        </div>
                    )}
                </header>
                {props.user && (
                    <nav aria-label="Secciones" className="vbg-custom-nav">
                        {props.navigation.map((link) => (
                            <Link
                                key={link.href}
                                href={link.href}
                                aria-current={url.startsWith(link.href) ? 'page' : undefined}
                            >
                                {link.label}
                            </Link>
                        ))}
                        <Link href="/operations" aria-current={url.startsWith('/operations') ? 'page' : undefined}>
                            Todas las operaciones
                        </Link>
                    </nav>
                )}
                <main id="main" className="vbg-custom-main">
                    {typeof flash.notice === 'string' && (
                        <p className="vbg-note" role="status">
                            {flash.notice}
                        </p>
                    )}
                    {children}
                </main>
                <footer className="vbg-custom-footer">
                    <span>Consignas · Registro y trazabilidad</span>
                    <a href="https://vercel.com/design.md" target="_blank" rel="noreferrer">
                        Diseño basado en Vercel ↗
                    </a>
                </footer>
            </div>
        </div>
    );
}
