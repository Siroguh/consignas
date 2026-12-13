import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { Client, Draft, matchOperation, type Command, type Hass, type Reply } from '../client.ts';

function storage() {
    const data = new Map<string, string>();
    return {
        getItem: (key: string) => data.get(key) ?? null,
        setItem: (key: string, value: string) => {
            data.set(key, value);
        },
        removeItem: (key: string) => {
            data.delete(key);
        },
    };
}
const command: Command = {
    method: 'post',
    path: '/workspace/lots',
    data: { command_id: 'b6f52620-7170-4b2a-a903-92d337267081', code: 'L-1', quantity: '12' },
};
function client(response: () => Promise<Reply>) {
    return new Client({ states: {}, callWS: async () => ({ response: await response() }) } as Hass, 'entry');
}
const receipt: Reply = {
    ok: true,
    status: 200,
    result: {
        kind: 'receipt',
        command_id: command.data.command_id,
        action: command.path,
        method: 'post',
        data: { lot_id: 1 },
    },
};

test('a lost response survives reload with identical UUID, revision and payload', async () => {
    const store = storage();
    let draft = new Draft(store, 'card');
    draft.freeze(command, { kind: 'form' });
    await assert.rejects(() =>
        draft.send(
            client(async () => {
                throw new Error('offline');
            }),
        ),
    );
    draft = new Draft(store, 'card');
    assert.deepEqual(draft.freeze({ ...command, data: { ...command.data, quantity: '999' } }, {}), command);
    assert.equal(draft.pending?.uncertain, true);
    await draft.send(client(async () => receipt));
    assert.equal(new Draft(store, 'card').pending, undefined);
});

test('a validation rejection allows a new intent but an uncertain command stays frozen', async () => {
    const rejection: Reply = { ok: false, status: 422, result: { errors: { quantity: ['No válida'] } } };
    const draft = new Draft(storage(), 'card');
    draft.freeze(command, {});
    await draft.send(client(async () => rejection));
    assert.equal(draft.pending, undefined);
    const uncertain = new Draft(storage(), 'card');
    uncertain.freeze(command, {});
    await assert.rejects(() =>
        uncertain.send(
            client(async () => {
                throw new Error('lost');
            }),
        ),
    );
    await uncertain.send(client(async () => rejection));
    assert.deepEqual(uncertain.pending?.command, command);
});

test('a mismatched receipt cannot clear a pending operation', async () => {
    const draft = new Draft(storage(), 'card');
    draft.freeze(command, {});
    await assert.rejects(() =>
        draft.send(client(async () => ({ ...receipt, result: { ...receipt.result, command_id: 'another' } }))),
    );
    assert.ok(draft.pending);
});

test('descendant confirmation submits exactly the revision-bound preview', async () => {
    const store = storage();
    const draft = new Draft(store, 'card');
    draft.freeze(command, {});
    const changes = { route_revision: 3, movements: [{ id: 12, destination: 9 }] };
    await draft.send(
        client(async () => ({
            ok: true,
            status: 200,
            result: { ...receipt.result, kind: 'review', input: command.data, changes },
        })),
    );
    const resumed = new Draft(store, 'card');
    const confirmed = resumed.confirmReview();
    assert.deepEqual(confirmed.data.reviewed_changes, changes);
    assert.equal(confirmed.data.command_id, command.data.command_id);
    await resumed.send(client(async () => receipt));
    assert.equal(resumed.pending, undefined);
});

test('navigation maps only known resources and preserves pagination filters', () => {
    const ops = [
        { id: 'get-lots', path: '/lots', method: 'get', title: 'Lotes', group: 'Lotes' },
        {
            id: 'patch-movements-movement',
            path: '/movements/{movement}',
            method: 'patch',
            title: 'Corregir',
            group: 'Lotes',
        },
    ];
    assert.deepEqual(matchOperation(ops, '/workspace/lots?page=2').query, { page: '2' });
    assert.equal(matchOperation(ops, '/workspace/movements/7/edit').parameters.movement, '7');
    assert.throws(() => matchOperation(ops, 'https://other.invalid/workspace/lots'));
    assert.throws(() => matchOperation(ops, '/workspace/movements/no/edit'));
});
