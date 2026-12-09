import { Form } from '@inertiajs/react';
import Layout from '../layouts/Layout';

export default function Account() {
    return (
        <Layout title="Mi cuenta">
            <header className="vbg-custom-title">
                <h1 className="vbg-title">Cambiar contraseña</h1>
                <p>Usa al menos 12 caracteres.</p>
            </header>
            <Form action="/account/password" method="put" resetOnSuccess className="vbg-custom-form">
                {({ errors, processing }) => (
                    <>
                        {[
                            ['current_password', 'Contraseña actual', 'current-password'],
                            ['password', 'Nueva contraseña', 'new-password'],
                            ['password_confirmation', 'Repetir nueva contraseña', 'new-password'],
                        ].map(([name, label, autocomplete]) => (
                            <div className="vbg-field" key={name}>
                                <label className="vbg-label" htmlFor={name}>
                                    {label}
                                </label>
                                <input type="password" name={name} id={name} autoComplete={autocomplete} required />
                                <p className="vbg-error">{errors[name]}</p>
                            </div>
                        ))}
                        <button className="vbg-button" disabled={processing}>
                            Actualizar contraseña
                        </button>
                    </>
                )}
            </Form>
        </Layout>
    );
}
