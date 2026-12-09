import { Link } from '@inertiajs/react';

export type ContentNode =
    | { kind: 'value'; text: string; href?: string }
    | { kind: 'record'; entries: { label: string; content: ContentNode }[] }
    | { kind: 'list'; items: ContentNode[] }
    | {
          kind: 'table';
          columns: { label: string; numeric: boolean }[];
          rows: { cells: ContentNode[]; detail: ContentNode }[];
      };

export default function Content({ node }: { node: ContentNode }) {
    if (node.kind === 'value')
        return node.href ? (
            <Link href={node.href}>{node.text}</Link>
        ) : (
            <span className="vbg-custom-value">{node.text}</span>
        );
    if (node.kind === 'record')
        return (
            <dl className="vbg-custom-record">
                {node.entries.map((entry, index) => (
                    <div
                        key={index}
                        className={entry.content.kind === 'value' ? 'vbg-custom-property' : 'vbg-custom-section'}
                    >
                        <dt className={entry.content.kind === 'value' ? 'vbg-label' : 'vbg-heading-20'}>
                            {entry.label}
                        </dt>
                        <dd>
                            <Content node={entry.content} />
                        </dd>
                    </div>
                ))}
            </dl>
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
            <p className="vbg-custom-empty">No hay registros.</p>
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
                                    <summary>Ver detalle</summary>
                                    <Content node={row.detail} />
                                </details>
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
