import { Form as InertiaForm, Link } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import Fields, { type Field } from '../components/Fields';

export type FormProps = {
    title: string;
    description: string;
    action: string;
    method: 'get' | 'post' | 'patch' | 'delete';
    fields: Field[];
    back: string;
};

export default function FormPage({ title, description, action, method, fields, back }: FormProps) {
    return (
        <Layout title={title}>
            <header className="vbg-custom-title">
                <Link href={back}>Volver a las operaciones</Link>
                <h1 className="vbg-title">{title}</h1>
                <p>{description}</p>
            </header>
            <InertiaForm
                key={action}
                action={action}
                method={method}
                options={{ preserveScroll: true }}
                className="vbg-custom-form"
            >
                {({ errors, processing }) => (
                    <>
                        {Object.keys(errors).length > 0 && (
                            <div className="vbg-error" role="alert">
                                <p>No se ha guardado. Revisa los campos indicados.</p>
                                <ul>
                                    {Object.entries(errors).map(([field, error]) => (
                                        <li key={field}>{error}</li>
                                    ))}
                                </ul>
                            </div>
                        )}
                        <div className="vbg-custom-fields">
                            <Fields fields={fields} errors={errors} />
                        </div>
                        <div className="vbg-custom-actions">
                            <button className="vbg-button" type="submit" disabled={processing}>
                                {processing ? 'Procesando…' : method === 'get' ? 'Consultar' : 'Guardar cambios'}
                            </button>
                            <Link href={back}>Cancelar</Link>
                        </div>
                    </>
                )}
            </InertiaForm>
        </Layout>
    );
}
