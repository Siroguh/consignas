import { Link } from '@inertiajs/react';
import Layout from '../layouts/Layout';
import Content, { type ContentNode } from '../components/Content';

type Step = {
    id: number;
    name: string;
    duration_days: number | null;
    temperature_min: string;
    temperature_max: string;
    humidity_min: string;
    humidity_max: string;
};
type Props = {
    plan: { id: number; name: string; chamber_id: number | null } | null;
    version: { revision: number; editable: boolean; steps: Step[] } | null;
    chamber_id: number | null;
    content: ContentNode;
};

export default function Plan({ plan, version, chamber_id, content }: Props) {
    const chamber = plan?.chamber_id ?? chamber_id;
    return (
        <Layout title={plan?.name ?? 'Plan de la cámara'}>
            <header className="vbg-custom-title">
                <Link href={chamber ? `/workspace/chambers/${chamber}` : '/workspace/plans'}>
                    {chamber ? 'Volver a la cámara' : 'Ver planes'}
                </Link>
                <h1 className="vbg-title">{plan?.name ?? 'Esta cámara todavía no tiene plan'}</h1>
                <p>
                    Un plan independiente por cámara. Los días de cada lote determinan el paso; cambiar de versión
                    conserva su antigüedad.
                </p>
            </header>
            {plan && version ? (
                <>
                    <nav className="vbg-custom-actions" aria-label="Acciones del plan">
                        <Link className="vbg-button" href={`/workspace/plans/${plan.id}/edit`}>
                            Modificar y aplicar plan
                        </Link>
                        <Link href={`/workspace/plans/${plan.id}/versions`}>Historial de versiones</Link>
                        <Link href={`/workspace/plans/${plan.id}/edits`}>Modificaciones</Link>
                    </nav>
                    <p>
                        Versión {version.revision}.{' '}
                        {version.editable
                            ? 'Todavía sin uso: puedes corregirla directamente.'
                            : 'Ya utilizada: al guardar cambios se creará una nueva versión.'}
                    </p>
                    <div className="vbg-table-wrap" tabIndex={0}>
                        <table>
                            <caption>Condiciones por paso</caption>
                            <thead>
                                <tr>
                                    <th scope="col">Paso</th>
                                    <th scope="col" className="vbg-numeric">
                                        Días
                                    </th>
                                    <th scope="col" className="vbg-numeric">
                                        Temperatura mínima (°C)
                                    </th>
                                    <th scope="col" className="vbg-numeric">
                                        Temperatura máxima (°C)
                                    </th>
                                    <th scope="col" className="vbg-numeric">
                                        Humedad mínima (%)
                                    </th>
                                    <th scope="col" className="vbg-numeric">
                                        Humedad máxima (%)
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {version.steps.map((step) => (
                                    <tr key={step.id}>
                                        <th scope="row">{step.name}</th>
                                        <td className="vbg-numeric">{step.duration_days ?? 'Hasta finalizar'}</td>
                                        <td className="vbg-numeric">{step.temperature_min}</td>
                                        <td className="vbg-numeric">{step.temperature_max}</td>
                                        <td className="vbg-numeric">{step.humidity_min}</td>
                                        <td className="vbg-numeric">{step.humidity_max}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    <p>
                        Los cambios se aplican desde el momento de guardarlos a los lotes presentes y a las nuevas
                        entradas. Los registros anteriores conservan la versión aplicada entonces.
                    </p>
                </>
            ) : plan ? (
                <Link className="vbg-button" href={`/workspace/plans/${plan.id}/versions/new`}>
                    Definir y aplicar primera versión
                </Link>
            ) : chamber ? (
                <Link className="vbg-button" href={`/workspace/chambers/${chamber}/plan/new`}>
                    Crear plan independiente desde otro
                </Link>
            ) : null}
            <details>
                <summary>Datos y trazabilidad</summary>
                <Content node={content} />
            </details>
        </Layout>
    );
}
