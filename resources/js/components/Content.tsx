import { Link } from '@inertiajs/react';

export type ContentNode =
    | { kind: 'value'; text: string; href?: string; title?: string }
    | { kind: 'record'; entries: Entry[]; technical?: Entry[] }
    | { kind: 'list'; items: ContentNode[]; empty?: string }
    | {
          kind: 'table';
          columns: { label: string; numeric: boolean }[];
          rows: { cells: ContentNode[]; detail: ContentNode; href?: string }[];
      };

type Entry = { label: string; content: ContentNode };

export default function Content({ node }: { node: ContentNode }) {
    if (node.kind === 'value')
        return node.href ? (
            <Link href={node.href} title={node.title}>
                {node.text}
            </Link>
        ) : (
            <span className="vbg-custom-value" title={node.title}>
                {node.text}
            </span>
        );
    if (node.kind === 'record')
        return (
            <div className="vbg-custom-record-content">
                <RecordEntries entries={node.entries} />
                {!!node.technical?.length && (
                    <details className="vbg-custom-technical">
                        <summary>Detalles técnicos y referencias internas</summary>
                        <RecordEntries entries={node.technical} />
                    </details>
                )}
            </div>
        );
    if (node.kind === 'list')
        return node.items.length ? (
            <ol className="vbg-custom-list">
                {node.items.map((item, index) => (
                    <li key={index}>
                        <Content node={item} />
                    </li>
                ))}
            </ol>
        ) : (
            <p className="vbg-custom-empty">{node.empty ?? 'No hay resultados para esta consulta.'}</p>
        );
    return (
        <div className="vbg-table-wrap" tabIndex={0}>
            <table>
                <caption className="vbg-visually-hidden">Registros de la consulta</caption>
                <thead>
                    <tr>
                        {node.columns.map((column, i) => (
                            <th scope="col" key={i} className={column.numeric ? 'vbg-numeric' : undefined}>
                                {column.label}
                            </th>
                        ))}
                        <th scope="col">Detalle</th>
                    </tr>
                </thead>
                <tbody>
                    {node.rows.map((row, i) => (
                        <tr key={i}>
                            {row.cells.map((cell, j) => (
                                <td key={j} className={node.columns[j].numeric ? 'vbg-numeric' : undefined}>
                                    <Content node={cell} />
                                </td>
                            ))}
                            <td>
                                <details>
                                    <summary>Más información</summary>
                                    <Content node={row.detail} />
                                </details>
                                {row.href && (
                                    <Link className="vbg-custom-open-record" href={row.href}>
                                        Abrir ficha
                                    </Link>
                                )}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

function RecordEntries({ entries }: { entries: Entry[] }) {
    if (!entries.length) return null;
    return (
        <dl className="vbg-custom-record">
            {entries.map((entry, index) => (
                <div
                    key={index}
                    className={entry.content.kind === 'value' ? 'vbg-custom-property' : 'vbg-custom-section'}
                >
                    <dt className={entry.content.kind === 'value' ? 'vbg-label' : 'vbg-heading-20'}>{entry.label}</dt>
                    <dd>
                        <Content node={entry.content} />
                    </dd>
                </div>
            ))}
        </dl>
    );
}
