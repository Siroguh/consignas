import { Form } from '@inertiajs/react';
import Layout, { type NavLink } from '../layouts/Layout';
import Fields, { type Field } from '../components/Fields';
import Content, { type ContentNode } from '../components/Content';
import PageHeader from '../components/PageHeader';
import ActionLinks from '../components/ActionLinks';
import { SubmitButton, ValidationErrors } from '../components/FormControls';

type Props = {
    title: string;
    group: string;
    content: ContentNode;
    links: NavLink[];
    fields: Field[];
    action: string;
    pagination: NavLink[];
    summary: string | null;
    description?: string;
    details?: ContentNode;
};
export default function Resource({
    title,
    group,
    content,
    links,
    fields,
    action,
    pagination,
    summary,
    description,
    details,
}: Props) {
    return (
        <Layout title={title}>
            <PageHeader title={title} group={group} description={description} />
            <ActionLinks links={links} className="vbg-custom-resource-links" label="Operaciones del registro" />
            {fields.length > 0 && (
                <details className="vbg-custom-filters">
                    <summary>Filtrar o cambiar la consulta</summary>
                    <Form action={action} method="get">
                        {({ errors, processing }) => (
                            <>
                                <ValidationErrors errors={errors} />
                                <div className="vbg-custom-fields">
                                    <Fields fields={fields} errors={errors} />
                                </div>
                                <SubmitButton processing={processing}>Aplicar filtros</SubmitButton>
                            </>
                        )}
                    </Form>
                </details>
            )}
            <section aria-label="Resultados" className="vbg-custom-results">
                {summary && <p className="vbg-caption">{summary}</p>}
                <Content node={content} />
            </section>
            {details && (
                <details>
                    <summary>Datos y trazabilidad</summary>
                    <Content node={details} />
                </details>
            )}
            <ActionLinks links={pagination} label="Paginación" />
        </Layout>
    );
}
