import { Form as InertiaForm, Link, usePage } from '@inertiajs/react';
import { useState } from 'react';
import Layout from '../layouts/Layout';
import Fields, { type Field } from '../components/Fields';
import PageHeader from '../components/PageHeader';
import { SubmitButton, ValidationErrors } from '../components/FormControls';

export type FormProps = {
    title: string;
    description: string;
    action: string;
    method: 'get' | 'post' | 'patch' | 'delete';
    fields: Field[];
    back: string;
    submit_label?: string;
    blocked?: boolean;
};

export default function FormPage(props: FormProps) {
    return <FormDraft key={`${props.method}:${props.action}`} {...props} />;
}

function FormDraft(props: FormProps) {
    // Keep the command and revision tokens attached to the original draft after validation redirects.
    const [{ title, description, action, method, fields, back, submit_label }] = useState(props);
    const { url } = usePage();
    return (
        <Layout title={title}>
            <PageHeader
                title={title}
                description={description}
                back={{ href: back, label: 'Volver a las operaciones' }}
            />
            <InertiaForm
                key={action}
                action={action}
                method={method}
                options={{ preserveScroll: true }}
                className="vbg-custom-form"
            >
                {({ errors, processing }) => (
                    <>
                        <ValidationErrors errors={errors} />
                        {(errors.conflict || props.blocked) && (
                            <p>
                                {props.blocked
                                    ? 'Esta edición ya no está disponible. Tu borrador se conserva.'
                                    : 'Tu borrador conserva los datos y la revisión que abriste.'}{' '}
                                <Link href={url} preserveState={false}>
                                    Descartar borrador y cargar datos actuales
                                </Link>
                            </p>
                        )}
                        <div className="vbg-custom-fields">
                            <Fields fields={fields} errors={errors} />
                        </div>
                        <div className="vbg-custom-actions">
                            <SubmitButton processing={processing} disabled={props.blocked}>
                                {submit_label ?? (method === 'get' ? 'Consultar' : 'Guardar cambios')}
                            </SubmitButton>
                            <Link href={back}>Cancelar</Link>
                        </div>
                    </>
                )}
            </InertiaForm>
        </Layout>
    );
}
