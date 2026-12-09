import { Form } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import PageHeader from '../components/PageHeader';
import { InputField, SubmitButton, ValidationErrors } from '../components/FormControls';

export default function Account() {
    return (
        <Layout title="Mi cuenta">
            <PageHeader title="Cambiar contraseña" description="Usa al menos 12 caracteres." />
            <Form action="/account/password" method="put" resetOnSuccess className="vbg-custom-form">
                {({ errors, processing }) => (
                    <>
                        <ValidationErrors errors={errors} />
                        {[
                            ['current_password', 'Contraseña actual', 'current-password'],
                            ['password', 'Nueva contraseña', 'new-password'],
                            ['password_confirmation', 'Repetir nueva contraseña', 'new-password'],
                        ].map(([name, label, autocomplete]) => (
                            <InputField
                                key={name}
                                label={label}
                                type="password"
                                name={name}
                                autoComplete={autocomplete}
                                required
                                error={errors[name]}
                            />
                        ))}
                        <SubmitButton processing={processing}>Actualizar contraseña</SubmitButton>
                    </>
                )}
            </Form>
        </Layout>
    );
}
