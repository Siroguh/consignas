import { Form, Link } from '@inertiajs/react';
import type { FormDataConvertible } from '@inertiajs/core';
import { useState } from 'react';
import Layout from '../layouts/Layout';
import PageHeader from '../components/PageHeader';
import Content, { type ContentNode } from '../components/Content';
import { SubmitButton, ValidationErrors } from '../components/FormControls';

type Props = {
    title: string;
    content: ContentNode;
    input: Record<string, FormDataConvertible>;
    changes: FormDataConvertible;
    action: string;
    method: 'post' | 'patch';
    back: string;
};

export default function Review(props: Props) {
    return <ReviewDraft key={`${props.method}:${props.action}:${String(props.input.command_id)}`} {...props} />;
}

function ReviewDraft(props: Props) {
    const [review] = useState(props);
    return (
        <Layout title={review.title}>
            <PageHeader
                title={review.title}
                description="Todavía no se ha guardado la corrección. Revisa las fechas, procedencias, destinos y cantidades de todos los movimientos afectados."
            />
            <Content node={review.content} />
            <Form
                className="vbg-custom-form"
                action={review.action}
                method={review.method}
                transform={() => ({ ...review.input, reviewed_changes: review.changes })}
            >
                {({ errors, processing }) => (
                    <>
                        <ValidationErrors errors={errors} />
                        {errors.conflict && (
                            <p>
                                El recorrido ha cambiado. Vuelve a preparar la corrección y revisa sus efectos
                                actualizados.
                            </p>
                        )}
                        <div className="vbg-custom-actions">
                            <SubmitButton processing={processing} disabled={Boolean(errors.conflict)}>
                                Confirmar los cambios revisados
                            </SubmitButton>
                            <Link href={review.back} preserveState={false}>
                                Volver sin guardar
                            </Link>
                        </div>
                    </>
                )}
            </Form>
        </Layout>
    );
}
