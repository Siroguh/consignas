import { expect, spyOn, test } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createTestRenderer } from '@opentui/core/testing';
import { Api, type Query } from '../src/api';
import { assign } from '../src/catalogue';
import { analysisKeys } from '../src/diagnostics';
import { lotHistory } from '../src/history';
import { App } from '../src/index';
import { Form, prepare, recovery } from '../src/operations';
import { chamberRules, editor, planKeys } from '../src/plans';
import { editMovement, incidentKeys, manualKeys } from '../src/production';
import { Terminal } from '../src/terminal';
import { load, series, type Page, type Shortcut, type Target } from '../src/views';

const sensor = { id: 7, name: 'Sonda', metric: 'temperature' };
function client(read: (path: string, query: Query) => unknown, writable = false) {
    const writes: { path: string; body: unknown; method: string }[] = [];
    const api = {
        chambers: [1, 2, 3].map((id) => ({ id, name: `Cámara ${id}`, kind: 'chamber' })),
        chamber: (id: number) => `Cámara ${id}`,
        can: () => writable,
        operator: { can_write_production: writable },
        get: async (path: string, query: Query = {}) => structuredClone(read(path, query)),
        cursor: Api.prototype.cursor,
        send: async (path: string, body: object, _: string, method = 'POST') => {
            writes.push({ path, body: JSON.parse(JSON.stringify(body)), method });
            return { saved: true };
        },
    } as unknown as Api;
    return { api, writes };
}
const shortcut = (item: { keys?: Shortcut[] }, key: string) => item.keys!.find((k) => k.key === key)!.target;
async function open(api: Api, target: Target) {
    if (!('load' in target)) throw Error(`Expected a history page, got ${target.kind}`);
    return target.load(api);
}
async function submit(api: Api, target: Target, ...values: (string | undefined)[]) {
    if (target.kind !== 'edit' && target.kind !== 'query') throw Error('Expected a form');
    const form = new Form(await target.prepare(api));
    while (!form.reviewing) {
        form.current.value = values[form.index] ?? form.current.value;
        await form.advance();
    }
    return form.confirm();
}

test('la 102 muestra la consigna fija sin atajos de aplicación, retirada ni edición', async () => {
    const code = 'villarroya-01-01-102';
    const state = {
        mode: 'fixed',
        applied: { temperature_min: '1', temperature_max: '3', humidity_min: '80', humidity_max: '100' },
    };
    const { api } = client((path) => {
        if (path === '/occupancy')
            return { chambers: [{ id: 1, code, name: 'Salado', sensors: [], lots: [], state, quantity: '10' }] };
        if (path.endsWith('/conditions')) return { processing: null };
        return { data: [] };
    }, true);
    api.chambers[0]!.code = code;
    const room = await load(api, { kind: 'room', id: 1 });
    expect(JSON.stringify(room.stats)).toContain('Fija de salado');
    expect(JSON.stringify(room.rows)).toContain('1–3 °C  80–100 %');
    for (const page of [room, await load(api, { kind: 'setpoints', id: 1 })]) {
        expect(page.keys?.some((k) => ['a', 'c', 'x', 'X'].includes(k.key))).toBe(false);
    }
    expect(planKeys(api, 1, 7).some((k) => k.key === 'e')).toBe(false);
    expect(shortcut({ keys: planKeys(api, 1) }, 'd')).toMatchObject({ kind: 'draft', chamber: 1 });
});

test('en el plan de salado r actualiza y d abre las alertas con la revisión visible', async () => {
    const code = 'villarroya-01-01-102';
    const salting_limits = { temperature_min: '1', temperature_max: '3', humidity_min: '80', humidity_max: '100' };
    const state = { mode: 'fixed', applied: salting_limits };
    const version = {
        plan_id: 7,
        revision: 1,
        title: 'Salado',
        steps: [{ id: 14, name: 'Salado', duration_days: null, ...salting_limits, rules: [] }],
    };
    let revision = 1;
    let reads = 0;
    const { api, writes } = client((path) => {
        if (path === '/occupancy')
            return {
                as_of: '2026-01-01T10:00:00Z',
                quantity: '10',
                chambers: [{ id: 1, name: 'Cámara 1', code, quantity: '10', sensors: [], lots: [], state }],
            };
        if (path.endsWith('/conditions')) return { processing: null };
        if (path.endsWith('/setpoint')) return { state };
        if (path === '/alert-conditions') return { salting_limits, plan_rules: [] };
        if (path === '/chambers/1/plan') {
            reads++;
            return { plan: { id: 7 }, current_version: { ...version, revision } };
        }
        if (path === '/plans/7')
            return { data: { chamber_id: 1 }, current_revision: revision, current_version: { ...version, revision } };
        throw Error(path);
    }, true);
    api.chambers[0]!.code = code;
    Object.assign(api, {
        connect: async () => {},
        favorites: () => new Set(),
        close: () => {},
        pending: () => null,
        planDraft: () => undefined,
    });
    const ui = await createTestRenderer({ width: 140, height: 36 });
    try {
        new App(api, new Terminal(ui.renderer));
        ui.mockInput.pressKey('2');
        await ui.waitForFrame((f) => f.includes('Cámara 1'));
        ui.mockInput.pressEnter();
        await ui.waitForFrame((f) => f.includes('CONTROL CLIMÁTICO'));
        ui.mockInput.pressKey('p');
        await ui.waitForFrame((f) => f.includes('Alertas por lote en salado'));
        const stale = shortcut(await load(api, { kind: 'plan', id: 1 }), 'd');
        if (stale.kind !== 'draft') throw Error('Se esperaba el borrador de reglas');
        revision = 2;
        await expect(editor(api, stale)).rejects.toThrow('El plan ha cambiado');
        const before = reads;
        ui.mockInput.pressKey('r');
        await ui.waitForFrame((f) => reads > before && f.includes('Alertas por lote en salado'));
        ui.mockInput.pressKey('d');
        await ui.waitForFrame((f) => f.includes('Guardar reglas'));
        expect(writes).toHaveLength(0);
    } finally {
        await ui.dispose();
    }
});

test('la recepción no pide destino y el reparto posterior permite conservar un resto exacto en 102', async () => {
    const quantity = '9007199254740993';
    const { api, writes } = client((path) => {
        if (path === '/lots/5')
            return {
                data: { id: 5, code: 'L-5', initial_quantity: quantity, created_on: '2025-01-01' },
                unfinished_quantity: quantity,
                history_knowledge: { gaps: [] },
                route_revision: 1,
                intake: {
                    status: 'pending',
                    destination_id: null,
                    pending_portion_id: 11,
                    due_on: '2025-01-16',
                    received_on: '2025-01-01',
                    revision: 0,
                },
            };
        throw Error(path);
    }, true);
    Object.assign(api, {
        portions: async () => [
            { id: 11, chamber_id: 1, quantity, occurred_on: '2025-01-01', parent_id: null, finished: false },
        ],
    });
    const form = new Form(await prepare(api, { kind: 'receive' }));
    for (const value of ['L-5', quantity, '2025-01-01', 'Recepción']) {
        form.current.value = value;
        await form.advance();
    }
    expect(form.reviewing).toBe(true);
    await form.confirm();
    expect(writes[0]).toEqual({
        method: 'POST',
        path: '/lots',
        body: { code: 'L-5', quantity, occurred_on: '2025-01-01', reason: 'Recepción' },
    });
    const page = await load(api, { kind: 'lot', id: 5 });
    const target = shortcut(
        page.rows.find((row) => row.id === 'portion11')!,
        'm',
    );
    await expect(submit(api, target, '2025-01-15')).rejects.toThrow('2025-01-16');
    await expect(submit(api, target, '2025-01-16', '2', '2', '10', '2')).rejects.toThrow('ya está');
    await expect(submit(api, target, '2025-01-16', '2', '2', quantity)).rejects.toThrow('suficientes');
    await submit(api, target, '2025-01-16', '2', '2', '9007199254740900', '3', '60', 'Traslado');
    expect(writes[1]).toEqual({
        method: 'POST',
        path: '/lot-portions/11/distributions',
        body: {
            expected_route_revision: 1,
            occurred_on: '2025-01-16',
            allocations: [
                { destination_id: 2, quantity: '9007199254740900' },
                { destination_id: 3, quantity: '60' },
            ],
            reason: 'Traslado',
        },
    });
    await submit(api, shortcut(page, 'c'), '2025-01-02', 'Albarán');
    expect(writes[2]?.body).toEqual({
        expected_revision: 0,
        expected_route_revision: 1,
        received_on: '2025-01-02',
        reason: 'Albarán',
    });
});

test('un reparto total propone el resto y permite elegir la nueva referencia en caso de empate', async () => {
    const { api, writes } = client((path) => {
        if (path === '/lots/5')
            return {
                data: { id: 5, code: 'L-5', created_on: '2025-01-01', initial_quantity: '100' },
                unfinished_quantity: '100',
                history_knowledge: { gaps: [] },
                route_revision: 4,
                intake: { status: 'partial', destination_id: null, pending_portion_id: 17, due_on: '2025-01-16' },
            };
        if (path.includes('reference-choices')) return [6, 7];
        return { data: { code: path } };
    }, true);
    Object.assign(api, {
        portions: async () => [
            { id: 17, chamber_id: 1, quantity: '80', occurred_on: '2025-01-20', parent_id: 11, finished: false },
        ],
    });
    const page = await load(api, { kind: 'lot', id: 5 });
    const target = shortcut(
        page.rows.find((row) => row.id === 'portion17')!,
        'm',
    );
    await expect(submit(api, target, '2025-01-19')).rejects.toThrow('2025-01-20');
    await submit(api, target, '2025-01-22', '2', '3', '25', '2', undefined, '7', 'Traslado');
    expect(writes[0]?.body).toMatchObject({
        next_reference_lot_id: 7,
        allocations: [
            { destination_id: 3, quantity: '25' },
            { destination_id: 2, quantity: '55' },
        ],
    });
});

test('new stages use rules and response defaults supplied by the API', async () => {
    const plan_rules = ['temperature', 'humidity'].map((metric) => ({
        metric,
        mode: 'continuous',
        permitted_below: '0',
        permitted_above: '0',
        duration_hours: '0.5',
        response: { severity: 'warning', open_incident: false, recovery_minutes: 15, title: 'Revisar' },
        window_hours: null,
    }));
    const { api, writes } = client((path) => {
        expect(path).toBe('/alert-conditions');
        return {
            plan_rules,
            max_duration_minutes: 525600,
            salting_limits: { temperature_min: '1', temperature_max: '3', humidity_min: '80', humidity_max: '100' },
        };
    }, true);
    Object.assign(api, { planDraft: () => undefined });
    const page = await editor(api, { kind: 'draft', chamber: 2 });
    await submit(api, shortcut(page, 'a'), 'Secado', '1', '', '3', '7', '60', '80');
    Object.assign(api, { planDraft: () => page.draft });
    const saved = await editor(api, { kind: 'draft', chamber: 2 });
    await submit(api, shortcut(saved, 'p'), 'Inicio', 'Alta');
    expect(writes[0]?.body).toMatchObject({
        steps: [{ rules: plan_rules }],
    });
    api.chambers[0]!.code = 'villarroya-01-01-102';
    Object.assign(api, { planDraft: () => undefined });
    const salting = await editor(api, { kind: 'draft', chamber: 1 });
    expect(salting.rows[0]!.keys?.map((k) => k.key)).toEqual(['d']);
    expect(salting.keys?.map((k) => k.key)).toEqual(['p']);
    await submit(api, shortcut(salting, 'p'), 'Salado', 'Alertas');
    expect(writes[1]?.body).toMatchObject({
        steps: [{ name: 'Salado', duration_days: null, humidity_min: '80', rules: plan_rules }],
    });
});

test('a chamber rule edit publishes the complete set with its original revision and independent response', async () => {
    const path = '/chambers/2/alert-rule-versions';
    const gap = {
        key: 'gap',
        metric: 'temperature',
        condition: 'missing',
        duration_minutes: 15,
        response: { severity: 'warning', open_incident: false, recovery_minutes: 0, title: null },
    };
    const { api, writes } = client(
        (p) =>
            p === path
                ? { data: [{ revision: 3, effective_at: '2026-12-01T10:00:00Z', rules: [gap] }] }
                : {
                      conditions: [
                          { key: 'missing', limits: [] },
                          { key: 'above', limits: ['maximum'] },
                      ],
                      max_duration_minutes: 525600,
                  },
        true,
    );
    const page = await open(api, chamberRules(2));
    await submit(
        api,
        shortcut(page, 'n'),
        'peak',
        'temperature',
        '7',
        'above',
        '',
        '9.5',
        '10',
        '30',
        'error',
        'yes',
        '5',
        'Revisar',
        'Nueva regla',
    );
    expect(writes[0]).toEqual({
        method: 'POST',
        path,
        body: {
            expected_revision: 3,
            reason: 'Nueva regla',
            rules: [
                gap,
                {
                    key: 'peak',
                    metric: 'temperature',
                    sensor_id: 7,
                    condition: 'above',
                    minimum: null,
                    maximum: '9.5',
                    duration_minutes: 10,
                    window_minutes: 30,
                    response: { severity: 'error', open_incident: true, recovery_minutes: 5, title: 'Revisar' },
                },
            ],
        },
    });
    await submit(api, shortcut(page.rows[0]!, 'x'), 'Desactivar');
    expect(writes[1]?.body).toEqual({ expected_revision: 3, rules: [], reason: 'Desactivar' });
});

test('a reader with a pending command can use keyboard, mouse and the command palette to inspect lot history', async () => {
    const { api, writes } = client((path) => {
        if (path === '/lots/5')
            return {
                data: { code: 'L-5', id: 5, created_on: '2025-01-01', initial_quantity: '10' },
                unfinished_quantity: '10',
                history_knowledge: { gaps: [] },
            };
        if (path === '/lots/5/revisions') return { data: [{ id: null, revision: 0, code: 'Original' }] };
        if (path === '/lots/5/revisions/0') return { revision: 0, reason: 'Recepción inicial' };
        throw Error(path);
    });
    Object.assign(api, {
        connect: async () => {},
        favorites: () => new Set(),
        close: () => {},
        pending: () => ({ path: '/lots' }),
        lookup: async () => ({ id: 5 }),
        portions: async () => [],
    });
    const ui = await createTestRenderer({ width: 140, height: 36, useMouse: true });
    try {
        const app = new App(api, new Terminal(ui.renderer));
        await app.start('L-5');
        await ui.waitForFrame((f) => f.includes('L-5'));
        ui.mockInput.pressKey('p', { ctrl: true });
        const commands = await ui.waitForFrame((f) => f.includes('Trazabilidad e historial'));
        expect(commands).not.toContain('Editar lote');
        await ui.mockInput.typeText('trazabilidad');
        ui.mockInput.pressEnter();
        const frame = await ui.waitForFrame((f) => f.includes('Revisiones del lote'));
        const lines = frame.split('\n'),
            y = lines.findIndex((l) => l.includes('Revisiones del lote'));
        const x = lines[y]!.indexOf('Revisiones') + 4;
        await ui.mockMouse.click(x, y);
        await ui.flush();
        await ui.mockMouse.click(x, y);
        await ui.waitForFrame((f) => f.includes('Original'));
        ui.mockInput.pressEnter();
        await ui.waitForFrame((f) => f.includes('Recepción inicial'));
        expect(writes).toHaveLength(0);
    } finally {
        await ui.dispose();
    }
});

test('2, Enter, c explains read-only access and opens the applied limits after a permissions refresh', async () => {
    const state = {
        mode: 'manual',
        reference_lot_id: 5,
        active_manual_id: 11,
        nominal: { temperature_min: '8', temperature_max: '12', humidity_min: '60', humidity_max: '75' },
        applied: { temperature_min: '9', temperature_max: '11', humidity_min: '65', humidity_max: '70' },
    };
    const { api, writes } = client((path) => {
        if (path === '/occupancy')
            return {
                as_of: '2026-01-01T10:00:00Z',
                quantity: '10',
                chambers: [
                    {
                        id: 1,
                        name: 'Cámara 1',
                        quantity: '10',
                        sensors: [],
                        state,
                        lots: [{ id: 5, code: 'L-5', age_days: 1, quantity: '10' }],
                    },
                ],
            };
        if (path === '/chambers/1/conditions') return { processing: null };
        if (path === '/chambers/1/setpoint') return { revision: 3, state };
        throw Error(path);
    });
    Object.assign(api, {
        connect: async () => {},
        can: Api.prototype.can,
        favorites: () => new Set(),
        close: () => {},
        pending: () => null,
    });
    const ui = await createTestRenderer({ width: 120, height: 32 });
    try {
        const terminal = new Terminal(ui.renderer);
        new App(api, terminal);
        ui.mockInput.pressKey('2');
        await ui.waitForFrame((f) => f.includes('Cámara 1'));
        ui.mockInput.pressEnter();
        await ui.waitForFrame((f) => f.includes('CONTROL CLIMÁTICO'));
        ui.mockInput.pressKey('c');
        await ui.waitForFrame((f) => f.includes('permiso de escritura en producción'));
        api.operator!.can_write_production = true;
        ui.mockInput.pressKey('r');
        await ui.waitForFrame((f) => f.includes('Consigna manual'));
        ui.mockInput.pressKey('c');
        await ui.waitForFrame((f) => f.includes('Temperatura mínima'));
        expect(terminal.input.value).toBe('9');
        expect(writes).toHaveLength(0);
    } finally {
        await ui.dispose();
    }
});

test('aplicar la consigna consulta el paso de esa fecha y solo escribe al aplicar', async () => {
    const { api, writes } = client((path, q) => {
        if (path.endsWith('/setpoint')) return { on: '2026-12-15', state: { mode: 'pending', applied: null } };
        expect(path).toBe('/chambers/1/setpoint-confirmations/create');
        expect(q.applied_on).toBe('2026-12-12');
        return {
            revision: 4,
            step_id: 33,
            nominal: { temperature_min: '3', temperature_max: '3', humidity_min: '75', humidity_max: '80' },
        };
    }, true);
    const target = shortcut({ keys: manualKeys(1) }, 'a');
    if (target.kind !== 'edit') throw Error('Expected a form');
    const form = new Form(await target.prepare(api));
    expect(form.title).toContain('Aplicar consigna del plan');
    form.current.value = '2026-12-12';
    await form.advance();
    expect(writes).toHaveLength(0);
    expect(form.submitLabel).toBe('Aplicar');
    expect(JSON.stringify(form.lines)).not.toMatch(/confirm/i);
    await form.confirm();
    expect(writes).toEqual([
        {
            path: '/chambers/1/setpoint-confirmations',
            method: 'POST',
            body: { expected_revision: 4, step_id: 33, applied_on: '2026-12-12' },
        },
    ]);
});

test('x retira únicamente la consigna vigente sin elegir un ajuste del historial', async () => {
    const { api, writes } = client((path) => {
        expect(path).toBe('/chambers/1/setpoint');
        return { revision: 9, on: '2026-03-10', state: { mode: 'manual', active_manual_id: 14 } };
    }, true);
    await submit(api, shortcut({ keys: manualKeys(1) }, 'x'));
    expect(writes).toEqual([
        {
            path: '/chambers/1/manual-setpoint-withdrawals',
            method: 'POST',
            body: {
                manual_id: 14,
                expected_revision: 9,
                ends_on: '2026-03-10',
                reason: 'Retirada de la consigna manual',
            },
        },
    ]);
});

test('a now empty chamber accepts a historical adjustment and an earlier withdrawal', async () => {
    const { api, writes } = client(
        (path) =>
            path.endsWith('/setpoint')
                ? { revision: 9, on: '2026-03-10', state: { mode: 'empty', applied: null } }
                : {
                      data: [
                          { id: 5, starts_on: '2026-03-01', ending: { effective_on: '2026-03-06' }, reason: 'Ajuste' },
                      ],
                  },
        true,
    );
    const menu = { keys: manualKeys(1) };
    await submit(api, shortcut(menu, 'c'), '4', '6', '50', '80', '2026-03-01', '2026-03-06', 'Ajuste');
    await submit(api, shortcut(menu, 'X'), '5', '2026-03-05', 'Retirada');
    expect(writes[0]?.body).toMatchObject({
        expected_revision: 9,
        starts_on: '2026-03-01',
        ends_on: '2026-03-06',
        reason: 'Ajuste',
    });
    expect(writes[1]?.body).toEqual({ expected_revision: 9, manual_id: 5, ends_on: '2026-03-05', reason: 'Retirada' });
});

test('paginating operations does not restart exhausted setpoints', async () => {
    const queries: Query[] = [];
    const { api } = client((_, q) => {
        queries.push(q);
        return {
            operations: [{ id: 7 }],
            setpoints: [],
            next_before_command: q.before_command ? null : 7,
            next_before_setpoint: null,
        };
    });
    const menu = await open(api, lotHistory(5, true));
    const trace = await open(api, menu.rows[0]!.target!);
    await open(api, trace.rows.find((r) => r.id === 'commands')!.target!);
    expect(queries[1]).toEqual({ before_command: 7, before_setpoint: 0 });
});

test('combined incident filters keep negative evidence, lot and chamber across pages', async () => {
    const queries: Query[] = [];
    const { api, writes } = client((_, q) => {
        if (!q.limit) queries.push(q);
        return { data: [], next_before: q.before ? null : 32 };
    });
    Object.assign(api, {
        lookup: async (code: string) => {
            expect(code).toBe('L-5');
            return { id: 5 };
        },
    });
    const first = await load(api, { kind: 'incidents', filter: 'Todas' });
    const result = await submit(api, shortcut(first, 'g'), 'ended', 'closed', 'no', '2', 'L-5');
    if (!('navigate' in result) || result.navigate.kind !== 'incidents') throw Error('Expected incidents');
    const filtered = await load(api, result.navigate);
    const next = filtered.rows.find((r) => r.id === 'more')!.target!;
    if (next.kind !== 'incidents') throw Error('Expected next page');
    await load(api, next);
    const criteria = {
        lot_id: 5,
        chamber_id: 2,
        fact_status: 'ended',
        status: 'closed',
        new_evidence_since_closure: false,
    };
    expect(queries.slice(1)).toEqual([
        { ...criteria, before: undefined },
        { ...criteria, before: 32 },
    ]);
    expect(writes).toHaveLength(0);
});

test('quantity corrections follow full transfers and can change a partial that would exceed stock', async () => {
    const { api, writes } = client((path) => {
        if (path === '/lots/5')
            return {
                data: { code: 'L-5', initial_quantity: '10', created_on: '2025-01-01', revision: 2 },
                route_revision: 7,
                history_knowledge: { gaps: [] },
                unfinished_quantity: '10',
                intake: {
                    movement_id: 11,
                    status: 'transferred',
                    chamber_id: 1,
                    destination_id: 2,
                    due_on: '2025-01-16',
                },
            };
        if (path === '/lots/5/route')
            return {
                route_revision: 7,
                movements: [
                    {
                        movement_id: 11,
                        input_portion_id: 1,
                        outputs: [{ id: 2, branch: 'moved', quantity: '10', chamber_id: 2 }],
                    },
                    {
                        movement_id: 12,
                        input_portion_id: 2,
                        status: 'corrected',
                        quantity: '10',
                        destination_id: 3,
                        occurred_on: '2025-01-17',
                        revision: 0,
                        outputs: [{ id: 3, branch: 'moved', quantity: '10', chamber_id: 3 }],
                    },
                    {
                        movement_id: 13,
                        input_portion_id: 3,
                        status: 'corrected',
                        quantity: '5',
                        destination_id: 2,
                        occurred_on: '2025-01-18',
                        revision: 1,
                        outputs: [
                            { id: 4, branch: 'moved', quantity: '5', chamber_id: 2 },
                            { id: 5, branch: 'remainder', quantity: '5', chamber_id: 3 },
                        ],
                    },
                ],
            };
        throw Error(path);
    }, true);
    Object.assign(api, { portions: async () => [] });
    const target = shortcut(await load(api, { kind: 'lot', id: 5 }), 't');
    await expect(submit(api, target, '4', 'keep', 'Recuento')).rejects.toThrow('Movimiento #13');
    await submit(api, target, '7', 'keep', 'Recuento');
    expect(writes).toEqual([
        {
            path: '/lots/5/quantity',
            method: 'PATCH',
            body: { initial_quantity: '7', expected_revision: 2, expected_route_revision: 7, reason: 'Recuento' },
        },
    ]);
    await submit(
        api,
        target,
        '4',
        'edit',
        undefined,
        undefined,
        undefined,
        '4',
        undefined,
        undefined,
        undefined,
        undefined,
        '2',
        undefined,
        'Ajustar parcial',
    );
    expect(writes[1]?.body).toMatchObject({
        initial_quantity: '4',
        descendants: [
            { movement_id: 12, definition: { quantity: '4' } },
            { movement_id: 13, definition: { quantity: '2' } },
        ],
    });
});

test('deleting an incident and renaming an active template use the relevant revision', async () => {
    const template = { id: 9, code: 'BASE', name: 'Base', chamber_id: null, name_revision: 3 };
    const { api, writes } = client(() => ({ data: template, current_revision: 7 }), true);
    Object.assign(api, {
        pages: async () => [
            template,
            { ...template, id: 10, archived_at: '2025-01-01' },
            { ...template, id: 11, chamber_id: 1 },
        ],
        planDraft: () => undefined,
    });
    const list = await load(api, { kind: 'plans', archived: true });
    expect(list.rows.map((r) => r.keys?.some((k) => k.key === 't'))).toEqual([true, false, false]);
    await submit(api, shortcut(list.rows[0]!, 't'), 'Reserva', 'Etiqueta');
    const keys = incidentKeys({
        id: 4,
        title: 'Duplicada',
        description: 'Doble',
        revision: 2,
        occurred_on: '2025-01-01',
        status: 'open',
        origin: 'automatic',
    });
    await submit(api, shortcut({ keys }, 'x'), 'Duplicada');
    expect(writes).toEqual([
        { path: '/plans/9', method: 'PATCH', body: { name: 'Reserva', expected_revision: 3, reason: 'Etiqueta' } },
        { path: '/incidents/4', method: 'DELETE', body: { expected_revision: 2, reason: 'Duplicada' } },
    ]);
});

test('direct plan copies respect drafts and submit only the source and reason', async () => {
    const { api, writes } = client(() => {}, true);
    let draft = true;
    Object.assign(api, {
        pages: async () => [{ id: 9, code: 'BASE', name: 'Base', chamber_id: null }],
        planDraft: (path: string) => draft && path === '/chambers/2/plan',
    });
    const list = await load(api, { kind: 'plans', copyTo: 2 });
    const copy = shortcut(list.rows[0]!, 'c');
    await expect(submit(api, copy, 'Arranque')).rejects.toThrow('borrador');
    draft = false;
    await submit(api, copy, 'Arranque');
    expect(writes).toEqual([
        { path: '/chambers/2/plan', method: 'POST', body: { source_plan_id: 9, reason: 'Arranque' } },
    ]);
});

test('a pending correction survives restart and needs explicit review before a stale revision is rejected', async () => {
    const previous = process.env.XDG_STATE_HOME;
    const dir = mkdtempSync(join(tmpdir(), 'consignas-test-'));
    process.env.XDG_STATE_HOME = dir;
    const request = spyOn(globalThis, 'fetch');
    const connect = () => {
        const api = new Api('http://localhost/api', 'test');
        api.operator = {
            workspace: 'terminal',
            can_write_production: true,
            can_write_catalogue: true,
            can_write_plans: true,
        };
        return api;
    };
    let api = connect();
    try {
        const before = { occurred_on: '2025-01-03', destination_id: 2, quantity: '10', status: 'corrected' };
        const changes = [
            {
                movement_id: 7,
                expected_revision: 2,
                input: { portion_id: 3, chamber_id: 1 },
                before,
                after: { ...before, quantity: '8' },
                outputs: [],
            },
        ];
        request
            .mockRejectedValueOnce(Error('offline'))
            .mockResolvedValueOnce(Response.json({ review_required: true, changes }))
            .mockResolvedValueOnce(Response.json({}, { status: 409 }));
        await expect(
            api.send(
                '/movements/7',
                { expected_revision: 2, expected_route_revision: 4, quantity: '8', reason: 'Recuento' },
                'Recuento',
                'PATCH',
            ),
        ).rejects.toThrow('Sin confirmar');
        const pending = api.pending()!;
        api.close();
        api = connect();
        expect(api.pending()).toEqual(pending);
        const result = await api.retry(api.pending()!);
        expect(request.mock.calls[1]![1]).toMatchObject({ method: 'PATCH', body: pending.body });
        if (!('review' in result)) throw Error('Expected review');
        expect(api.pending()).toBeNull();
        expect(request).toHaveBeenCalledTimes(2);
        expect(recovery(result.review, api, true).find((l) => l.label === 'Después')?.text).toContain('8 ud');
        expect(JSON.parse(result.review.body)).toEqual({ ...JSON.parse(pending.body), reviewed_changes: changes });
        await expect(api.submit(result.review)).rejects.toMatchObject({ status: 409 });
        expect(api.pending()).toBeNull();
    } finally {
        api.close();
        request.mockRestore();
        if (previous === undefined) delete process.env.XDG_STATE_HOME;
        else process.env.XDG_STATE_HOME = previous;
        rmSync(dir, { recursive: true });
    }
});

test('leaving a grouped edit discards its changes and publication requires a confirmed saved revision', async () => {
    const content = {
        code: 'L-5',
        received_on: '2025-01-01',
        quantity: '10',
        destination_id: 2,
        current_confirmed: true,
        movements: [
            {
                input: 'intake',
                quantity: '6',
                destination_id: 3,
                occurred_on: '2025-01-20',
                position_confirmation: false,
            },
        ],
        gaps: [],
    };
    const saved = { registration_id: 3, revision: 6, lot_id: null, content };
    const { api, writes } = client((path) => {
        if (path === '/lot-registrations/3') return saved;
        if (path === '/lots/5')
            return {
                data: { code: 'L-5', id: 5, created_on: '2025-01-01', initial_quantity: '10' },
                unfinished_quantity: '10',
                history_knowledge: { gaps: [] },
            };
        throw Error(path);
    }, true);
    Object.assign(api, {
        connect: async () => {},
        favorites: () => new Set(),
        close: () => {},
        pending: () => null,
        lookup: async () => ({ id: 5 }),
        portions: async () => [],
        cursor: async () => [{ ...saved, ...content }],
    });
    const ui = await createTestRenderer({ width: 140, height: 36, useMouse: true });
    try {
        const app = new App(api, new Terminal(ui.renderer));
        await app.start('L-5');
        ui.mockInput.pressKey('h', { shift: true });
        await ui.waitForFrame((f) => f.includes('ALTAS TARDÍAS') && f.includes('Pendiente'));
        ui.mockInput.pressEnter();
        await ui.waitForFrame((f) => f.includes('ALTA #3') && f.includes('Confirmada'));
        ui.mockInput.pressKey('b');
        await ui.waitForFrame((f) => f.includes('EDICIÓN LOCAL'));
        ui.mockInput.pressKey('x');
        await ui.waitForFrame((f) => f.includes('QUITAR MOVIMIENTO'));
        ui.mockInput.pressEnter();
        await ui.waitForFrame((f) => f.includes('Guardar en borrador'));
        ui.mockInput.pressKey('s');
        const draft = await ui.waitForFrame((f) => f.includes('EDICIÓN LOCAL') && f.includes('Borrador'));
        const lines = draft.split('\n');
        const y = lines.findIndex((line) => line.includes('Esc Atrás'));
        await ui.mockMouse.click(lines[y]!.indexOf('Atrás'), y);
        await ui.waitForFrame((f) => f.includes('Confirmada') && !f.includes('EDICIÓN LOCAL'));
        ui.mockInput.pressKey('b');
        await ui.waitForFrame((f) => f.includes('EDICIÓN LOCAL') && f.includes('Confirmada'));
        expect(app.selected?.id).toBe('move:0');
        expect(writes).toHaveLength(0);
    } finally {
        await ui.dispose();
    }
    const batch = await load(api, { kind: 'registrationBatch', id: 3 });
    expect(batch.keys?.map((k) => k.key)).not.toContain('p');
    const stored = await load(api, { kind: 'registration', id: 3 });
    await submit(api, shortcut(stored, 'p'), 'Verificado');
    expect(writes[0]).toMatchObject({
        path: '/lot-registrations/3/publication',
        body: { expected_revision: 6, reason: 'Verificado' },
    });
    content.current_confirmed = false;
    const unconfirmed = await load(api, { kind: 'registration', id: 3 });
    expect(unconfirmed.keys?.map((k) => k.key)).not.toContain('p');
});

test('multiple changes to a partial registration preserve branches, clear orphan inputs and submit one revision', async () => {
    const movements = ['intake', '1:moved', '1:remainder', '2:moved', '3:remainder'].map((input) => ({
        input,
        quantity: null,
        destination_id: null,
        occurred_on: null,
        position_confirmation: false,
    }));
    const { api, writes } = client(
        () => ({
            registration_id: 3,
            revision: 6,
            lot_id: null,
            content: { code: null, received_on: null, current_confirmed: true, movements, gaps: [] },
        }),
        true,
    );
    const page: Page = { kind: 'registrationBatch', id: 3 };
    const move = async (index: number) => (await load(api, page)).rows.find((r) => r.id === `move:${index}`)!;
    await expect(submit(api, shortcut(await move(0), 'o'), '3')).rejects.toThrow('origen');
    await submit(api, shortcut(await move(1), 'o'), '3');
    expect(page.draft!.content.movements.map((m) => m.input)).toEqual([
        'intake',
        '1:remainder',
        '1:moved',
        '3:moved',
        '2:remainder',
    ]);
    await submit(api, shortcut(await move(1), 'x'));
    await submit(api, shortcut(await move(1), 'i'), '1:remainder');
    expect(writes).toHaveLength(0);
    await submit(api, shortcut(await load(api, page), 's'), 'Reparto');
    expect(writes).toHaveLength(1);
    expect(writes[0]).toMatchObject({
        path: '/lot-registrations/3',
        method: 'PATCH',
        body: {
            expected_revision: 6,
            document: {
                current_confirmed: false,
                movements: [
                    { input: 'intake' },
                    { input: '1:remainder' },
                    { input: '1:moved' },
                    { input: '3:moved' },
                    { input: null },
                ],
            },
        },
    });
});

test('mapping publication checks overlaps at microsecond precision, strips database fields and permits explicit unlinking', async () => {
    const end = '2025-01-01T10:00:00.000005Z';
    const previous = {
        chamber_id: 1,
        position: 1,
        starts_at: null,
        ends_at: end,
        certainty: 'confirmed',
        evidence_note: 'Plano',
    };
    const { api, writes } = client(
        (path) =>
            path.endsWith('/7')
                ? { data: sensor, current_mapping_revision: 4 }
                : { intervals: [{ ...previous, id: 55, revision_id: 42 }] },
        true,
    );
    const page: Page = { kind: 'mapping', id: 7 };
    await expect(submit(api, assign(7))).rejects.toThrow('historial temporal');
    const view = () => load(api, page);
    await submit(api, shortcut(await view(), 'a'), '2', '1', '2025-01-01T10:00:00.000004Z', '', 'uncertain', 'Foto');
    await expect(submit(api, shortcut(await view(), 'p'), 'Cambio')).rejects.toThrow('solapan');
    expect(writes).toHaveLength(0);
    await submit(api, (await view()).rows[1]!.target!, undefined, undefined, end);
    await submit(api, shortcut(await view(), 'p'), 'Cambio');
    expect(writes[0]!.body).toEqual({
        expected_revision: 4,
        reason: 'Cambio',
        intervals: [
            previous,
            {
                chamber_id: 2,
                position: 1,
                certainty: 'uncertain',
                starts_at: end,
                ends_at: null,
                evidence_note: 'Foto',
            },
        ],
    });
    await submit(api, shortcut(await view(), 'd'), 'Retirada');
    expect(writes[1]!.body).toEqual({ expected_revision: 4, reason: 'Retirada', intervals: [] });
});

test('a descendant-only correction leaves the root and unchanged input out of the patch', async () => {
    const root = {
        movement_id: 11,
        revision: 2,
        lot_id: 5,
        quantity: '12',
        input_quantity: '12',
        source_chamber_id: 1,
        destination_id: 2,
        occurred_on: '2025-01-02',
        input_portion_id: 8,
        outputs: [{ id: 9, chamber_id: 2, branch: 'moved', quantity: '12' }],
    };
    const child = {
        movement_id: 12,
        revision: 1,
        input_portion_id: 9,
        destination_id: 3,
        occurred_on: '2025-01-03',
        quantity: '10',
        status: 'corrected',
        outputs: [],
    };
    const { api, writes } = client(
        (path) =>
            path === '/occupancy' ? { chambers: [] } : { route_revision: 9, data: root, movements: [root, child] },
        true,
    );
    await submit(api, editMovement(11, 'direct'), '0', '11:moved', 'corrected', '3', '8', '2025-01-03', 'Recuento');
    expect(writes[0]!.body).toEqual({
        expected_revision: 2,
        expected_route_revision: 9,
        reason: 'Recuento',
        reference_choices: [],
        descendants: [
            {
                movement_id: 12,
                expected_revision: 1,
                definition: { status: 'corrected', destination_id: 3, quantity: '8', occurred_on: '2025-01-03' },
            },
        ],
    });
    await submit(api, editMovement(11), undefined, undefined, '2025-01-01', 'keep', 'Fecha');
    expect(writes[1]!.body).toEqual({
        expected_revision: 2,
        expected_route_revision: 9,
        reason: 'Fecha',
        reference_choices: [],
        occurred_on: '2025-01-01',
    });
});

test('a cancelled movement can be redated without reactivating it or cancelling a later correction', async () => {
    const movement = {
        movement_id: 11,
        lot_id: 5,
        revision: 3,
        status: 'cancelled',
        occurred_on: '2025-01-03',
        source_chamber_id: 1,
        input_quantity: '12',
        input_portion_id: 8,
        destination_id: null,
        quantity: null,
        outputs: [{ id: 9, chamber_id: 1, branch: 'restored', quantity: '12' }],
    };
    const { api, writes } = client((path) => {
        if (path === '/lots/5') return { data: { code: 'L-5' }, intake: null };
        if (path === '/lots/5/route')
            return { movements: [movement], route_revision: 10, history_knowledge: { gaps: [] } };
        if (path === '/movements/11') return { data: movement, route_revision: 10 };
        if (path === '/occupancy') return { chambers: [] };
        throw Error(path);
    }, true);
    const route = await load(api, { kind: 'route', id: 5 });
    const redate = shortcut(
        route.rows.find((r) => r.id === '11')!,
        'x',
    );
    await submit(api, redate, '2025-01-02', 'Fecha correcta');
    expect(writes).toEqual([
        {
            path: '/movements/11',
            method: 'PATCH',
            body: {
                expected_revision: 3,
                expected_route_revision: 10,
                occurred_on: '2025-01-02',
                reason: 'Fecha correcta',
                reference_choices: [],
            },
        },
    ]);
    movement.status = 'corrected';
    await expect(submit(api, redate, '2025-01-01', 'Otra fecha')).rejects.toThrow('ha cambiado');
    expect(writes).toHaveLength(1);
});

test('unaligned periods retain invalid summaries, gaps and native statistics without inventing samples', async () => {
    const data = [
        {
            starts_at: '2025-01-01T00:00:00Z',
            ends_at: '2025-01-01T00:05:00Z',
            unit: '°C',
            mean: null,
            minimum: null,
            maximum: null,
            lane: 'history',
            invalid_count: 1,
            sample_count: 1,
            numeric_count: 0,
        },
        {
            starts_at: '2025-01-01T00:10:00Z',
            ends_at: '2025-01-01T00:15:00Z',
            unit: '°C',
            mean: '11',
            minimum: '10',
            maximum: '12',
            lane: 'ha_statistics',
            sample_count: null,
            numeric_count: null,
        },
    ] as const;
    const { api } = client(() => ({ data }));
    const chart = await series(api, sensor, Date.parse('2025-01-01T00:11:00Z'), 10 / 60);
    expect(chart.points).toEqual([data[0], null, data[1]]);
});

test('custom deviations use read-only queries and separate measured and unknown time', async () => {
    const { api, writes } = client((path, q) => {
        expect(path).toBe('/sensors/7/deviations');
        expect(q).toMatchObject({ minimum: '12.5', maximum: '15', duration_hours: '4' });
        return {
            intervals: [],
            episodes: [],
            coverage: { intervals: [] },
            within_range_microseconds: 0,
            measured_outside_microseconds: 3600000000,
            unknown_microseconds: 7200000000,
            uncertain: [],
        };
    });
    const target = analysisKeys(sensor, 0, 3600000).find((k) => k.key === 'a')!.target;
    const result = await submit(api, target, '2025-01-01 10:00', '2025-01-01 13:00', '12,5', '15', '4');
    if (!('navigate' in result)) throw Error('Expected report');
    const report = await open(api, result.navigate);
    expect(report.stats?.slice(1, 3).map((s) => s.value)).toEqual(['1 h', '2 h']);
    expect(writes).toHaveLength(0);
});
