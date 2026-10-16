// Controlled regression for the observed static Save-drain failure condition.
// No browser, guest, real IME/assistive-technology or production timing claim.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createRenderer} from './renderer.mjs';
import {createComposedRenderer} from './composed-renderer.mjs';
import {createController} from './controller.mjs';
import {tableFilterPendingEventPolicy} from './pending-event-policy.mjs';
import {domFixture, composedViewFixture, composedManifestFixture} from './composed-test-fixtures.mjs';
import {manifestFixture, resultFixture} from './test-fixtures.mjs';
import {encoder, parseComponentJson} from './codec.mjs';
import {createCaptureBarrier, captureSession} from './browser-supervisor.mjs';

const filter = query => ({variant: 'Filter', fields: {query}});
const parent = event => ({variant: 'Table', fields: {event}});
function fixture() {
  const dom = domFixture(), events = [], view = composedViewFixture().table;
  const renderer = createRenderer(dom.tableRoot, {onEvent: event => events.push(event), onCancel() {}, timers: dom.timers, motion: {matches: true}});
  renderer.apply(view);
  return {...dom, events, view, renderer, search: dom.document.getElementById('inventory-search')};
}
function input(item, value) { item.search.value = value; item.search.dispatch('input', {isComposing: false}); }
function pendingDifferentFilter(item) {
  input(item, 'Desk'); item.search.dispatch('keydown', {key: 'Enter'});
  assert.deepEqual(item.events, [filter('Desk')]);
  item.renderer.setPending(true);
}
test('return-to-current empty draft survives a pending different Filter and capture freeze', () => {
  const item = fixture(); pendingDifferentFilter(item); input(item, '');
  item.renderer.freezeInputs();
  assert.deepEqual(item.renderer.takeOwnedFilter(), filter(''));
  assert.equal(item.search.disabled, true);
  input(item, 'too late'); item.timers.flush();
  assert.equal(item.renderer.observations().filter_draft, '');
  assert.deepEqual(item.events, [filter('Desk')]);
});
test('idle draft equal to current query remains a no-op', () => {
  const item = fixture(); input(item, '');
  assert.equal(item.renderer.takeOwnedFilter(), null);
  assert.deepEqual(item.events, []);
});
test('pending with no new owned draft never invents a Filter', () => {
  const item = fixture(); item.renderer.setPending(true);
  assert.equal(item.renderer.observations().filter_draft, null);
  assert.equal(item.renderer.takeOwnedFilter(), null);
  assert.deepEqual(item.events, []);
});
test('invalid scalar draft preflight rejects without freezing and allows correction', () => {
  const item = fixture(); input(item, 'অ'.repeat(65));
  assert.throws(() => item.renderer.takeOwnedFilter(), /Correct the search text/);
  assert.equal(item.search.disabled, false); assert.equal(item.renderer.observations().frozen, false);
  input(item, 'বাংলা');
  const owned = item.renderer.takeOwnedFilter();
  assert.deepEqual(owned, filter('বাংলা'));
  item.renderer.freezeInputs();
  assert.equal(item.search.disabled, true); assert.deepEqual(item.renderer.takeOwnedFilter(), owned);
});
test('unfinished composition preflight rejects before freeze and composition end permits owned drain', () => {
  const item = fixture(); item.search.dispatch('compositionstart'); item.search.value = 'বাংলা';
  item.search.dispatch('compositionupdate'); item.search.dispatch('input', {isComposing: true});
  assert.throws(() => item.renderer.takeOwnedFilter(), /Finish composing/);
  assert.equal(item.search.disabled, false); assert.equal(item.renderer.observations().frozen, false);
  item.search.dispatch('compositionend');
  assert.deepEqual(item.events, [filter('বাংলা')]);
  item.renderer.freezeInputs(); assert.deepEqual(item.renderer.takeOwnedFilter(), filter('বাংলা'));
});
test('composed renderer wraps pending return-to-current draft as owned parent Table Event', () => {
  const dom = domFixture(), events = [];
  const renderer = createComposedRenderer(dom.tableRoot, dom.detailsRoot, {manifest: composedManifestFixture(),
    onEvent: event => events.push(event), onCancel() {}, timers: dom.timers, motion: {matches: true}});
  renderer.apply(composedViewFixture());
  const search = dom.document.getElementById('inventory-search');
  search.value = 'Desk'; search.dispatch('input'); search.dispatch('keydown', {key: 'Enter'});
  renderer.setPending(true); search.value = ''; search.dispatch('input'); renderer.freezeInputs();
  const owned = renderer.takeOwnedFilter();
  assert.deepEqual(events, [parent(filter('Desk'))]); assert.deepEqual(owned, parent(filter('')));
  assert.equal(Object.isFrozen(owned.fields.event.fields), true);
  assert.equal(renderer.pendingEventPolicy(owned), true);
});
test('controller capture drains owned empty draft after pending Desk without adopting obsolete final query', async () => {
  const item = fixture(), manifest = manifestFixture();
  // Independent small typed state fixture carries both revision and query.
  manifest.types[1].fields.push({name: 'query', type_id: '6'});
  const childEvent = structuredClone(manifest.types[2]);
  Object.assign(childEvent, {id: '9', declaration: '9', runtime_name: 'fixture.origin#TableEvent'});
  manifest.types[2].variants = [{name: 'Table', fields: [{name: 'event', type_id: '9'}]}];
  manifest.types.push(childEvent);
  const calls = []; let heldDeskView = null;
  const controller = createController({manifest, props: {}, pendingEventPolicy: tableFilterPendingEventPolicy,
    invoke({request}) {
      const packet = parseComponentJson(request), previous = packet.arguments[1];
      const state = packet.role === 'init' ? {revision: '0', query: ''}
        : packet.role === 'update' ? {revision: String(BigInt(previous.revision) + 1n), query: packet.arguments[2].fields.event.fields.query} : previous;
      const returned = packet.role === 'view' ? {revision: state.revision} : state;
      const observation = {terminal: 'completed', guest_status: '0', raw: encoder.encode(JSON.stringify(resultFixture(manifest, packet, returned)))};
      let release; const result = new Promise(resolve => { release = resolve; });
      const call = {packet, observation, release}; calls.push(call);
      if (packet.role === 'view' && state.query === 'Desk') heldDeskView = call;
      else release(observation);
      return {result, cancel() { return true; }};
    },
    onCommit(view, state) { item.renderer.apply({...item.view, revision: state.revision, query: state.query}); },
    onBusy(value) { item.renderer.setPending(value); },
  });
  await controller.mount();
  input(item, 'Desk'); item.search.dispatch('keydown', {key: 'Enter'});
  assert.equal(controller.dispatch(parent(item.events[0])), true);
  for (let index = 0; index < 18; index++) await Promise.resolve();
  assert.ok(heldDeskView); assert.equal(controller.snapshot().state.query, '');
  input(item, '');
  const barrier = createCaptureBarrier(); let retained = null;
  const saving = captureSession({barrier,
    freeze() { item.renderer.freezeInputs(); },
    async drain() {
      const owned = item.renderer.takeOwnedFilter(); assert.deepEqual(owned, filter(''));
      assert.equal(controller.dispatch(parent(owned)), true);
      await controller.whenIdle();
    },
    observe: () => controller.snapshot(), retain: async value => { retained = value; },
  });
  heldDeskView.release(heldDeskView.observation);
  await saving;
  assert.equal(retained.state.query, ''); assert.equal(retained.state.revision, '2');
  assert.deepEqual(calls.filter(call => call.packet.role === 'update').map(call => call.packet.arguments[2].fields.event.fields.query), ['Desk', '']);
  assert.equal(barrier.state(), 'captured'); assert.equal(item.search.disabled, true);
});
