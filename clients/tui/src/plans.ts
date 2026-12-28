import type { Api, Limits } from './api';
import { explore, history, chamberHistory, inspect } from './history';
import type { Rule, Step, SensorRule } from './commands';
import {
    change,
    climate,
    decimal,
    edit,
    initialRoom,
    positive,
    select,
    text,
    type Field,
    type Spec,
} from './operations';
import {
    cell,
    col,
    key,
    limits,
    line,
    metric,
    section,
    stamp,
    stat,
    table,
    type Detail,
    type Row,
    type Page,
    type Sheet,
} from './views';

type Plan = { id: number; code: string; name: string; chamber_id: number | null; archived_at?: string | null };

export function chamberRules(chamber: number): Page {
    return explore(async (api) => {
        const path = `/chambers/${chamber}/alert-rule-versions` as const;
        const [{ data }, catalogue] = await Promise.all([
            api.get<{ data: { revision: number; rules: SensorRule[]; effective_at: string }[] }>(path),
            api.get<{ conditions: { key: string; limits: string[] }[]; max_duration_minutes: number }>(
                '/alert-conditions',
            ),
        ]);
        const rules = data[0]?.rules ?? [],
            expected_revision = data[0]?.revision ?? 0;
        const names: Record<string, string> = {
            above: 'Por encima',
            below: 'Por debajo',
            outside: 'Fuera del intervalo',
            missing: 'Sin datos válidos',
            invalid: 'Muestras inválidas',
        };
        const configure = (old?: SensorRule) =>
            edit('plans', () => {
                const name = text('Clave', old?.key, 80);
                const kind = select(
                    'Magnitud',
                    { temperature: 'Temperatura', humidity: 'Humedad' },
                    old?.metric ?? 'temperature',
                );
                const sensor = positive('ID del sensor (vacío: todos)', String(old?.sensor_id ?? ''), true);
                const condition = select(
                    'Condición',
                    Object.fromEntries(catalogue.conditions.map((c) => [c.key, names[c.key] ?? c.key])),
                    old?.condition ?? 'missing',
                );
                const minimum = decimal('Mínimo', old?.minimum ?? ''),
                    maximum = decimal('Máximo', old?.maximum ?? '');
                minimum.optional = maximum.optional = true;
                const duration = positive(
                    'Duración (min)',
                    String(old?.duration_minutes ?? ''),
                    false,
                    catalogue.max_duration_minutes,
                );
                const window = positive(
                    'Ventana (min, vacío: continua)',
                    String(old?.window_minutes ?? ''),
                    true,
                    catalogue.max_duration_minutes,
                );
                const severity = select(
                    'Gravedad',
                    { warning: 'Aviso', error: 'Error' },
                    old?.response.severity ?? 'warning',
                );
                const open = select(
                    'Abrir incidencia',
                    { yes: 'Sí', no: 'No' },
                    old?.response.open_incident ? 'yes' : 'no',
                );
                const recovery = decimal(
                    'Recuperación (min)',
                    String(old?.response.recovery_minutes ?? 0),
                    0,
                    catalogue.max_duration_minutes,
                );
                const title = { ...text('Título opcional', old?.response.title ?? '', 255), optional: true };
                return change(
                    api,
                    `Regla de cámara · v${expected_revision + 1}`,
                    path,
                    [
                        name,
                        kind,
                        sensor,
                        condition,
                        minimum,
                        maximum,
                        duration,
                        window,
                        severity,
                        open,
                        recovery,
                        title,
                    ],
                    () => {
                        const limits = catalogue.conditions.find((c) => c.key === condition.value)!.limits;
                        if (
                            limits.includes('minimum') !== !!minimum.value ||
                            limits.includes('maximum') !== !!maximum.value
                        )
                            throw Error(`Límites necesarios: ${limits.join(', ') || 'ninguno'}`);
                        const updated: SensorRule = {
                            key: name.value,
                            metric: kind.value,
                            sensor_id: Number(sensor.value) || null,
                            condition: condition.value,
                            minimum: minimum.value || null,
                            maximum: maximum.value || null,
                            duration_minutes: Number(duration.value),
                            window_minutes: Number(window.value) || null,
                            response: {
                                severity: severity.value,
                                open_incident: open.value === 'yes',
                                recovery_minutes: Number(recovery.value),
                                title: title.value || null,
                            },
                        };
                        return {
                            expected_revision,
                            rules: old ? rules.map((r) => (r === old ? updated : r)) : [...rules, updated],
                        };
                    },
                );
            });
        const rows: Row[] = rules.map((r) => ({
            ...line(
                r.key,
                `${r.key} · ${metric(r.metric)} · ${names[r.condition] ?? r.condition} · ${r.duration_minutes} min`,
                inspect(r.key, r),
            ),
            indicator: { value: r.response.severity === 'error' ? 'Error' : 'Aviso' },
            keys: api.can('plans')
                ? [
                      key('e', 'Editar', configure(r)),
                      key(
                          'x',
                          'Desactivar',
                          edit('plans', () =>
                              change(api, `Desactivar ${r.key}`, path, [], () => ({
                                  expected_revision,
                                  rules: rules.filter((other) => other !== r),
                              })),
                          ),
                      ),
                  ]
                : [],
        }));
        rows.push(line('history', 'Versiones publicadas', history('Reglas de cámara', path)));
        return {
            title: `Reglas · ${api.chamber(chamber)} · ${data[0] ? `v${expected_revision} desde ${stamp(data[0].effective_at)}` : 'Sin versión'}`,
            rows,
            keys: api.can('plans') ? [key('n', 'Nueva regla', configure())] : [],
        };
    });
}
export type Version = { plan_id: number; title: string; revision: number; steps: (Step & { id: number })[] };
export type Draft = {
    plan?: number;
    chamber?: number;
    title: string;
    revision: number;
    baseRevision?: number;
    steps: Step[];
    origin?: string;
};
export const draftTarget = (page: { plan?: number; chamber?: number }) =>
    page.plan ? (`/plans/${page.plan}/versions` as const) : (`/chambers/${page.chamber!}/plan` as const);

export async function plans(api: Api, copyTo?: number, archived = false): Promise<Sheet> {
    const data = await api.pages<Plan>('/plans', { include_archived: archived });
    const create = edit('plans', (api) => {
        const code = text('Código', '', 100),
            name = text('Nombre', '', 255);
        return change(api, 'Nuevo plan', '/plans', [code, name], () => ({ code: code.value, name: name.value }));
    });
    return {
        title: copyTo ? `▤ Copiar plan a ${api.chamber(copyTo)}` : '▤ Planes',
        columns: [col('Plan'), col('Cámara', 18), col('Código', 22, true)],
        keys: copyTo
            ? []
            : [
                  key('a', 'Nuevo plan', create),
                  key('x', archived ? 'Solo activos' : 'Incluir archivados', { kind: 'plans', archived: !archived }),
              ],
        rows: data.map((p) =>
            table(
                {
                    ...line(
                        String(p.id),
                        p.name,
                        copyTo ? { kind: 'draft', chamber: copyTo, source: p.id } : { kind: 'definition', id: p.id },
                        [
                            section('Plan'),
                            { label: 'Nombre', text: p.name },
                            { label: 'Código', text: p.code },
                            { label: 'Cámara', text: p.chamber_id ? api.chamber(p.chamber_id) : 'Plantilla' },
                        ],
                    ),
                    keys: copyTo
                        ? [
                              key(
                                  'c',
                                  'Copiar versión vigente directamente',
                                  edit('plans', (api) => {
                                      if (api.planDraft(`/chambers/${copyTo}/plan`))
                                          throw Error('Ya hay un borrador para esta cámara.');
                                      return change(
                                          api,
                                          `Copiar a ${api.chamber(copyTo)}`,
                                          `/chambers/${copyTo}/plan`,
                                          [],
                                          () => ({ source_plan_id: p.id }),
                                          [{ label: 'Origen', text: `${p.name} · versión vigente al confirmar` }],
                                      );
                                  }),
                              ),
                          ]
                        : planKeys(api, p.chamber_id ?? undefined, p.id).filter(
                              (k) => k.key !== 'b' && (!p.archived_at || !['e', 't'].includes(k.key)),
                          ),
                },
                cell(p.archived_at ? `${p.name} · Archivado` : p.name, 'accent'),
                cell(p.chamber_id ? api.chamber(p.chamber_id) : 'Plantilla', 'humidity'),
                cell(p.code, 'lilac'),
            ),
        ),
    };
}

export const planKeys = (
    api: Api,
    chamber?: number,
    plan?: number,
    version?: Version,
    expectedRevision = version?.plan_id === plan ? version?.revision : undefined,
) => {
    const keys = [key('b', 'Planes', { kind: 'plans' })];
    if (plan) keys.push(key('h', 'Versiones', { kind: 'versions', id: plan }));
    if (plan) keys.push(key('v', 'Registro de ediciones', history('Ediciones del plan', `/plans/${plan}/edits`)));
    if (plan && !chamber)
        keys.push(
            key(
                't',
                'Renombrar plantilla',
                edit('plans', async (api) => {
                    const path = `/plans/${plan}` as const;
                    const { data } = await api.get<{ data: Plan & { name_revision: number } }>(path);
                    if (data.chamber_id || data.archived_at)
                        throw Error('Solo se pueden renombrar plantillas activas.');
                    const name = text('Nombre', data.name, 255);
                    return change(
                        api,
                        'Renombrar plantilla',
                        path,
                        [name],
                        () => ({ name: name.value, expected_revision: data.name_revision }),
                        [
                            { label: 'Anterior', text: data.name },
                            { label: 'Código', text: data.code },
                        ],
                        'PATCH',
                    );
                }),
            ),
        );
    if (chamber) keys.push(key('y', 'Historial de cámara', chamberHistory(chamber)));
    const room = api.chambers.find((c) => c.id === chamber);
    if (room?.code === initialRoom) {
        if (api.can('plans') && !room.archived_at)
            keys.unshift(
                key('d', 'Alertas por lote en salado', {
                    kind: 'draft',
                    chamber,
                    plan,
                    version,
                    expectedRevision: version?.revision ?? expectedRevision,
                }),
            );
        return keys;
    }
    if (api.can('plans') && (!chamber || (room?.kind === 'chamber' && !room.archived_at))) {
        const saved = api.planDraft(draftTarget({ chamber, plan }));
        keys.unshift(
            key(
                'e',
                saved
                    ? 'Retomar borrador'
                    : version
                      ? `Editar v${version.revision}`
                      : plan
                        ? 'Editar plan'
                        : 'Crear plan',
                {
                    kind: 'draft',
                    chamber,
                    plan,
                    version: saved ? undefined : version,
                    expectedRevision,
                },
            ),
        );
        if (!plan && chamber && !saved) keys.push(key('o', 'Copiar plan', { kind: 'plans', copyTo: chamber }));
    }
    return keys;
};

type DraftPage = {
    kind: 'draft';
    plan?: number;
    chamber?: number;
    source?: number;
    version?: Version;
    expectedRevision?: number;
};
export type PlanPage =
    | DraftPage
    | { kind: 'plans'; copyTo?: number; archived?: boolean }
    | { kind: 'definition' | 'versions'; id: number }
    | { kind: 'version'; id: number; revision: number };
export async function versions(api: Api, id: number): Promise<Sheet> {
    type Entry = {
        revision: number;
        published_at: string;
        title: string;
        reason: string;
        step_count: number;
    };
    const data = await api.cursor<Entry>(`/plans/${id}/versions`, {}, 'before');
    return {
        title: `▤ Plan #${id} · Versiones`,
        empty: 'Sin versiones publicadas',
        detailTitle: 'Publicación',
        columns: [col('Versión', 8), col('Título'), col('Etapas', 7), col('Publicación', 18, true)],
        rows: data.map((v) => {
            const detail = [
                section(`Versión ${v.revision}`),
                { label: 'Título', text: v.title },
                { label: 'Fecha', text: stamp(v.published_at) },
                { label: 'Motivo', text: v.reason },
            ];
            return table(
                line(String(v.revision), v.title, { kind: 'version', id, revision: v.revision }, detail),
                cell(`v${v.revision}`, 'lilac'),
                cell(v.title, 'accent'),
                cell(v.step_count),
                cell(stamp(v.published_at), 'humidity'),
            );
        }),
    };
}
async function begin(api: Api, page: DraftPage): Promise<Draft> {
    const { plan, chamber, source } = page;
    const base = source ?? plan;
    const info = base
        ? await api.get<{ data: Plan; current_revision: number; current_version: Version | null }>(`/plans/${base}`)
        : null;
    const version = page.version ?? info?.current_version;
    if (page.expectedRevision !== undefined && info?.current_revision !== page.expectedRevision)
        throw Error('El plan ha cambiado. Actualiza la vista antes de editar.');
    if (info?.current_revision && !version) throw Error('No se pudo cargar la versión publicada.');
    if (source && !version) throw Error('El plan de origen no tiene versión publicada.');
    const steps =
        version?.steps.map(
            ({ name, duration_days, temperature_min, temperature_max, humidity_min, humidity_max, rules }) => ({
                name,
                duration_days,
                temperature_min,
                temperature_max,
                humidity_min,
                humidity_max,
                rules: rules.map(
                    ({ metric, mode, permitted_below, permitted_above, duration_hours, window_hours, response }) => ({
                        response,
                        metric,
                        mode,
                        permitted_below,
                        permitted_above,
                        duration_hours,
                        window_hours,
                    }),
                ),
            }),
        ) ?? [];
    return {
        plan,
        chamber: chamber ?? info?.data.chamber_id ?? undefined,
        title: version?.title ?? info?.data.name ?? api.chamber(chamber!),
        revision: plan ? info!.current_revision : 0,
        baseRevision: version?.revision,
        steps,
        origin: source
            ? `Plan #${source} · v${version!.revision}`
            : version && (version.plan_id !== plan || version.revision !== info?.current_revision)
              ? `Plan #${version.plan_id} · v${version.revision}`
              : undefined,
    };
}

function local(title: string, fields: Field[], apply: () => void, check?: () => void): Spec {
    return {
        title,
        fields,
        check,
        local: 'save',
        submit: async () => {
            apply();
            return { local: true };
        },
    };
}
type PlanDefaults = {
    salting_limits: Limits;
    plan_rules: Rule[];
    max_duration_minutes: number;
};
function stage(draft: Draft, defaults: PlanDefaults, index?: number) {
    return edit('plans', () => {
        const { steps } = draft,
            old = index === undefined ? undefined : steps[index];
        if (!old && steps.length >= 1000) throw Error('El plan ya tiene 1000 etapas.');
        const name = text('Etapa', old?.name, 255),
            position = positive('Posición', String((index ?? steps.length) + 1), false, steps.length + (old ? 0 : 1));
        const days = positive('Días · vacío hasta finalizar', String(old?.duration_days ?? ''), true, 2147483647),
            range = climate(old);
        const rules = old ? old.rules : structuredClone(defaults.plan_rules);
        return local(
            old ? 'Editar etapa' : 'Nueva etapa',
            [name, position, days, ...range.fields],
            () => {
                if (index !== undefined) steps.splice(index, 1);
                steps.splice(Number(position.value) - 1, 0, {
                    name: name.value,
                    duration_days: days.value ? Number(days.value) : null,
                    ...range.value(),
                    rules,
                });
            },
            range.value,
        );
    });
}
function rule(step: Step, defaults: PlanDefaults, index?: number) {
    return edit('plans', () => {
        const old = index === undefined ? undefined : step.rules[index];
        if (!old && step.rules.length >= 100) throw Error('La etapa ya tiene 100 reglas.');
        const position = positive(
            'Posición',
            String((index ?? step.rules.length) + 1),
            false,
            step.rules.length + (old ? 0 : 1),
        );
        const initial = old ?? defaults.plan_rules[0]!;
        const response = initial.response;
        const kind = select('Magnitud', { temperature: 'Temperatura', humidity: 'Humedad' }, initial.metric);
        const mode = select('Cómputo', { continuous: 'Continuo', cumulative: 'Acumulado' }, initial.mode);
        const below = decimal('Tolerancia inferior', initial.permitted_below, 0),
            above = decimal('Tolerancia superior', initial.permitted_above, 0);
        const duration = decimal('Duración (h)', initial.duration_hours, Number.MIN_VALUE);
        const window = decimal('Ventana (h)', initial.window_hours ?? '', Number.MIN_VALUE);
        const severity = select('Gravedad', { warning: 'Aviso', error: 'Error' }, response.severity);
        const open = select('Abrir incidencia', { yes: 'Sí', no: 'No' }, response.open_incident ? 'yes' : 'no');
        const recovery = decimal(
            'Recuperación (min)',
            String(response.recovery_minutes),
            0,
            defaults.max_duration_minutes,
        );
        const title = { ...text('Título opcional', response.title ?? '', 255), optional: true };
        const fields = [kind, position, mode, below, above, duration, severity, open, recovery, title];
        const spec = local(
            `Regla · ${step.name}`,
            fields,
            () => {
                if (index !== undefined) step.rules.splice(index, 1);
                step.rules.splice(Number(position.value) - 1, 0, {
                    response: {
                        severity: severity.value,
                        open_incident: open.value === 'yes',
                        recovery_minutes: Number(recovery.value),
                        title: title.value || null,
                    },
                    metric: kind.value,
                    mode: mode.value,
                    permitted_below: below.value,
                    permitted_above: above.value,
                    duration_hours: duration.value,
                    window_hours: mode.value === 'cumulative' ? window.value : null,
                });
            },
            () => {
                if (mode.value === 'cumulative' && Number(window.value) < Number(duration.value))
                    throw Error('La ventana debe cubrir la duración.');
                if (!Number.isInteger(Number(recovery.value)))
                    throw Error('La recuperación se expresa en minutos enteros.');
            },
        );
        const updateWindow = () => {
            if (mode.value === 'cumulative' && !fields.includes(window)) fields.push(window);
            if (mode.value === 'continuous' && fields.includes(window)) fields.pop();
        };
        updateWindow();
        spec.advance = async (field) => {
            if (field === mode) updateWindow();
        };
        return spec;
    });
}
function remove(label: string, apply: () => void) {
    return edit('plans', () => local('Quitar del borrador', [select('Quitar', { yes: label })], apply));
}
const ruleText = (r: Rule) =>
    `${metric(r.metric)}  −${r.permitted_below} / +${r.permitted_above} · ${r.duration_hours ? r.duration_hours + ' h' : 'indica duración'}${r.window_hours ? ' en ' + r.window_hours + ' h' : ' continuas'} · ${r.response.severity === 'warning' ? 'Aviso' : 'Error'}${r.response.open_incident === false ? '' : ' con incidencia'}`;
const duration = (s: Step) => (s.duration_days ? `${s.duration_days} días` : 'Hasta finalizar');
function publish(draft: Draft) {
    return edit('plans', (api) => {
        const { steps, plan, chamber, revision } = draft;
        if (!steps.length || steps.length > 1000) throw Error('El plan necesita de 1 a 1000 etapas.');
        const context: Detail[] = [{ label: 'Destino', text: chamber ? api.chamber(chamber) : `Plan #${plan}` }];
        if (draft.origin) context.push({ label: 'Copia de', text: draft.origin });
        for (const [i, s] of steps.entries()) {
            if ((s.duration_days === null) !== (i === steps.length - 1))
                throw Error(`${s.name}: solo la última etapa debe quedar sin duración.`);
            if (s.rules.length > 100 || new Set(s.rules.map((r) => r.metric)).size !== 2)
                throw Error(`${s.name}: se requieren reglas de temperatura y humedad (máximo 100).`);
            if (s.rules.some((r) => !r.duration_hours)) throw Error(`${s.name}: indica la duración de cada regla.`);
            context.push(
                section(`${i + 1} · ${s.name}`),
                { label: duration(s), text: limits(s) },
                ...s.rules.map((r) => ({ text: ruleText(r) })),
            );
        }
        const title = text('Título', draft.title, 255);
        const spec = change(
            api,
            `Publicar versión ${revision + 1}`,
            draftTarget(draft),
            [title],
            () => ({ title: title.value, expected_revision: plan ? revision : undefined, steps }),
            context,
        );
        if (draft.origin) spec.fields.at(-1)!.value = `Copia de ${draft.origin}`;
        return spec;
    });
}
export async function editor(api: Api, page: DraftPage): Promise<Sheet> {
    if (!api.can('plans')) throw Error('Sin permiso para editar planes.');
    const target = draftTarget(page);
    const existing = api.planDraft(target);
    const [draft, defaults] = await Promise.all([
        existing ?? begin(api, page),
        api.get<PlanDefaults>('/alert-conditions'),
    ]);
    const { steps, chamber, revision } = draft;
    const fixed = api.chambers.some((c) => c.id === chamber && c.code === initialRoom);
    if (fixed) {
        steps.splice(0, steps.length, {
            name: 'Salado',
            duration_days: null,
            ...defaults.salting_limits,
            rules: steps[0]?.rules ?? structuredClone(defaults.plan_rules),
        });
    }
    const rows: Row[] = [];
    for (const [i, s] of steps.entries()) {
        const target = stage(draft, defaults, i);
        rows.push({
            ...line(`step:${i}`, `${i + 1}  ${s.name} · ${limits(s)}`, fixed ? undefined : target, [
                section(s.name),
                { label: 'Duración', text: duration(s) },
                { label: 'Consigna', text: limits(s) },
                ...s.rules.map((r) => ({ text: ruleText(r) })),
            ]),
            tone: 'accent',
            indicator: { value: duration(s) },
            keys: fixed
                ? [key('d', 'Añadir regla', rule(s, defaults))]
                : [
                      key('e', 'Editar etapa', target),
                      key('d', 'Añadir regla', rule(s, defaults)),
                      key(
                          'x',
                          'Quitar etapa',
                          remove(s.name, () => steps.splice(i, 1)),
                      ),
                  ],
        });
        for (const [j, r] of s.rules.entries()) {
            const target = rule(s, defaults, j);
            rows.push({
                ...line(`rule:${i}:${j}`, `  ╰─ ${ruleText(r)}`, target),
                tone: r.metric === 'temperature' ? 'temperature' : 'humidity',
                keys: [
                    key('e', 'Editar regla', target),
                    key(
                        'x',
                        'Quitar regla',
                        remove(ruleText(r), () => s.rules.splice(j, 1)),
                    ),
                ],
            });
        }
    }
    const keys = [key('p', fixed ? 'Guardar reglas' : 'Publicar', publish(draft))];
    if (!fixed) {
        rows.push(line('new', '＋ Añadir etapa', stage(draft, defaults)));
        keys.unshift(key('a', 'Añadir etapa', stage(draft, defaults)));
    }
    if (existing)
        keys.push(
            key(
                'w',
                'Descartar borrador',
                edit('plans', () => ({
                    title: 'Descartar borrador local',
                    fields: [select('Borrador', { discard: draft.title })],
                    local: 'discard',
                    submit: async () => ({ local: true, discard: true }),
                })),
            ),
        );
    return {
        title: `▤ Borrador · ${chamber ? api.chamber(chamber) : draft.title}${draft.origin ? ' · ' + draft.origin : ''}`,
        rows,
        stats: [
            stat('Destino', chamber ? api.chamber(chamber) : `Plan #${draft.plan}`),
            stat('Versión', draft.baseRevision ? `v${draft.baseRevision} → v${revision + 1}` : `v${revision + 1}`),
            stat('Etapas', steps.length),
            stat(
                'Reglas',
                steps.reduce((n, s) => n + s.rules.length, 0),
            ),
        ],
        keys,
        draft,
    };
}
