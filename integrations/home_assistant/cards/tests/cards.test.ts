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
    'Option',
]) {
    Object.defineProperty(globalThis, key, {
        value: key === 'window' ? browser : Reflect.get(browser, key),
        configurable: true,
    });
}
await import('../cards.ts');
const operations = [
    { id: 'get-lots', path: '/lots', method: 'get', title: 'Lotes', group: 'Lotes' },
    { id: 'post-lots', path: '/lots', method: 'post', title: 'Registrar lote', group: 'Lotes' },
    { id: 'get-chambers-chamber', path: '/chambers/{chamber}', method: 'get', title: 'Cámara', group: 'Cámaras' },
];
const field = (name: string, value: string | null = null, kind = 'text') => ({
    name,
    label: name,
    kind,
    value,
    required: true,
    help: '',
    options: [],
    children: [],
    rows: [],
    constraints: {
        min: null,
        max: null,
        step: null,
        min_length: null,
        max_length: null,
        pattern: null,
        max_items: null,
    },
});
const lotForm = {
    kind: 'form',
    phase: 'input',
    title: 'Registrar lote',
    method: 'post',
    action: '/workspace/lots',
    fields: [
        field('command_id', 'b6f52620-7170-4b2a-a903-92d337267081', 'hidden'),
        field('code'),
        field('quantity', '12'),
    ],
};
type Card = HTMLElement & { setConfig(config: Data): void; hass: Hass };
async function settle() {
    await setImmediate();
    await setImmediate();
}
function mount(type: string, respond: (request: Data) => Promise<Data>, config: Data = {}) {
    const card = document.createElement(type) as Card;
    card.setConfig({ type: `custom:${type}`, entry_id: 'entry', ...config });
    card.hass = {
        states: { 'sensor.t': { state: '4.1', attributes: { unit_of_measurement: '°C' } } },
        callWS: async (message: Record<string, unknown>) => {
            const request = message.service_data as Data;
            const result =
                request.path === '/operations' ? { protocol_version: 1, operations } : await respond(request);
            return { response: { ok: true, status: 200, result } };
        },
    } as Hass;
    document.body.append(card);
    return card;
}
afterEach(() => {
    document.body.replaceChildren();
    sessionStorage.clear();
});

test('camera cards distinguish missing physical readings from applied setpoints', async () => {
    const card = mount(
        'consignas-camera-card',
        async (request): Promise<Data> =>
            request.path === '/workspace/chambers'
                ? { data: { data: [{ id: 7, code: '407', name: '407' }] } }
                : {
                      data: {
                          state: {
                              mode: 'automatic',
                              applied: {
                                  temperature_min: '2',
                                  temperature_max: '5',
                                  humidity_min: '60',
                                  humidity_max: '80',
                              },
                              participants: [],
                          },
                      },
                  },
        { chamber_code: '407', temperature_entity: 'sensor.t', humidity_entity: 'sensor.missing' },
    );
    await settle();
    const text = card.shadowRoot!.textContent!;
    assert.match(text, /4.1 °C/);
    assert.match(text, /Sin lectura/);
    assert.match(text, /Temperatura: 2–5 °C/);
});

test('a card stores a failed command across remount and only offers the identical retry', async () => {
    let disconnected = true;
    const commands: Data[] = [];
    const respond = async (request: Data) => {
        if (request.path === '/forms/post-lots') return structuredClone(lotForm);
        commands.push(structuredClone(request.data as Data));
        if (disconnected) throw new Error('offline');
        return {
            kind: 'receipt',
            command_id: (request.data as Data).command_id,
            action: '/workspace/lots',
            method: 'post',
            destination: '/workspace/lots',
            data: {},
        };
    };
    let card = mount('consignas-lot-card', respond);
    await settle();
    const inputs = card.shadowRoot!.querySelectorAll('input');
    (inputs[0] as HTMLInputElement).value = 'L-1';
    card.shadowRoot!.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await settle();
    assert.match(card.shadowRoot!.textContent!, /No hay confirmación/);
    assert.equal((card.shadowRoot!.querySelector('fieldset') as HTMLFieldSetElement).disabled, true);
    card.remove();
    disconnected = false;
    card = mount('consignas-lot-card', respond);
    await settle();
    assert.match(card.shadowRoot!.textContent!, /Reintentar la misma operación/);
    card.shadowRoot!.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await settle();
    assert.deepEqual(commands[0], commands[1]);
    assert.match(card.shadowRoot!.textContent!, /Operación guardada/);
});

test('read-only content is rendered as text and pagination stays inside the card', async () => {
    const calls: string[] = [];
    const card = mount('consignas-movement-card', async (request) => {
        calls.push(String(request.path));
        return {
            kind: 'resource',
            title: 'Lotes',
            content: { kind: 'value', text: '<img src=x onerror=alert(1)>' },
            pagination: [{ label: 'Página siguiente', href: '/workspace/lots?page=2' }],
        };
    });
    await settle();
    assert.equal(card.shadowRoot!.querySelector('img'), null);
    const next = Array.from(card.shadowRoot!.querySelectorAll('button')).find(
        (node) => node.textContent === 'Página siguiente',
    )!;
    next.click();
    await settle();
    assert.deepEqual(calls, ['/workspace/lots', '/workspace/lots']);
});
