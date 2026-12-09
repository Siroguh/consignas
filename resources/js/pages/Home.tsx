import Layout from '../layouts/Layout';
import PageHeader from '../components/PageHeader';
import ActionLinks from '../components/ActionLinks';
import { usePage } from '@inertiajs/react';

export default function Home({
    summary,
}: {
    summary: { lots: number; plans: number; chambers: number; sensors: number };
}) {
    const { capabilities } = usePage<{ capabilities?: { production: boolean } }>().props;
    return (
        <Layout title="Registro de producción">
            <PageHeader
                title="Registro de producción"
                description="Lotes, condiciones de las cámaras y decisiones, en un mismo registro."
            />
            <div className="vbg-custom-start">
                <section>
                    <h2 className="vbg-heading-24">Trabajar con un lote</h2>
                    <p>
                        Registra una entrada o abre un lote para consultar sus porciones, trasladar piezas y seguir su
                        recorrido.
                    </p>
                    <ActionLinks
                        label="Acciones de lotes"
                        links={[
                            ...(capabilities?.production
                                ? [{ label: 'Registrar lote', href: '/workspace/lots/new', write: true }]
                                : []),
                            { label: `Consultar ${summary.lots} lotes`, href: '/workspace/lots' },
                        ]}
                    />
                </section>
                <section>
                    <h2 className="vbg-heading-24">Preparar las cámaras</h2>
                    <p>
                        Consulta el plan propio de cada cámara y modifica sus condiciones. Los cambios conservan la
                        antigüedad de los lotes y el historial.
                    </p>
                    <ActionLinks
                        label="Acciones de cámaras"
                        links={[
                            { label: `Ver ${summary.chambers} cámaras`, href: '/workspace/chambers' },
                            { label: `Ver ${summary.plans} planes`, href: '/workspace/plans' },
                        ]}
                    />
                </section>
            </div>
            <section className="vbg-custom-section">
                <h2 className="vbg-heading-24">Seguimiento</h2>
                <ActionLinks
                    label="Seguimiento de producción"
                    links={[
                        { label: 'Gestionar incidencias', href: '/workspace/incidents' },
                        { label: `Consultar ${summary.sensors} sensores`, href: '/workspace/sensors' },
                        { label: 'Consultar captura y recepción', href: '/capture' },
                    ]}
                />
            </section>
        </Layout>
    );
}
