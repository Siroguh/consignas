import { describe, expect, it } from 'vitest';
import { adaptSnapshot, type Snapshot } from './real-data';
import { madridDate, madridMidnight, number, route, stageFor } from './model';
import { attributed, chartWindows } from './real-charts';
import { historyEvents } from './Events';

function fixture(): Snapshot {
    return {
        fetchedAt: '2026-12-12T10:00:00Z',
        catalogue: [
            { id: 3, code: 'plant-102', kind: 'chamber' },
            { id: 29, code: 'plant-407', kind: 'chamber' },
            { id: 30, code: 'plant-408', kind: 'chamber' },
        ],
        lots: [
            {
                data: { id: 1, code: 'LOTE-REAL', created_on: '2026-10-15', initial_quantity: '555' },
                intake: {
                    movement_id: 3,
                    destination_id: 30,
                    status: 'transferred',
                    recorded_at: '2026-12-10T00:00:00Z',
                },
                history_knowledge: { gaps: [] },
                portions: [
                    {
                        id: 1,
                        parent_id: null,
                        chamber_id: 3,
                        quantity: '555',
                        occurred_on: '2026-10-15',
                        consumed_by: 3,
                    },
                    {
                        id: 2,
                        parent_id: 1,
                        chamber_id: 29,
                        quantity: '555',
                        occurred_on: '2026-10-30',
                        consumed_by: 15,
                    },
                    {
                        id: 7,
                        parent_id: 1,
                        chamber_id: 30,
                        quantity: '555',
                        occurred_on: '2026-10-30',
                        consumed_by: null,
                    },
                ],
                route: {
                    movements: [
                        {
                            movement_id: 3,
                            status: 'corrected',
                            input_portion_id: 1,
                            occurred_on: '2026-10-30',
                            outputs: [{ id: 7, branch: 'moved', chamber_id: 30, quantity: '555' }],
                        },
                    ],
                },
                operations: [
                    { id: 3, kind: 'move', recorded_at: '2026-12-10T00:01:00Z', receipt: { lot_id: 1 } },
                    {
                        id: 15,
                        kind: 'correct_movement',
                        recorded_at: '2026-12-11T12:00:00Z',
                        occurred_on: '2026-10-30',
                        reason: 'Destino corregido',
                        receipt: { lot_id: 1 },
                        payload: { input: { destination_id: 30, quantity: '555' } },
                    },
                    { id: 18, kind: 'correct_lot', receipt: { lot_id: 2 }, reason: 'Otro lote' },
                ],
            },
        ],
        chambers: [
            {
                id: 3,
                name: '102 Salado',
                plan: { current_version: null, plan: null, assignment: {} },
                setpointHistory: [],
                manual: [],
            },
            {
                id: 30,
                name: '408 Postsalado',
                plan: {
                    plan: { name: 'Plan propio' },
                    assignment: { starts_at: '2026-12-09T00:00:00Z' },
                    current_version: {
                        revision: 2,
                        steps: [
                            {
                                name: 'Etapa final',
                                duration_days: null,
                                temperature_min: '3',
                                temperature_max: '3',
                                humidity_min: '72',
                                humidity_max: '77',
                                rules: [
                                    { metric: 'temperature', mode: 'continuous', duration_hours: '8' },
                                    { metric: 'humidity', mode: 'continuous', duration_hours: '6' },
                                ],
                            },
                        ],
                    },
                },
                setpointHistory: [],
                manual: [],
            },
        ],
        sensors: [
            {
                id: 25,
                name: 'Temperatura 408',
                metric: 'temperature',
                mapping: { intervals: [{ chamber_id: 30, starts_at: '2026-12-07T17:00:00Z', ends_at: null }] },
                latest: {
                    mean: '2.7',
                    numeric_count: 3,
                    invalid_count: 0,
                    conflicted: false,
                    last_observed_at: '2026-12-12T09:55:00Z',
                },
            },
        ],
        incidents: [
            {
                id: 8,
                title: 'Desviación',
                category: 'measured_deviation',
                description: 'Lectura real',
                occurred_on: '2026-12-12',
                recorded_at: '2026-12-12T08:00:00Z',
                chamber_id: 30,
                status: 'open',
                fact_status: 'active',
                lots: [{ id: 1 }],
                deviation: {
                    details: {
                        metric: 'temperature',
                        duration_microseconds: 28800000000,
                        assumed_microseconds: 3600000000,
                    },
                },
            },
        ],
    };
}

describe('Datos reales del prototipo', () => {
    it('muestra cambios de consigna, sin repeticiones ni destinos corregidos en el lote', () => {
        const data = fixture();
        const point = (id: number, humidity: number) => ({
            id,
            revision: id,
            effective_on: '2026-12-10',
            recorded_at: `2026-12-10T10:0${id}:00Z`,
            snapshot: {
                participants: [{ lot_id: 1 }],
                applied: { temperature_min: 3, temperature_max: 3, humidity_min: humidity, humidity_max: 80 },
            },
        });
        data.chambers[1].setpointHistory = [point(4, 72), point(3, 75), point(2, 72), point(1, 72)];
        data.chambers.push({ ...data.chambers[1], id: 29, name: '407', setpointHistory: [point(5, 72)] });
        const store = adaptSnapshot(data);
        expect(historyEvents(store.events, '407').map((e) => e.id)).toEqual(['setpoint-5']);
        expect(historyEvents(store.events, store.lots[0]).map((e) => e.id)).toEqual([
            'command-15',
            'setpoint-4',
            'setpoint-3',
            'setpoint-1',
        ]);
    });

    it('representa el destino corregido, no las porciones sustituidas del original', () => {
        const store = adaptSnapshot(fixture());
        const current = route(store.lots[0], '2026-12-12');
        expect(current.portions).toMatchObject([{ id: '7', chamber: '408', quantity: 555, since: '2026-10-30' }]);
        expect(current.stays).toMatchObject([{ chamber: '102', until: '2026-10-30' }]);
        expect(current.stays.some((s) => s.chamber === '407')).toBe(false);
        expect(store.events.some((e) => e.id === 'command-15')).toBe(true);
        expect(store.events.some((e) => e.id === 'command-18')).toBe(false);
    });

    it('conserva los planes y las lecturas reales sin rellenar ausencias', () => {
        const store = adaptSnapshot(fixture());
        const chamber = store.chambers.find((c) => c.id === '408')!;
        expect(chamber.temperature).toBe(2.7);
        expect(number(chamber.humidity)).toBe('—');
        expect(chamber.stages[0]).toMatchObject({ tMin: 3, tMax: 3, hMin: 72, hMax: 77, hHours: 6, days: null });
        expect(store.chambers[0].stages).toEqual([]);
        expect(stageFor(store.chambers[0], 10).index).toBe(-1);
        expect(store.events.find((e) => e.id === 'incident-8')).toMatchObject({
            imported: true,
            chamber: '408',
            lots: ['1'],
            metric: 'temperature',
            resolved: false,
        });
        expect(store.events.find((e) => e.id === 'incident-8')!.detail).toContain('1 h sin cobertura');
    });

    it('rechaza un recorrido que no conserve la ocupación confirmada por la API', () => {
        const data = fixture();
        data.lots[0].portions[2].quantity = '500';
        expect(() => adaptSnapshot(data)).toThrow('necesita una revisión');
    });

    it('atribuye por estancia y cámara sin usar la fecha de alta del sensor', () => {
        const store = adaptSnapshot(fixture());
        const lot = store.lots[0],
            sensor = store.sensors![0];
        expect(attributed(lot, sensor, '408', '2026-10-30T10:00:00Z', '2026-10-30T10:05:00Z')).toBe(true);
        expect(attributed(lot, sensor, '408', '2026-10-29T10:00:00Z', '2026-10-29T10:05:00Z')).toBe(false);
        expect(attributed(lot, sensor, '408', '2026-12-08T10:00:00Z', '2026-12-08T10:05:00Z')).toBe(true);
        expect(attributed(lot, sensor, '102', '2026-12-08T10:00:00Z', '2026-12-08T10:05:00Z')).toBe(false);
        lot.facts!.gaps = [{ from: '2026-12-08', to: '2026-12-09' }];
        expect(attributed(lot, sensor, '408', '2026-12-08T10:00:00Z', '2026-12-08T10:05:00Z')).toBe(false);
    });

    it('conserva cada media de cinco minutos sin reagrupar ni rellenar huecos', () => {
        const store = adaptSnapshot(fixture());
        const sensor = store.sensors![0],
            chamber = store.chambers.find((c) => c.id === '408')!;
        const windows = [2.41, 3.68, null, 2.98].flatMap((value, i) =>
            value === null
                ? []
                : [
                      {
                          id: i,
                          value,
                          minimum: null,
                          maximum: null,
                          observedAt: null,
                          from: new Date(Date.UTC(2026, 11, 10, 10, i * 5)).toISOString(),
                          to: new Date(Date.UTC(2026, 11, 10, 10, (i + 1) * 5)).toISOString(),
                      },
                  ],
        );
        const { data, latest } = chartWindows(windows, store.lots[0], sensor, chamber, windows[0].from, windows[2].to);
        expect(data.map((point) => point.value)).toEqual([2.41, 3.68, null, 2.98]);
        expect(latest?.value).toBe(2.98);
    });

    it('mantiene separadas las piezas importadas y los repartos de prueba', () => {
        const store = adaptSnapshot(fixture());
        store.lots[0].movements.push({
            id: 'trial',
            source: '7',
            date: '2026-12-12',
            recordedAt: '2026-12-12T10:30',
            destinations: [{ chamber: '407', quantity: 100 }],
        });
        expect(route(store.lots[0], '2026-12-12').portions.map((p) => [p.chamber, p.quantity])).toEqual([
            ['408', 455],
            ['407', 100],
        ]);
        expect(fixture().lots[0].portions[2].quantity).toBe('555');
    });

    it('interpreta los días en Madrid también durante el cambio de hora', () => {
        expect(madridDate('2026-12-11T23:30:00Z')).toBe('2026-12-12');
        expect(madridMidnight('2026-10-15')).toBe('2026-10-14T22:00:00.000Z');
        expect(madridMidnight('2026-12-12')).toBe('2026-12-11T23:00:00.000Z');
        expect(madridMidnight('2026-10-25')).toBe('2026-10-24T22:00:00.000Z');
    });
});
