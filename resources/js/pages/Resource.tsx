import { Form } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import Fields, { type Field } from '../components/Fields';
import Content, { type ContentNode } from '../components/Content';
import PageHeader from '../components/PageHeader';
import ActionLinks, { type NavLink } from '../components/ActionLinks';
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
    const writeLinks = links.filter((link) => link.write);
    return (
        <Layout title={title}>
            <PageHeader title={title} group={group} description={description} />
            <ActionLinks
                links={links.filter((link) => !link.write)}
                className="vbg-custom-resource-links"
                label="Consultar el registro"
            />
            {writeLinks.length === 1 && <ActionLinks links={writeLinks} label="Registrar datos" />}
            {writeLinks.length > 1 && (
                <details className="vbg-custom-edit-actions">
                    <summary>Registrar o modificar datos</summary>
                    <ActionLinks links={writeLinks} label="Modificar el registro" />
                </details>
            )}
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
                    <summary>Información del plan y su historial</summary>
                    <Content node={details} />
                </details>
            )}
            <ActionLinks links={pagination} label="Paginación" />
        </Layout>
    );
}
