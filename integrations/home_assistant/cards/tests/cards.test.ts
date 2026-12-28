import { strict as assert } from 'node:assert';
import { afterEach, test } from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { Window } from 'happy-dom';
import type { Data, Hass } from '../client.ts';

const browser = new Window({ url: 'https://home.example.test' });
for (const key of [
    'window',
    'document',
    'HTMLElement',
    'HTMLInputElement',
    'HTMLTextAreaElement',
    'HTMLSelectElement',
    'customElements',
    'sessionStorage',
    'CustomEvent',
    'Event',
]) {
    Object.defineProperty(globalThis, key, {
        value: key === 'window' ? browser : Reflect.get(browser, key),
        configurable: true,
    });
}
await import('../cards.ts');

const rooms = [
    { id: 3, name: 'Cámara 102', kind: 'chamber', code: 'villarroya-01-01-102' },
    { id: 30, name: 'Cámara 408', kind: 'chamber', code: 'c408' },
    { id: 38, name: 'Finalizado', kind: 'terminal', code: 'finalizado' },
];
const lot = { id: 7, code: 'L-7', created_on: '2026-10-15', initial_quantity: '555', revision: 2 };
const limits = { temperature_min: '3', temperature_max: '7', humidity_min: '65', humidity_max: '75' };
const rules = ['temperature', 'humidity'].map((metric) => ({
    metric,
    mode: 'continuous',
    permitted_below: '0',
    permitted_above: '0',
    duration_hours: '0.5',
    response: { severity: 'warning', open_incident: false, recovery_minutes: 10, title: 'Vigilar' },
    window_hours: null,
}));
const paths: Record<string, Data> = {
    '/chambers': { data: rooms },
    '/lots': { data: [lot] },
    '/occupancy': { chambers: [] },
    '/lots/7': {
        data: lot,
        route_revision: 5,
        history_knowledge: { revision: 0, gaps: [] },
        intake: {
            status: 'transferred',
            movement_id: 44,
            revision: 1,
            received_on: '2026-10-15',
            due_on: '2026-10-30',
            destination_id: 30,
        },
    },
    '/lots/7/route': {
        route_revision: 5,
        movements: [{ movement_id: 44, quantity: '555', destination_id: 30, occurred_on: '2026-10-30' }],
    },
    '/lots/7/portions': {
        data: [{ id: 14, quantity: '555', chamber_id: 30, occurred_on: '2026-10-30', finished: false }],
    },
    '/chambers/30/setpoint': {
        revision: 8,
        on: '2026-12-15',
        state: {
            mode: 'confirmed',
            applied_at: '2026-12-10T11:00:00Z',
            reference_lot_id: 7,
            reference_created_on: lot.created_on,
            step_id: 102,
            applied: limits,
            nominal: limits,
            next_stage_on: '2026-12-22',
            participants: [{ lot_id: 7, quantity: '555', portion_ids: [14] }],
        },
    },
    '/lot-registrations': { data: [] },
    '/alert-conditions': {
        plan_rules: rules.map((r) => ({ ...r, duration_hours: '' })),
        max_duration_minutes: 525600,
    },
    '/chambers/30/plan': {
        plan: { id: 5 },
        current_version: {
            title: 'Secado',
            revision: 3,
            steps: [
                { id: 101, position: 1, name: 'Inicio', duration_days: 33, ...limits, rules },
                { id: 102, position: 2, name: 'Secado', duration_days: 35, ...limits, rules },
                { id: 103, position: 3, name: 'Final', duration_days: null, ...limits, rules },
            ],
        },
    },
    '/incidents': { data: [{ id: 2, title: 'Desviación', status: 'open', fact_status: 'active', lots: [lot] }] },
    '/incidents/2': {
        data: {
            id: 2,
            title: 'Desviación',
            description: 'Revisar temperatura',
            origin: 'automatic',
            deviation: {
                starts_at: '2026-10-30T00:00:00Z',
                threshold_at: '2026-10-30T08:00:00Z',
                ends_at: '2026-10-30T09:00:00Z',
                active: true,
            },
            status: 'open',
            revision: 3,
            fact_status: 'active',
        },
    },
    '/incidents/2/actions': { data: [] },
};
afterEach(() => {
    document.body.replaceChildren();
    sessionStorage.clear();
});

async function mount(
    name: string,
    respond: (n: number) => Data = () => ({}),
    reads: Record<string, Data | number[]> = {},
    chamber_code = 'c408',
) {
    const writes: Data[] = [];
    const card = document.createElement(`consignas-${name}-card`) as HTMLElement & {
        hass: Hass;
        setConfig(config: Data): void;
    };
    card.setConfig({ entry_id: 'connection', chamber_code });
    card.hass = {
        states: {},
        async callWS<T>(message: Record<string, unknown>) {
            const request = message.service_data as Data;
            assert.equal(message.service, 'request');
            assert.equal(request.config_entry_id, 'connection');
            const path = String(request.path);
            const page = (request.query as Data | undefined)?.page;
            const result =
                request.method === 'GET'
                    ? (reads[`${path}?page=${page}`] ?? reads[path] ?? paths[path])
                    : respond(writes.push(request));
            assert.ok(result, String(request.path));
            return { response: { ok: true, status: 200, result } } as T;
        },
    };
    document.body.append(card);
    await setImmediate();
    const root = card.shadowRoot!;
    const click = async (text: string) => {
        const button = Array.from(root.querySelectorAll('button')).find((b) => b.textContent === text);
        assert.ok(button, `${text}: ${root.querySelector('ha-card')?.textContent}`);
        button.click();
        await setImmediate();
    };
    const submit = async (label: string, fields: Record<string, string>) => {
        const form = Array.from(root.querySelectorAll('form')).find((f) => f.textContent?.includes(label));
        assert.ok(form, label);
        for (const [key, val] of Object.entries(fields))
            form.querySelector<HTMLInputElement>(`[name=${key}]`)!.value = val;
        form.dispatchEvent(new Event('submit', { cancelable: true }));
        await setImmediate();
    };
    return { root, click, submit, writes };
}
test('Las reglas de cámara conservan la versión y permiten combinar aviso y error o desactivar el conjunto', async () => {
    const path = '/chambers/30/alert-rule-versions';
    const first = {
        key: 'max',
        metric: 'temperature',
        sensor_id: 7,
        condition: 'above',
        minimum: null,
        maximum: '8.5',
        duration_minutes: 15,
        window_minutes: 30,
        response: { severity: 'error', open_incident: true, recovery_minutes: 20, title: 'Revisar' },
    };
    const { root, click, submit, writes } = await mount('camera', () => ({}), {
        [path]: { data: [{ revision: 4, effective_at: '2026-12-08T10:05:00Z', rules: [first] }] },
        '/chambers/30/sensors': { data: [{ id: 7, name: 'Sonda 7', metric: 'temperature' }] },
        '/alert-conditions': {
            conditions: [
                { key: 'above', limits: ['maximum'] },
                { key: 'missing', limits: [] },
            ],
            max_duration_minutes: 525600,
        },
    });
    await click('Reglas de cámara');
    await click('Añadir regla');
    const row = root.querySelectorAll('fieldset')[1]!;
    row.querySelector<HTMLInputElement>('[name=key]')!.value = 'gap';
    row.querySelector<HTMLInputElement>('[name=duration_minutes]')!.value = '10';
    await submit('Publicar reglas', { reason: 'Detectar silencio' });
    assert.equal(writes[0]!.path, path);
    const request = writes[0]!.data as Data;
    assert.equal(request.expected_revision, 4);
    assert.deepEqual(request.rules, [
        first,
        {
            key: 'gap',
            metric: 'temperature',
            sensor_id: null,
            condition: 'missing',
            minimum: null,
            maximum: null,
            duration_minutes: 10,
            window_minutes: null,
            response: { severity: 'warning', open_incident: false, recovery_minutes: 0, title: null },
        },
    ]);
    await click('Quitar regla');
    await submit('Publicar reglas', { reason: 'Desactivar' });
    assert.deepEqual((writes[1]!.data as Data).rules, []);
});

test('Una alerta sin expediente muestra su tiempo medido y desconocido y permite consultar la evidencia', async () => {
    const at = '2026-12-10T11:00:00Z';
    const { click, root } = await mount('app', () => ({}), {
        '/alerts': { data: [{ id: 11, chamber_id: 30, severity: 'warning', title: 'Vigilar', threshold_at: at }] },
        '/alerts/11': {
            starts_at: at,
            ends_at: at,
            threshold_at: at,
            details: { title: 'Vigilar', measured_microseconds: 600000000, unknown_microseconds: 300000000 },
        },
        '/alerts/11/measurements': { data: [{ sensor_id: 7, starts_at: at, mean: '9.5', unit: '°C', lane: 'live' }] },
    });
    await click('Alertas');
    await click('Aviso · Vigilar');
    assert.match(root.textContent!, /10 min · Desconocido: 5 min/);
    assert.match(root.textContent!, /9.5 °C · Directa/);
});

test('Recepción fija en 102: conserva piezas exactas y reintenta el mismo comando', async () => {
    const { root, submit, writes, click } = await mount('lot', (n) => {
        if (n === 1) throw Error('Conexión perdida');
        return { lot_id: 7 };
    });
    assert.equal(root.querySelector('[name=destination]'), null);
    await submit('Registrar lote', {
        code: 'L-7',
        quantity: '9007199254740993',
        date: '2026-10-15',
        reason: 'Entrada',
    });
    await click('Reintentar');
    assert.deepEqual(writes[1], writes[0]);
    assert.equal(writes[0].path, '/lots');
    const data = writes[0].data as Data;
    assert.match(String(data.command_id), /^[\da-f-]{36}$/);
    assert.deepEqual(data, {
        command_id: data.command_id,
        code: 'L-7',
        quantity: '9007199254740993',
        occurred_on: '2026-10-15',
        reason: 'Entrada',
    });
});
function pendingReads(due = '2025-01-16', quantity = '555') {
    return {
        '/occupancy': { chambers: [{ lots: [{ id: 7, intake: { destination_id: null, due_on: due } }] }] },
        '/chambers': { data: [...rooms, { id: 31, name: 'Cámara 103', kind: 'chamber', code: 'c103' }] },
        '/lots/7': {
            ...paths['/lots/7'],
            intake: {
                status: 'pending',
                revision: 0,
                received_on: '2025-01-01',
                due_on: due,
                movement_id: null,
                destination_id: null,
                pending_portion_id: 14,
            },
        },
        '/lots/7/route': { movements: [], route_revision: 5 },
        '/lots/7/portions': { data: [{ id: 14, quantity, chamber_id: 3, occurred_on: '2025-01-01', finished: false }] },
    };
}
test('La 102 conserva el lote hasta la fecha mínima y se corrige sin inventar destino', async () => {
    const { root, click, submit, writes } = await mount('movement', () => ({}), pendingReads('2099-01-16'));
    assert.match(root.textContent!, /Reparto disponible el 16\/01\/2099/);
    await click('L-7');
    assert.match(root.textContent!, /Podrás repartir/);
    assert.doesNotMatch(root.textContent!, /#null|Trasladar|Registrar reparto/);
    await submit('Corregir recepción', { date: '2025-01-02', reason: 'Albarán' });
    assert.equal(writes[0]!.path, '/lots/7/intake');
    assert.ok(!('destination_id' in (writes[0]!.data as Data)));
});
test('Un reparto valida cámaras y piezas exactas y reintenta todas las filas juntas', async () => {
    const { root, click, submit, writes } = await mount(
        'movement',
        (n) => {
            if (n === 1) throw Error('Sin confirmación');
            return { lot_id: 7 };
        },
        pendingReads('2025-01-16', '9007199254740993'),
    );
    await click('L-7');
    const first = root.querySelector<HTMLInputElement>('fieldset [name=quantity]')!;
    first.value = '9007199254740900';
    await click('Añadir cámara');
    const [a, b] = root.querySelectorAll<HTMLSelectElement>('fieldset select');
    assert.deepEqual(
        Array.from(a!.options, (o) => o.value),
        ['', '30', '31'],
    );
    const second = root.querySelectorAll<HTMLInputElement>('fieldset [name=quantity]')[1]!;
    assert.equal(second.value, '93');
    a!.value = b!.value = '30';
    const fields = { date: '2025-01-20', reason: 'Reparto' };
    await submit('Registrar reparto', fields);
    assert.match(root.textContent!, /cámara distinta/);
    b!.value = '31';
    second.value = '94';
    await submit('Registrar reparto', fields);
    assert.match(root.textContent!, /Sobran/);
    assert.equal(writes.length, 0);
    second.value = '80';
    await submit('Registrar reparto', fields);
    assert.match(root.textContent!, /13 quedan/);
    await click('Reintentar');
    assert.deepEqual(writes[0], writes[1]);
    assert.equal(writes[0]!.path, '/lot-portions/14/distributions');
    const data = writes[0]!.data as Data;
    assert.deepEqual(data, {
        command_id: data.command_id,
        occurred_on: fields.date,
        reason: fields.reason,
        expected_route_revision: 5,
        next_reference_lot_id: null,
        allocations: [
            { destination_id: 30, quantity: first.value },
            { destination_id: 31, quantity: '80' },
        ],
    });
});
test('La salida completa de salado no pide elegir referencia', async () => {
    const { root, click, submit, writes } = await mount('movement', () => ({}), pendingReads());
    assert.match(root.textContent!, /Reparto pendiente en 102/);
    await click('L-7');
    await submit('Registrar reparto', { destination: '30', reason: 'Salida completa', date: '2025-01-18' });
    assert.equal((writes[0]!.data as Data).next_reference_lot_id, null);
});
test('Un reparto total desde otra cámara ofrece solo los lotes empatados en origen', async () => {
    const { root, click, submit, writes } = await mount('movement', () => ({}), {
        '/chambers': pendingReads()['/chambers'],
        '/lots/7/portions': {
            data: [{ id: 14, quantity: '555', chamber_id: 30, occurred_on: '2025-01-01', finished: false }],
        },
        '/lot-portions/14/departure-reference-choices': [8, 9],
    });
    await click('L-7');
    await submit('Registrar reparto', { destination: '31', reason: 'Salida completa', date: '2025-01-18' });
    assert.equal(writes.length, 0);
    const reference = root.querySelector<HTMLSelectElement>('[name=reference][required]')!;
    assert.equal(reference.required, true);
    assert.deepEqual(
        Array.from(reference.options, (o) => o.value),
        ['', '8', '9'],
    );
    await submit('Registrar reparto', { reference: '9' });
    assert.equal((writes[0]!.data as Data).next_reference_lot_id, 9);
});
test('Una división opera sobre la porción vigente', async () => {
    const { click, submit, writes } = await mount('movement');
    await click('L-7');
    await submit('Trasladar', { quantity: '10', destination: '38', reason: 'Final parcial' });
    assert.equal(writes[0].path, '/lot-portions/14/movements');
    assert.equal((writes[0].data as Data).quantity, '10');
});
test('Tras recargar la tarjeta, el traslado pendiente solo se reenvía a petición del usuario', async () => {
    const first = await mount('movement', () => {
        throw Error('Sin confirmación');
    });
    await first.click('L-7');
    await first.submit('Trasladar', { quantity: '12', destination: '38', reason: 'Salida parcial' });
    first.root.host.remove();
    const next = await mount('movement');
    assert.equal(next.writes.length, 0);
    await next.click('Reintentar');
    assert.deepEqual(next.writes, first.writes);
    assert.equal(sessionStorage.length, 0);
    assert.match(next.root.textContent!, /Guardado/);
});
test('La corrección de entrada solo confirma los cambios revisados', async () => {
    const changes = {
        movements: [
            {
                movement_id: 44,
                before: { occurred_on: '2026-10-30', destination_id: 30, quantity: '555' },
                after: { occurred_on: '2026-10-31', destination_id: 30, quantity: '555' },
            },
        ],
    };
    const { click, submit, writes } = await mount('movement', (n) =>
        n === 1 ? { review_required: true, changes } : ({} as Data),
    );
    await click('L-7');
    await submit('Corregir recepción', { date: '2026-10-16', reason: 'Albarán' });
    assert.equal(writes.length, 1);
    assert.equal(writes[0].method, 'PATCH');
    assert.equal(writes[0].path, '/lots/7/intake');
    await click('Confirmar cambios');
    assert.deepEqual(writes[1].data, { ...(writes[0].data as Data), reviewed_changes: changes });
});
test('La 102 conserva alertas y ocupación sin controles de consigna ni cambio de etapa', async () => {
    const fixed = { temperature_min: '1', temperature_max: '3', humidity_min: '80', humidity_max: '100' };
    for (const occupied of [true, false]) {
        const state: Data = occupied
            ? {
                  mode: 'fixed',
                  step_id: 1,
                  applied: fixed,
                  nominal: fixed,
                  participants: [{ lot_id: 7, quantity: '555', portion_ids: [14] }],
              }
            : { mode: 'empty', participants: [] };
        const { root, writes } = await mount(
            'camera',
            undefined,
            {
                '/chambers/3/setpoint': { revision: 1, on: '2026-12-15', state },
            },
            'villarroya-01-01-102',
        );
        const text = root.querySelector('.body')!.textContent!;
        assert.match(text, occupied ? /Consigna fija de salado.*1–3 °C80–100 %.*555 piezas/ : /Cámara vacía/);
        assert.match(text, /Alertas de cámara/);
        assert.doesNotMatch(
            text,
            /Pendiente|Aplicar|Confirmar|Retirar|Consignas manuales|Plan de la cámara|Registrar consigna|Etapa/i,
        );
        assert.equal(writes.length, 0);
    }
});
test('La 102 permite configurar las alertas por lote sin editar la consigna ni la duración', async () => {
    const salting_limits = { temperature_min: '1', temperature_max: '3', humidity_min: '80', humidity_max: '100' };
    const { root, click, submit, writes } = await mount(
        'camera',
        undefined,
        {
            '/chambers/3/setpoint': { revision: 0, on: '2026-12-15', state: { mode: 'empty', participants: [] } },
            '/chambers/3/plan': { plan: null, current_version: null },
            '/alert-conditions': { salting_limits, plan_rules: rules, max_duration_minutes: 525600 },
        },
        'villarroya-01-01-102',
    );
    await click('Alertas por lote en salado');
    assert.equal(root.querySelector('[name=tmin],[name=hmax],[name=days],[name=source]'), null);
    assert.equal(root.querySelectorAll('[name=duration_hours]').length, 2);
    await submit('Guardar reglas', { reason: 'Vigilancia de salado' });
    assert.equal(writes[0]!.path, '/chambers/3/plan');
    assert.deepEqual((writes[0]!.data as Data).steps, [
        { name: 'Salado', duration_days: null, ...salting_limits, rules },
    ]);
});
test('Aplicar la consigna del plan registra una sola vez los valores de la fecha elegida', async () => {
    const plan = '/chambers/30/setpoint-confirmations';
    const reads: Record<string, Data> = {
        '/chambers/30/setpoint': {
            revision: 8,
            on: '2026-12-15',
            state: {
                mode: 'pending',
                pending_since: '2026-12-11T23:00:00Z',
                nominal: limits,
                applied: null,
                participants: [],
            },
        },
        [plan + '/create']: { revision: 8, step_id: 101, nominal: { ...limits, humidity_min: '61' } },
    };
    const { root, click, submit, writes } = await mount('camera', undefined, reads);
    assert.match(root.textContent!, /Pendiente de aplicar/);
    assert.equal(root.querySelector('.actions button.primary')?.textContent, 'Aplicar consigna del plan');
    assert.match(root.querySelector('.actions')!.textContent!, /Aplicar consigna del planAplicar otros valores/);
    await click('Aplicar consigna del plan');
    const date = root.querySelector<HTMLInputElement>('[name=applied_on]')!;
    assert.equal(date.max, '2026-12-15');
    assert.equal(date.value, date.max);
    date.value = '2026-12-10';
    date.dispatchEvent(new Event('input'));
    await setImmediate();
    assert.match(root.textContent!, /Plan del 10\/12\/2026.*61–75 %/);
    assert.equal(writes.length, 0);
    assert.doesNotMatch(root.textContent!, /confirm/i);
    await submit('Aplicar', {});
    assert.equal(writes.length, 1);
    assert.equal(writes[0]!.path, plan);
    assert.deepEqual(writes[0]!.data, {
        command_id: (writes[0]!.data as Data).command_id,
        expected_revision: 8,
        step_id: 101,
        applied_on: '2026-12-10',
    });
    assert.match(root.textContent!, /Guardado/);
});
test('Consigna aplicada: compara los valores con el plan y permite ajustar y editar el plan', async () => {
    const { root, click, submit, writes } = await mount('camera');
    const body = root.querySelector('.body')!;
    assert.equal(body.querySelector('.badge')!.textContent!.trim(), 'Consigna aplicada');
    assert.doesNotMatch(body.textContent!, /Motivo:/);
    assert.deepEqual(
        Array.from(body.querySelectorAll('section'), (node) => node.textContent),
        ['Aplicada3–7 °C65–75 %', 'Según el plan3–7 °C65–75 %'],
    );
    assert.match(body.textContent!, /Etapa 2 · Día 29 de 35 · Quedan 6 días/);
    const progress = body.querySelector('progress')!;
    assert.equal(progress.value, 29);
    assert.equal(progress.max, 35);
    assert.match(body.textContent!, /Siguiente etapa.*22\/12\/2026/);
    assert.match(body.textContent!, /555 piezas · 1 lote.*L-7 · 555 piezas · 46 días · Referencia/);
    await click('Aplicar otros valores');
    await submit('Aplicar', { tmin: '4', reason: 'Ajuste' });
    assert.equal(writes[0].path, '/chambers/30/manual-setpoints');
    assert.deepEqual((writes[0].data as Data).limits, { ...limits, temperature_min: '4' });
    await click('Plan de la cámara');
    await submit('Publicar versión', { reason: 'Corrección' });
    assert.equal(writes[1].path, '/plans/5/versions');
    assert.equal((writes[1].data as Data).expected_revision, 3);
    const stages = (writes[1].data as Data).steps as Data[];
    assert.deepEqual((stages[0].rules as Data[])[0], {
        metric: 'temperature',
        mode: 'continuous',
        permitted_below: '0',
        permitted_above: '0',
        duration_hours: '0.5',
        window_hours: null,
        response: { severity: 'warning', open_incident: false, recovery_minutes: 10, title: 'Vigilar' },
    });
});
test('La cámara usa el nombre de la cámara y no pide sensores ni históricos al reintentar', async () => {
    const card = document.createElement('consignas-camera-card') as HTMLElement & {
        hass: Hass;
        setConfig(config: Data): void;
    };
    card.setConfig({
        type: 'custom:consignas-camera-card',
        entry_id: 'connection',
        title: 'Media de temperatura',
        chamber_code: 'c408',
        temperature_entity: 'sensor.temp',
        humidity_entity: 'sensor.hum',
    });
    let attempts = 0;
    const requests: string[] = [];
    const hass: Hass = {
        states: { 'sensor.temp': { state: '4.8', attributes: {} } },
        async callWS<T>(message: Record<string, unknown>) {
            const { path, method } = message.service_data as Data;
            requests.push(String(path));
            assert.equal(method, 'GET');
            if (path === '/chambers' && ++attempts === 1)
                throw Object.assign(Error(), { code: 'home_assistant_error' });
            return { response: { ok: true, status: 200, result: paths[String(path)] } } as T;
        },
    };
    card.hass = hass;
    document.body.append(card);
    await setImmediate();
    card.hass = { ...hass, states: { 'sensor.hum': { state: '72', attributes: {} } } };
    const text = card.shadowRoot!.querySelector('ha-card')!.textContent!;
    assert.match(text, /Consigna aplicada/);
    assert.doesNotMatch(text, /Cámara 408|Media|Retirar|sensor|4,8 °C|72 %/i);
    assert.ok(!requests.some((path) => path.includes('/sensors') || path.endsWith('/manual-setpoints')));
    assert.equal(attempts, 2);
});
test('Una cámara vacía admite un periodo histórico y la retirada anticipada de un ajuste anterior', async () => {
    const { click, submit, writes } = await mount('camera', undefined, {
        '/chambers/30/setpoint': {
            revision: 7,
            on: '2026-12-15',
            state: { mode: 'empty', applied: null, participants: [] },
        },
        '/chambers/30/manual-setpoints': {
            data: [{ id: 4, starts_on: '2026-12-01', reason: 'Ajuste', ending: { effective_on: '2026-12-10' } }],
        },
    });
    await click('Registrar consigna pasada');
    await submit('Aplicar', {
        starts_on: '2026-12-01',
        ends_on: '2026-12-10',
        tmin: '4',
        tmax: '8',
        hmin: '60',
        hmax: '80',
        reason: 'Ajuste',
    });
    assert.equal((writes[0]!.data as Data).starts_on, '2026-12-01');
    assert.equal((writes[0]!.data as Data).ends_on, '2026-12-10');
    await click('Historial de consignas manuales');
    await click('#4 · 01/12/2026 → 10/12/2026 · Ajuste');
    await submit('Corregir fecha de retirada', { ends_on: '2026-12-04', reason: 'Retirada' });
    assert.equal(writes[1]!.path, '/chambers/30/manual-setpoint-withdrawals');
    assert.equal((writes[1]!.data as Data).manual_id, 4);
    assert.equal((writes[1]!.data as Data).ends_on, '2026-12-04');
});

test('Retirar consigna manual identifica el ajuste vigente y deja el plan pendiente', async () => {
    const { root, click, submit, writes } = await mount('camera', undefined, {
        '/chambers/30/setpoint': {
            revision: 9,
            on: '2026-12-15',
            state: { mode: 'manual', active_manual_id: 14, nominal: limits, applied: limits, participants: [] },
        },
        '/chambers/30/manual-setpoints': {
            data: [
                { id: 12, starts_on: '2026-12-01', reason: 'Anterior', ending: { effective_on: '2026-12-02' } },
                { id: 14, starts_on: '2026-12-03', reason: 'Ajuste de humedad', ending: null },
            ],
        },
    });
    assert.match(root.textContent!, /Historial de consignas manuales/);
    await click('Retirar consigna manual');
    assert.equal(root.querySelector('form h3')?.textContent, '#14 · 03/12/2026 → vigente · Ajuste de humedad');
    assert.doesNotMatch(root.textContent!, /Anterior/);
    assert.equal(writes.length, 0);
    assert.match(root.textContent!, /quedará pendiente de aplicar/);
    await submit('Retirar consigna manual', { ends_on: '2026-12-14' });
    assert.equal(writes.length, 1);
    assert.equal(writes[0]!.path, '/chambers/30/manual-setpoint-withdrawals');
    assert.equal((writes[0]!.data as Data).manual_id, 14);
    assert.equal((writes[0]!.data as Data).reason, 'Retirada de la consigna manual');
    assert.equal((writes[0]!.data as Data).ends_on, '2026-12-14');
});

test('Cámara manual: compara los límites y muestra el motivo vigente justo antes de la siguiente etapa', async () => {
    const reads = {
        '/chambers/30/setpoint': {
            revision: 9,
            on: '2026-12-15',
            state: {
                mode: 'manual',
                active_manual_id: 14,
                next_stage_on: '2027-01-13',
                nominal: limits,
                applied: { ...limits, temperature_min: '4.50', humidity_max: '80' },
                participants: [{ lot_id: 7, quantity: '555', portion_ids: [14] }],
            },
        },
        '/chambers/30/manual-setpoints': {
            data: [{ id: 14, starts_on: '2026-12-03', reason: 'Ajuste de humedad', ending: null }],
        },
    };
    const { root, click, submit, writes } = await mount('camera', undefined, reads);
    assert.equal(root.querySelector('.badge')!.textContent!.trim(), 'Consigna manual · 12 días');
    assert.deepEqual(
        Array.from(root.querySelectorAll('.body p'), (p) => p.textContent),
        ['Motivo: Ajuste de humedad', 'Siguiente etapa: 13/01/2027'],
    );
    assert.deepEqual(
        Array.from(root.querySelectorAll('section'), (node) => node.textContent),
        ['Aplicada4,5–7 °C65–80 %', 'Según el plan3–7 °C65–75 %'],
    );
    reads['/chambers/30/manual-setpoints'].data = [
        { id: 15, starts_on: '2026-12-14', reason: 'Otro ajuste', ending: null },
    ];
    await click('Actualizar');
    assert.equal(root.querySelector('.badge')!.textContent!.trim(), 'Consigna manual');
    assert.doesNotMatch(root.textContent!, /Otro ajuste|Ajuste de humedad/);
    assert.match(root.textContent!, /Siguiente etapa: 13\/01\/2027/);
    await click('Retirar consigna manual');
    assert.match(root.textContent!, /Consigna manual vigente #14/);
    await submit('Retirar consigna manual', {});
    assert.equal((writes[0]!.data as Data).manual_id, 14);
    assert.equal((writes[0]!.data as Data).expected_revision, 9);
});

test('Tras la retirada se distinguen el último ajuste y el plan pendiente', async () => {
    const { root } = await mount('camera', undefined, {
        '/chambers/30/setpoint': {
            revision: 10,
            on: '2026-12-15',
            state: {
                mode: 'pending',
                withdrawn_manual_id: 14,
                active_manual_id: null,
                pending_since: '2026-12-15T10:00:00Z',
                applied_at: '2026-12-03T11:00:00Z',
                applied: { ...limits, humidity_max: '80' },
                nominal: limits,
                participants: [],
            },
        },
    });
    assert.equal(root.querySelector('.badge')!.textContent!.trim(), 'Pendiente de aplicar');
    assert.match(root.textContent!, /Último ajuste físico/);
    assert.match(root.textContent!, /Consigna anterior/);
    assert.match(root.textContent!, /Aplicar consigna del plan/);
    assert.doesNotMatch(root.textContent!, /Retirar consigna manual|Aplicada el/);
});
test('La etapa final no tiene plazo y una división conserva la fecha de entrada de las piezas restantes', async () => {
    const { root } = await mount('camera', undefined, {
        '/chambers/30/setpoint': {
            revision: 10,
            on: '2026-12-22',
            state: {
                mode: 'confirmed',
                reference_lot_id: 7,
                reference_created_on: lot.created_on,
                step_id: 103,
                next_stage_on: null,
                applied: limits,
                nominal: limits,
                participants: [{ lot_id: 7, quantity: '405', portion_ids: [19] }],
            },
        },
        '/lots/7/portions': {
            data: [
                { id: 1, chamber_id: 3, occurred_on: lot.created_on },
                { id: 14, parent_id: 1, chamber_id: 30, occurred_on: '2026-10-30' },
                { id: 18, parent_id: 14, chamber_id: 38, occurred_on: '2026-12-19' },
                { id: 19, parent_id: 14, chamber_id: 30, occurred_on: '2026-12-19' },
            ],
        },
    });
    const body = root.querySelector('.body')!;
    assert.match(body.textContent!, /Etapa 3 · Día 1/);
    assert.equal(body.querySelector('progress'), null);
    assert.doesNotMatch(body.textContent!, /Siguiente etapa|Quedan/);
    assert.match(body.textContent!, /L-7 · 405 piezas · 53 días · Referencia/);
});
test('Copia un plan de la segunda página en una cámara sin plan', async () => {
    const { root, click, submit, writes } = await mount('camera', undefined, {
        '/chambers/30/setpoint': {
            revision: 1,
            on: '2026-10-31',
            state: {
                mode: 'unassigned',
                nominal: null,
                applied: null,
                participants: [{ lot_id: 7, quantity: '555', portion_ids: [14] }],
            },
        },
        '/chambers/30/plan': { plan: null, current_version: null },
        '/plans?page=1': { data: [{ id: 1, name: 'Recepción' }], next_page_url: '/plans?page=2' },
        '/plans?page=2': { data: [{ id: 9, name: 'Secado' }], next_page_url: null },
    });
    assert.match(root.querySelector('.body')!.textContent!, /Sin plan/);
    assert.match(root.querySelector('.body')!.textContent!, /L-7 · 555 piezas · 1 día/);
    assert.doesNotMatch(root.querySelector('.body')!.textContent!, /Aplicada|Aplicar otros valores/);
    await click('Plan de la cámara');
    await submit('Copiar y aplicar', { source: '9', reason: 'Nuevo secadero' });
    assert.equal(writes[0].path, '/chambers/30/plan');
    assert.equal((writes[0].data as Data).source_plan_id, 9);
});
test('Incidencias: muestra el umbral automático y conserva la revisión de seguimiento', async () => {
    const { root, click, submit, writes } = await mount('app');
    await click('Incidencias');
    await click('Desviación');
    assert.match(root.querySelector('.body')!.textContent!, /Umbral alcanzado: .*\b0?9:00/);
    assert.doesNotMatch(root.textContent!, /Corregir anotación/);
    await submit('Guardar estado', { status: 'following' });
    assert.equal(writes[0].path, '/incidents/2/management');
    assert.equal((writes[0].data as Data).expected_revision, 3);
});
test('Una anotación manual se corrige sin crear otra incidencia', async () => {
    const { click, submit, writes } = await mount('app', undefined, {
        '/incidents/2': {
            data: {
                id: 2,
                origin: 'manual',
                title: 'Desviación',
                description: 'Revisar',
                occurred_on: '2026-10-30',
                revision: 4,
                status: 'open',
                fact_status: 'recorded',
            },
        },
    });
    await click('Incidencias');
    await click('Desviación');
    await submit('Guardar corrección', { description: 'Revisar humedad' });
    assert.equal(writes[0].method, 'PATCH');
    assert.equal(writes[0].path, '/incidents/2');
    assert.deepEqual(writes[0].data, {
        command_id: (writes[0].data as Data).command_id,
        title: 'Desviación',
        description: 'Revisar humedad',
        occurred_on: '2026-10-30',
        expected_revision: 4,
    });
});
test('Un borrador histórico guarda datos incompletos sin confirmar ocupación', async () => {
    const { click, submit, writes } = await mount('lot');
    await click('Históricos');
    await click('Nuevo registro histórico');
    await submit('Guardar borrador', { code: 'L-7', pending: 'Falta albarán', reason: 'Inventario' });
    assert.equal(writes[0].path, '/lot-registrations');
    assert.deepEqual((writes[0].data as Data).document, {
        code: 'L-7',
        quantity: null,
        received_on: null,
        destination_id: null,
        current_confirmed: false,
        pending: 'Falta albarán',
        movements: [],
        gaps: [],
    });
});
