import { Form, usePage } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import Content, { type ContentNode } from '../components/Content';
import PageHeader from '../components/PageHeader';
import { InputField, SubmitButton, ValidationErrors } from '../components/FormControls';

export default function Capture({
    content,
    configured,
    can_write,
    version,
}: {
    content: ContentNode;
    configured: boolean;
    can_write: boolean;
    version: string;
}) {
    const { flash } = usePage();
    return (
        <Layout title="Captura y recepción">
            <PageHeader
                title="Captura y recepción"
                description={`Catálogo que utiliza Home Assistant. Laravel ${version}.`}
            />
            <Content node={content} />
            {configured && can_write && (
                <section className="vbg-custom-section">
                    <h2 className="vbg-heading-24">Importar un reporte original</h2>
                    <p>
                        Selecciona el archivo JSON original. Se entrega al receptor con sus bytes exactos y sus
                        identificadores, sin reconstruirlo.
                    </p>
                    {[
                        ['batches', 'Paquete de lecturas'],
                        ['history-pages', 'Página de histórico'],
                        ['capture-events', 'Evento de captura'],
                    ].map(([kind, title]) => (
                        <details className="vbg-custom-filters" key={kind}>
                            <summary>{title}</summary>
                            <Form action={`/capture/${kind}`} method="post">
                                {({ errors, processing }) => (
                                    <div className="vbg-custom-form">
                                        <ValidationErrors errors={errors} />
                                        <InputField
                                            name="file"
                                            type="file"
                                            label="Archivo JSON original (máximo 1 MB)"
                                            accept=".json,application/json"
                                            required
                                            error={errors.file}
                                        />
                                        <SubmitButton processing={processing} pendingLabel="Importando…">
                                            Importar reporte
                                        </SubmitButton>
                                    </div>
                                )}
                            </Form>
                        </details>
                    ))}
                </section>
            )}
            {Boolean(flash.receipt) && (
                <section className="vbg-custom-section">
                    <h2 className="vbg-heading-24">Recibo de la importación</h2>
                    <Content node={flash.receipt as ContentNode} />
                </section>
            )}
        </Layout>
    );
}
