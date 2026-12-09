import { Link } from '@inertiajs/react';
import Layout from '../layouts/Layout';

export default function ErrorPage({ status }: { status: number }) {
    const descriptions: Record<number, string> = {
        401: 'Inicia sesión para continuar.',
        403: 'Tu cuenta no tiene permiso para esta operación.',
        404: 'No se encuentra el registro solicitado.',
        419: 'La sesión ha caducado. Vuelve a abrir el formulario.',
        429: 'Se han realizado demasiados intentos. Espera un minuto.',
        500: 'No se ha podido completar la solicitud.',
    };
    return (
        <Layout title={`Error ${status}`}>
            <header className="vbg-custom-title">
                <h1 className="vbg-title">No se puede abrir esta página</h1>
                <p>{descriptions[status] ?? 'Revisa la solicitud y vuelve a intentarlo.'}</p>
                <p className="vbg-meta">Código {status}</p>
            </header>
            <Link href="/">Volver al inicio</Link>
        </Layout>
    );
}
