import { describe, expect, it } from 'vitest';
import { addDays, daysBetween, route, seed, stageFor, occupants, stayDays, type Lot } from './model';

const lot = (): Lot => structuredClone(seed.lots[0]);

describe('Recorrido del prototipo', () => {
    it('mantiene la recepción 15 días y no anticipa su traslado', () => {
        expect(route(lot(), '2026-11-15').portions).toMatchObject([{ chamber: '102', quantity: 480 }]);
        expect(route(lot(), '2026-11-16').portions).toMatchObject([{ chamber: '103', quantity: 480 }]);
        expect(route(lot(), '2026-11-16').stays).toMatchObject([
            { chamber: '102', since: '2026-11-01', until: '2026-11-16' },
        ]);
    });

    it('reparte un lote entre cámaras sin perder piezas ni reiniciar la estancia del remanente', () => {
        const result = route(lot());
        expect(result.portions).toMatchObject([
            { chamber: '103', quantity: 320, since: '2026-11-16', path: ['102', '103'] },
            { chamber: '104', quantity: 160, since: '2026-12-04', path: ['102', '103', '104'] },
        ]);
        expect(result.portions.reduce((n, p) => n + p.quantity, 0)).toBe(480);
    });

    it('reúne piezas sin borrar sus distintas procedencias', () => {
        const candidate = lot();
        candidate.movements.push({
            id: 'm2',
            source: 'm91:104',
            date: '2026-12-10',
            recordedAt: '2026-12-12T10:30',
            destinations: [{ chamber: '103', quantity: 160 }],
        });
        const result = route(candidate);
        expect(result.portions.map((p) => p.chamber)).toEqual(['103', '103']);
        expect(result.portions[1].path).toEqual(['102', '103', '104', '103']);
        expect(result.portions.reduce((n, p) => n + p.quantity, 0)).toBe(480);
    });

    it('rechaza sobreconsumo, piezas fraccionarias y movimientos futuros', () => {
        const candidate = lot();
        candidate.movements[0].destinations[0].quantity = 481;
        expect(() => route(candidate)).toThrow('480 piezas');
        candidate.movements[0].destinations[0].quantity = 1.5;
        expect(() => route(candidate)).toThrow('enteros');
        candidate.movements[0].destinations[0].quantity = 160;
        candidate.movements[0].date = '2026-12-13';
        expect(() => route(candidate)).toThrow('ya realizados');
    });

    it('no acepta una corrección que deje un movimiento posterior sin origen', () => {
        const candidate = lot();
        candidate.movements.push({
            id: 'm2',
            source: 'm91:104',
            date: '2026-12-10',
            recordedAt: '2026-12-12T10:30',
            destinations: [{ chamber: '105', quantity: 100 }],
        });
        candidate.movements[0].destinations = [{ chamber: '108', quantity: 160 }];
        expect(() => route(candidate)).toThrow('sin su porción de origen');
    });

    it('conserva la identidad terminal sin confundirla con producto terminado', () => {
        const candidate = lot();
        candidate.movements.push({
            id: 'm2',
            source: 'm91:104',
            date: '2026-12-10',
            recordedAt: '2026-12-12T10:30',
            destinations: [{ chamber: 'finished', quantity: 160 }],
        });
        expect(route(candidate).portions.find((p) => p.chamber === 'finished')?.quantity).toBe(160);
        candidate.movements.push({
            id: 'm3',
            source: 'm2:finished',
            date: '2026-12-11',
            recordedAt: '2026-12-12T10:30',
            destinations: [{ chamber: '108', quantity: 160 }],
        });
        expect(() => route(candidate)).toThrow('finalizada');
    });

    it('atribuye las lecturas a la ocupación del día observado', () => {
        expect(occupants(seed, '104', '2026-12-03')).toEqual([]);
        expect(occupants(seed, '104', '2026-12-04').map((o) => [o.lot.id, o.quantity])).toEqual([['l91', 160]]);
        expect(occupants(seed, '104').map((o) => o.lot.id)).toEqual(['l91', 'l93']);
    });

    it('resuelve etapas por edad, con una etapa final abierta', () => {
        const chamber = seed.chambers[1];
        expect(stageFor(chamber, 15).index).toBe(0);
        expect(stageFor(chamber, 16).index).toBe(1);
        expect(stageFor(chamber, 45).index).toBe(1);
        expect(stageFor(chamber, 46)).toMatchObject({ index: 2, end: null });
        expect(stageFor(chamber, 900).index).toBe(2);
    });

    it('cuenta días naturales a través del cambio de hora', () => {
        expect(addDays('2026-10-18', 15)).toBe('2026-11-02');
        expect(daysBetween('2026-10-18', '2026-11-02')).toBe(15);
    });

    it('suma estancias sin contar ausencias ni duplicar porciones simultáneas', () => {
        expect(
            stayDays([
                { since: '2026-11-16', until: '2026-11-25' },
                { since: '2026-11-20', until: '2026-11-25' },
                { since: '2026-12-01', until: '2026-12-12' },
            ]),
        ).toBe(20);
    });
});
