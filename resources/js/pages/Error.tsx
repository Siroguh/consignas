import { Link } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import PageHeader from '../components/PageHeader';

export default function ErrorPage({ error }: { error: { status: number; message: string } }) {
    const { status } = error;
    const descriptions: Record<number, string> = {
        401: 'Inicia sesión para continuar.',
        403: 'Tu cuenta no tiene permiso para esta operación.',
        404: 'No se encuentra el registro solicitado.',
        409: 'El registro ha cambiado. Consulta su estado actual antes de volver a editarlo.',
        419: 'La sesión ha caducado. Vuelve a abrir el formulario.',
        422: 'Revisa los datos de la solicitud.',
        429: 'Se han realizado demasiados intentos. Espera un minuto.',
        500: 'No se ha podido completar la solicitud.',
    };
    return (
        <Layout title={`Error ${status}`}>
            <PageHeader
                title="No se puede abrir esta página"
                description={descriptions[status] ?? 'Revisa la solicitud y vuelve a intentarlo.'}
            >
                <p className="vbg-meta">Código {status}</p>
            </PageHeader>
            <Link href="/">Volver al inicio</Link>
        </Layout>
    );
}
