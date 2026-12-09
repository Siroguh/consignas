import { Link } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import PageHeader from '../components/PageHeader';

type Operation = { title: string; group: string; method: string; href: string };
export default function Operations({ operations }: { operations: Operation[] }) {
    return (
        <Layout title="Todas las operaciones">
            <PageHeader
                title="Todas las operaciones"
                description="Consultas, altas y correcciones. Elige la operación y el registro sobre el que quieres trabajar."
            />
            <div className="vbg-custom-operation-grid">
                {['Lotes', 'Cámaras', 'Planes', 'Incidencias', 'Sensores', 'Captura'].map((group) => (
                    <section key={group}>
                        <h2 className="vbg-heading-24">{group}</h2>
                        <ul className="vbg-custom-operation-list">
                            {operations
                                .filter((op) => op.group === group)
                                .map((op) => (
                                    <li key={op.href}>
                                        <Link href={op.href}>{op.title}</Link>
                                    </li>
                                ))}
                            {group === 'Captura' && (
                                <li>
                                    <Link href="/capture">Catálogo de captura e importación de reportes</Link>
                                </li>
                            )}
                        </ul>
                    </section>
                ))}
            </div>
        </Layout>
    );
}
