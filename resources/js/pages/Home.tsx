import { Link } from '@inertiajs/react';
import Layout from '../layouts/Layout';

export default function Home({
    summary,
}: {
    summary: { lots: number; plans: number; chambers: number; sensors: number };
}) {
    return (
        <Layout title="Registro de producción">
            <header className="vbg-custom-title">
                <h1 className="vbg-title">Registro de producción</h1>
                <p>Lotes, condiciones de las cámaras y decisiones, en un mismo registro.</p>
            </header>
            <div className="vbg-custom-start">
                <section>
                    <h2 className="vbg-heading-24">Trabajar con un lote</h2>
                    <p>
                        Registra una entrada o abre un lote para consultar sus porciones, trasladar piezas y seguir su
                        recorrido.
                    </p>
                    <div className="vbg-custom-actions">
                        <Link className="vbg-button" href="/workspace/lots/new">
                            Registrar lote
                        </Link>
                        <Link href="/workspace/lots">Consultar {summary.lots} lotes</Link>
                    </div>
                </section>
                <section>
                    <h2 className="vbg-heading-24">Preparar las cámaras</h2>
                    <p>
                        Define las etapas de los planes y asigna su calendario. Consulta después la consigna calculada
                        para cada cámara.
                    </p>
                    <div className="vbg-custom-actions">
                        <Link href="/workspace/chambers">Ver {summary.chambers} cámaras</Link>
                        <Link href="/workspace/plans">Ver {summary.plans} planes</Link>
                    </div>
                </section>
            </div>
            <section className="vbg-custom-section">
                <h2 className="vbg-heading-24">Seguimiento</h2>
                <div className="vbg-custom-actions">
                    <Link href="/workspace/incidents">Gestionar incidencias</Link>
                    <Link href="/workspace/sensors">Consultar {summary.sensors} sensores</Link>
                    <Link href="/capture">Consultar captura y recepción</Link>
                </div>
            </section>
        </Layout>
    );
}
