import { Form } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import PageHeader from '../components/PageHeader';
import { InputField, SubmitButton, ValidationErrors } from '../components/FormControls';

export default function Login() {
    return (
        <Layout title="Iniciar sesión">
            <div className="vbg-custom-login">
                <PageHeader
                    title="Acceder a Consignas"
                    description="Entra para registrar lotes, consultar las cámaras y gestionar sus condiciones."
                />
                <Form action="/login" method="post" className="vbg-custom-form">
                    {({ errors, processing }) => (
                        <>
                            <ValidationErrors errors={errors} />
                            <InputField
                                name="email"
                                label="Correo electrónico"
                                type="email"
                                autoComplete="username"
                                autoFocus
                                required
                                error={errors.email}
                            />
                            <InputField
                                name="password"
                                label="Contraseña"
                                type="password"
                                autoComplete="current-password"
                                required
                                error={errors.password}
                            />
                            <SubmitButton processing={processing} pendingLabel="Entrando…">
                                Iniciar sesión
                            </SubmitButton>
                        </>
                    )}
                </Form>
            </div>
        </Layout>
    );
}
