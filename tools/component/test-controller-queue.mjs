// Controlled host tests; these are not guest or real-browser observations.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createController} from './controller.mjs';
import {createLatestEventPolicy, tableFilterPendingEventPolicy} from './pending-event-policy.mjs';
import {encoder, parseComponentJson} from './codec.mjs';
import {manifestFixture, resultFixture} from './test-fixtures.mjs';
import {createCaptureBarrier, captureSession} from './browser-supervisor.mjs';
const child = (variant, fields = {}) => ({variant, fields});
const table = event => child('Table', {event});
const filter = query => table(child('Filter', {query}));
const tick = table(child('Tick'));
const flush = async () => { for (let index = 0; index < 18; index++) await Promise.resolve(); };
function fixture(options = {}) {
  const manifest = manifestFixture(), tableEvent = structuredClone(manifest.types[2]);
  Object.assign(tableEvent, {id: '9', declaration: '9', runtime_name: 'm.origin#TableEvent'});
  manifest.types[2].variants = [{name: 'Table', fields: [{name: 'event', type_id: '9'}]}, {name: 'Details', fields: [{name: 'event', type_id: '10'}]}];
  manifest.types.push(tableEvent, {id: '10', kind: 'enum', declaration: '10', arguments: [], runtime_name: 'm.origin#DetailsEvent', variants: [{name: 'Close', fields: []}]});
  let held = false;
  const calls = [], errors = [];
  const controller = createController({manifest, props: {}, pendingEventPolicy: tableFilterPendingEventPolicy, onError: value => errors.push(value),
    invoke({request, generation}) {
      const packet = parseComponentJson(request), revision = packet.role === 'init' ? '0' : packet.role === 'update' ? String(BigInt(packet.arguments[1].revision) + 1n) : packet.arguments[1].revision;
      let release; const result = new Promise(resolve => release = resolve);
      const observation = {terminal: 'completed', guest_status: '0', raw: encoder.encode(JSON.stringify(resultFixture(manifest, packet, {revision})))};
      const call = {packet, generation, observation, release, cancelled: false}; calls.push(call);
      if (!(held && packet.role === 'view')) release(observation);
      return {result, cancel() { call.cancelled = true; return true; }};
    }, ...options});
  return {controller, manifest, calls, errors, hold(value) { held = value; }};
}
const updates = item => item.calls.filter(call => call.packet.role === 'update');
async function holdUpdate(item) { item.hold(true); assert.equal(item.controller.dispatch(tick), true); await flush(); assert.equal(item.calls.at(-1).packet.role, 'view'); }
async function finish(item) { item.hold(false); const last = item.calls.at(-1); last.release(last.observation); await item.controller.whenIdle(); }

test('nested rapid Filter replaces only the queued owned event', async () => {
  const item = fixture(); await item.controller.mount(); await holdUpdate(item);
  assert.equal(item.controller.dispatch(filter('old')), true);
  assert.equal(item.controller.dispatch(filter('বাংলা 🧰')), true);
  assert.equal(item.controller.snapshot().state.revision, '0');
  await finish(item);
  assert.equal(updates(item).length, 2); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'বাংলা 🧰');
  assert.equal(item.controller.snapshot().state.revision, '2');
});
test('nested non-Filter and Details events never replace a queued Filter', async () => {
  const item = fixture(); await item.controller.mount(); await holdUpdate(item);
  item.controller.dispatch(filter('retained'));
  assert.equal(item.controller.dispatch(tick), false);
  assert.equal(item.controller.dispatch(child('Details', {event: child('Close')})), false);
  await finish(item); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'retained');
});
test('policy observes a fully frozen owned Event and caller mutation cannot change queue', async () => {
  let seen;
  const item = fixture({pendingEventPolicy(event) {
    seen = event;
    for (const value of [event, event.fields, event.fields.event, event.fields.event.fields]) assert.equal(Object.isFrozen(value), true);
    return tableFilterPendingEventPolicy(event);
  }});
  await item.controller.mount(); await holdUpdate(item);
  const event = filter('safe'); item.controller.dispatch(event);
  assert.notEqual(seen, event); event.fields.event.fields.query = 'mutated'; event.variant = 'Details';
  await finish(item); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'safe');
});
test('typed validation precedes policy and detached manifest mutation does not change admission', async () => {
  let calls = 0; const item = fixture({pendingEventPolicy(event) { calls++; return tableFilterPendingEventPolicy(event); }});
  await item.controller.mount(); await holdUpdate(item);
  item.manifest.models.event = '6';
  assert.throws(() => item.controller.dispatch({variant: 'Table', fields: {event: child('Filter', {query: 'x', type_id: '9'})}}));
  assert.equal(calls, 0); assert.equal(item.controller.dispatch(filter('typed')), true); assert.equal(calls, 1);
  // Fake result producer also uses this test manifest; restore it before release.
  item.manifest.models.event = '2'; await finish(item);
});
for (const [name, policy] of [['throw', () => { throw new Error('policy failed'); }], ['async', () => Promise.resolve(true)], ['non-Bool', () => 'true'], ['frozen mutation', event => { event.fields.event.fields.query = 'corrupt'; return true; }]]) {
  test('failed ' + name + ' policy preserves the previous queued value', async () => {
    let fail = false;
    const item = fixture({pendingEventPolicy: event => fail ? policy(event) : tableFilterPendingEventPolicy(event)});
    await item.controller.mount(); await holdUpdate(item); item.controller.dispatch(filter('earlier')); fail = true;
    assert.throws(() => item.controller.dispatch(filter('rejected'))); fail = false;
    await finish(item); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'earlier');
  });
}
test('policy cannot reenter dispatch, cancellation or disposal to mutate the queue', async () => {
  let callback = null;
  const item = fixture({pendingEventPolicy: event => { callback?.(); return tableFilterPendingEventPolicy(event); }});
  await item.controller.mount(); await holdUpdate(item); item.controller.dispatch(filter('earlier'));
  for (const mutate of [() => item.controller.dispatch(filter('reentrant')), () => item.controller.cancel(), () => item.controller.dispose(), () => item.controller.mount()]) {
    callback = mutate; assert.throws(() => item.controller.dispatch(filter('outer')), /reenter/);
  }
  callback = null; await finish(item); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'earlier');
});
test('cancellation drops queued nested Filter and late View cannot publish it', async () => {
  const item = fixture(); await item.controller.mount(); await holdUpdate(item); item.controller.dispatch(filter('discarded'));
  const late = item.calls.at(-1); assert.equal(item.controller.cancel(), true); assert.equal(late.cancelled, true);
  late.release(late.observation); await flush(); await item.controller.whenIdle();
  assert.equal(item.controller.snapshot().state.revision, '0'); assert.equal(updates(item).length, 1);
  assert.equal(item.controller.observations().stale_results_ignored, '1');
  item.hold(false); item.controller.dispatch(filter('fresh')); await item.controller.whenIdle();
  assert.equal(updates(item).length, 2); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'fresh');
});
test('capture drains one already-owned nested Filter before retaining the checkpoint', async () => {
  const item = fixture(), barrier = createCaptureBarrier(); await item.controller.mount(); await holdUpdate(item);
  item.controller.dispatch(filter('older queued'));
  const ownedDraft = filter('final owned বাংলা'); let frozen = false, retained = null;
  const external = event => barrier.isOpen() && !frozen ? item.controller.dispatch(event) : false;
  const saving = captureSession({barrier,
    freeze() { frozen = true; },
    async drain() { assert.equal(item.controller.dispatch(ownedDraft), true); await item.controller.whenIdle(); },
    observe: () => item.controller.snapshot(), retain: async snapshot => { retained = snapshot; },
  });
  assert.equal(external(filter('too late')), false); ownedDraft.fields.event.fields.query = 'caller changed';
  await finish(item); await saving;
  assert.equal(updates(item).length, 2); assert.equal(updates(item)[1].packet.arguments[2].fields.event.fields.query, 'final owned বাংলা');
  assert.equal(retained.state.revision, '2'); assert.equal(barrier.state(), 'captured'); assert.equal(external(tick), false);
});
test('bounded host wrapper configuration is detached, synchronous and cannot carry IDs', () => {
  const configuration = {wrappers: [{variant: 'Table', field: 'event'}], variant: 'Filter'};
  const policy = createLatestEventPolicy(configuration); configuration.wrappers[0].variant = 'Details'; configuration.variant = 'Close';
  assert.equal(policy(filter('')), true); assert.equal(policy(child('Filter', {query: ''})), false);
  assert.throws(() => createLatestEventPolicy({...configuration, type_id: '2'}));
  assert.throws(() => createLatestEventPolicy({wrappers: Array.from({length: 9}, () => ({variant: 'Table', field: 'event'})), variant: 'Filter'}));
  assert.throws(() => createLatestEventPolicy({wrappers: [{get variant() { throw new Error('getter ran'); }, field: 'event'}], variant: 'Filter'}), /accessor/);
});
