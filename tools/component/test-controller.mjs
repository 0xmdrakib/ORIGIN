import test from 'node:test';
import assert from 'node:assert/strict';
import {createController} from './controller.mjs';
import {encoder, parseComponentJson} from './codec.mjs';
import {manifestFixture, resultFixture} from './test-fixtures.mjs';
const tick = {variant: 'Tick', fields: {}};
const flush = async () => { for (let n = 0; n < 12; n++) await Promise.resolve(); };
function fixture(options = {}) {
  const manifest = manifestFixture(), calls = [], errors = [], commits = []; let holdView = false, rejectView = false, rejectUpdate = false;
  const invoke = ({request, generation}) => {
    const packet = parseComponentJson(request), revision = packet.role === 'init' ? '0' : packet.role === 'update' ? String(BigInt(packet.arguments[1].revision) + 1n) : packet.arguments[1].revision;
    let resolve; const result = new Promise(value => resolve = value);
    const userError = packet.role === 'update' && rejectUpdate ? {variant: 'Invalid', fields: {message: 'Rejected change'}} : null;
    const observation = {generation, terminal: 'completed', guest_status: userError === null ? '0' : '1', raw: encoder.encode(JSON.stringify(resultFixture(manifest, packet, {revision}, userError)))};
    const call = {role: packet.role, packet, generation, observation, resolve, cancelled: false}; calls.push(call);
    if (packet.role === 'view' && rejectView) resolve({...observation, raw: encoder.encode('{}')}); else if (!(packet.role === 'view' && holdView)) resolve(observation);
    return {result, cancel() { call.cancelled = true; return true; }};
  };
  const controller = createController({manifest, props: {}, invoke, onCommit: view => commits.push(view.revision), onError: error => errors.push(error), ...options});
  return {controller, calls, errors, commits, hold: value => holdView = value, reject: value => rejectView = value, rejectUpdate: value => rejectUpdate = value};
}
test('State is adopted only after separately validated View', async () => {
  const item = fixture(); await item.controller.mount(); item.hold(true); item.controller.dispatch(tick); await flush();
  assert.equal(item.controller.snapshot().state.revision, '0'); assert.equal(item.calls.at(-1).role, 'view');
  item.calls.at(-1).resolve(item.calls.at(-1).observation); await flush();
  assert.equal(item.controller.snapshot().state.revision, '1'); assert.deepEqual(item.commits, ['0', '1']);
  assert.equal(new Set(item.calls.map(call => call.generation)).size, 4);
});
test('view validation failure preserves old checkpoint', async () => {
  const item = fixture(); await item.controller.mount(); item.reject(true); item.controller.dispatch(tick); await flush();
  assert.equal(item.controller.snapshot().state.revision, '0'); assert.equal(item.controller.snapshot().view.revision, '0'); assert.equal(item.errors.length, 1);
});
test('cancel ignores a later successful View and permits fresh transition', async () => {
  const item = fixture(); await item.controller.mount(); item.hold(true); item.controller.dispatch(tick); await flush();
  const late = item.calls.at(-1); assert.equal(item.controller.cancel(), true); assert.equal(late.cancelled, true);
  late.resolve(late.observation); await flush(); assert.equal(item.controller.snapshot().state.revision, '0');
  item.hold(false); item.controller.dispatch(tick); await flush(); assert.equal(item.controller.snapshot().state.revision, '1'); assert.equal(item.controller.observations().stale_results_ignored, '1');
});
test('parent checkpoints are frozen and disposal rejects later events', async () => {
  const item = fixture(); await item.controller.mount(); assert.throws(() => item.controller.snapshot().state.revision = '99');
  item.controller.dispose(); assert.equal(item.controller.dispatch(tick), false); assert.equal(await item.controller.mount(), false);
});
test('only the latest queued Filter runs after an active transition', async () => {
  const item = fixture(); await item.controller.mount(); item.hold(true); item.controller.dispatch(tick); await flush();
  item.controller.dispatch({variant: 'Filter', fields: {query: 'old'}}); item.controller.dispatch({variant: 'Filter', fields: {query: 'new'}});
  item.hold(false); item.calls.at(-1).resolve(item.calls.at(-1).observation); await flush();
  const updates = item.calls.filter(call => call.role === 'update'); assert.equal(updates.length, 2); assert.equal(updates[1].packet.arguments[2].fields.query, 'new'); assert.equal(item.controller.snapshot().state.revision, '2');
});
test('typed UiError produces no false commit or restoration', async () => {
  let restores = 0; const item = fixture({onRestore() { restores++; }}); await item.controller.mount(); item.rejectUpdate(true); item.controller.dispatch(tick); await item.controller.whenIdle();
  assert.deepEqual(item.commits, ['0']); assert.equal(item.controller.observations().commits, '1'); assert.equal(item.errors.length, 1); assert.equal(restores, 0); assert.equal(item.calls.length, 3);
});
test('throwing busy renderer settles without a Worker or dangling pending state', async () => {
  const item = fixture({onBusy(value) { if (value) throw new Error('busy renderer'); }});
  assert.equal(await item.controller.mount(), false); assert.equal(item.calls.length, 0); await item.controller.whenIdle();
  assert.equal(item.controller.observations().pending, false); assert.equal(item.controller.observations().disposed, true); assert.equal(item.controller.observations().fatal_visible_state, true); assert.equal(item.errors.length, 1);
});
test('candidate render failure uses a separate restoration without a success commit', async () => {
  let rendered = null, restored = 0;
  const item = fixture({onCommit(view) { if (view.revision === '1') throw new Error('candidate render'); rendered = view.revision; }, onRestore(view) { rendered = view.revision; restored++; }});
  await item.controller.mount(); item.controller.dispatch(tick); await item.controller.whenIdle();
  assert.equal(rendered, '0'); assert.equal(restored, 1); assert.equal(item.controller.observations().commits, '1'); assert.equal(item.controller.snapshot().state.revision, '0'); assert.equal(item.controller.observations().disposed, false);
});
test('failed restoration explicitly disposes an uncertain visible state', async () => {
  const item = fixture({onCommit(view) { if (view.revision === '1') throw new Error('candidate render'); }, onRestore() { throw new Error('restore failed'); }});
  await item.controller.mount(); item.controller.dispatch(tick); await item.controller.whenIdle();
  assert.equal(item.controller.observations().pending, false); assert.equal(item.controller.observations().fatal_visible_state, true); assert.equal(item.controller.observations().disposed, true); assert.equal(item.controller.snapshot().state.revision, '0'); assert.equal(item.controller.dispatch(tick), false); assert.equal(item.controller.observations().commits, '1');
});
