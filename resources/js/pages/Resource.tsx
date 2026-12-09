import { Form, Link } from '@inertiajs/react';
import Layout, { type NavLink } from '../layouts/Layout';
import Fields, { type Field } from '../components/Fields';
import Content, { type ContentNode } from '../components/Content';

type Props = {
    title: string;
    group: string;
    content: ContentNode;
    links: NavLink[];
    fields: Field[];
    action: string;
    pagination: NavLink[];
    summary: string | null;
};
export default function Resource({ title, group, content, links, fields, action, pagination, summary }: Props) {
    return (
        <Layout title={title}>
            <header className="vbg-custom-title">
                {group !== title && <p className="vbg-meta">{group}</p>}
                <h1 className="vbg-title">{title}</h1>
            </header>
            <nav className="vbg-custom-resource-links" aria-label="Operaciones del registro">
                {links.map((link) => (
                    <Link key={link.href} href={link.href} className={link.write ? 'vbg-button' : undefined}>
                        {link.label}
                    </Link>
                ))}
            </nav>
            {fields.length > 0 && (
                <details className="vbg-custom-filters">
                    <summary>Filtrar o cambiar la consulta</summary>
                    <Form action={action} method="get">
                        {({ errors, processing }) => (
                            <>
                                <div className="vbg-custom-fields">
                                    <Fields fields={fields} errors={errors} />
                                </div>
                                <button className="vbg-button" disabled={processing}>
                                    Aplicar filtros
                                </button>
                            </>
                        )}
                    </Form>
                </details>
            )}
            <section aria-label="Resultados" className="vbg-custom-results">
                {summary && <p className="vbg-caption">{summary}</p>}
                <Content node={content} />
            </section>
            <nav aria-label="Paginación" className="vbg-custom-actions">
                {pagination.map((link) => (
                    <Link key={link.href} href={link.href}>
                        {link.label}
                    </Link>
                ))}
            </nav>
        </Layout>
    );
}
