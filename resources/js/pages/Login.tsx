import { Form } from '@inertiajs/react';
import Layout from '../layouts/Layout';

export default function Login() {
    return (
        <Layout title="Iniciar sesión">
            <div className="vbg-custom-login">
                <header className="vbg-custom-title">
                    <h1 className="vbg-title">Acceder a Consignas</h1>
                    <p>Entra para registrar lotes, consultar las cámaras y gestionar sus condiciones.</p>
                </header>
                <Form action="/login" method="post" className="vbg-custom-form">
                    {({ errors, processing }) => (
                        <>
                            <div className="vbg-field">
                                <label className="vbg-label" htmlFor="email">
                                    Correo electrónico
                                </label>
                                <input
                                    id="email"
                                    name="email"
                                    type="email"
                                    autoComplete="username"
                                    autoFocus
                                    required
                                    aria-invalid={Boolean(errors.email)}
                                />
                                <p className="vbg-error">{errors.email}</p>
                            </div>
                            <div className="vbg-field">
                                <label className="vbg-label" htmlFor="password">
                                    Contraseña
                                </label>
                                <input
                                    id="password"
                                    name="password"
                                    type="password"
                                    autoComplete="current-password"
                                    required
                                    aria-invalid={Boolean(errors.password)}
                                />
                                <p className="vbg-error">{errors.password}</p>
                            </div>
                            <button className="vbg-button" type="submit" disabled={processing}>
                                {processing ? 'Entrando…' : 'Iniciar sesión'}
                            </button>
                        </>
                    )}
                </Form>
            </div>
        </Layout>
    );
}
