import test from 'node:test';
import assert from 'node:assert/strict';
import {createAtomicRenderer} from './atomic-renderer.mjs';
import {createComposedProfile, createComposedRenderer} from './composed-renderer.mjs';
import {composedManifestFixture, composedViewFixture, domFixture} from './composed-test-fixtures.mjs';
const simple = revision => ({table: {revision}, details: {revision}});
function fixture() {
  const calls = [], fatals = [];
  const pane = name => ({visible: null, pending: false, locked: false, frozen: false, disposed: false, fail: null,
    apply(value, options) { calls.push([name, 'apply', value.revision, options.busy]); this.visible = value.revision; this.fail?.('apply', value); },
    setPending(value) { calls.push([name, 'pending', value]); this.pending = value; this.fail?.('pending', value); },
    setInteractionLocked(value) { calls.push([name, 'lock', value]); this.locked = value; this.fail?.('lock', value); },
    freezeInputs() { calls.push([name, 'freeze']); this.frozen = true; this.fail?.('freeze'); }, dispose() { calls.push([name, 'dispose']); this.disposed = true; },
  });
  const tableRenderer = pane('table'), detailsRenderer = pane('details');
  const renderer = createAtomicRenderer({tableRenderer, detailsRenderer, admitView(view) {
    if (!view || Object.keys(view).length !== 2 || typeof view.table?.revision !== 'string' || typeof view.details?.revision !== 'string') throw new Error('complete View admission');
    return Object.freeze({table: Object.freeze({...view.table}), details: Object.freeze({...view.details})});
  }, onFatal: error => fatals.push(error)});
  return {renderer, tableRenderer, detailsRenderer, calls, fatals};
}
test('complete two-pane admission finishes before any pane mutation', () => {
  const item = fixture(); item.renderer.apply(simple('0')); item.calls.length = 0;
  assert.throws(() => item.renderer.apply({table: {revision: '1'}, details: {revision: 1}}), /admission/);
  assert.deepEqual(item.calls, []); assert.equal(item.renderer.snapshot().table.revision, '0');
});
test('partial second-pane failure restores both sides and never publishes candidate', () => {
  const item = fixture(); item.renderer.apply(simple('0')); item.calls.length = 0;
  item.detailsRenderer.fail = (kind, value) => { if (kind === 'apply' && value.revision === '1') throw new Error('detail patch'); };
  assert.throws(() => item.renderer.apply(simple('1')), /detail patch/);
  assert.equal(item.tableRenderer.visible, '0'); assert.equal(item.detailsRenderer.visible, '0'); assert.equal(item.renderer.snapshot().table.revision, '0');
  assert.deepEqual(item.calls.map(call => call.slice(0, 3)), [['table', 'apply', '1'], ['details', 'apply', '1'], ['table', 'apply', '0'], ['details', 'apply', '0']]);
  assert.equal(item.renderer.observations().fatal_visible_state, false); assert.equal(item.renderer.observations().applications, '1');
});
test('first-pane failure also restores the untouched second pane from same checkpoint', () => {
  const item = fixture(); item.renderer.apply(simple('0')); item.calls.length = 0;
  item.tableRenderer.fail = (kind, value) => { if (kind === 'apply' && value.revision === '1') throw new Error('table patch'); };
  assert.throws(() => item.renderer.apply(simple('1')), /table patch/);
  assert.deepEqual(item.calls.filter(call => call[1] === 'apply').map(call => call.slice(0, 3)), [['table', 'apply', '1'], ['table', 'apply', '0'], ['details', 'apply', '0']]);
});
test('failed rollback still attempts the other pane then freezes both visibly', () => {
  const item = fixture(); item.renderer.apply(simple('0')); item.calls.length = 0;
  item.tableRenderer.fail = (kind, value) => { if (kind === 'apply' && value.revision === '0') throw new Error('table restore'); };
  item.detailsRenderer.fail = (kind, value) => { if (kind === 'apply' && value.revision === '1') throw new Error('detail patch'); };
  assert.throws(() => item.renderer.apply(simple('1')), /visible state is uncertain/);
  assert.equal(item.detailsRenderer.visible, '0'); assert.equal(item.tableRenderer.frozen, true); assert.equal(item.detailsRenderer.frozen, true);
  assert.equal(item.fatals.length, 1); assert.equal(item.renderer.canDispatch(), false); assert.throws(() => item.renderer.apply(simple('2')), /uncertain/);
});
test('initial partial render has no checkpoint and freezes both panes', () => {
  const item = fixture(); item.detailsRenderer.fail = kind => { if (kind === 'apply') throw new Error('initial detail'); };
  assert.throws(() => item.renderer.apply(simple('0')), /visible state is uncertain/);
  assert.equal(item.renderer.snapshot(), null); assert.equal(item.tableRenderer.frozen, true); assert.equal(item.detailsRenderer.frozen, true);
});
test('a freeze failure still freezes the second pane and disposes both', () => {
  const item = fixture(); item.renderer.apply(simple('0')); item.tableRenderer.fail = kind => { if (kind === 'freeze') throw new Error('freeze failed'); };
  assert.throws(() => item.renderer.freezeInputs(), /visible state is uncertain/);
  assert.equal(item.detailsRenderer.frozen, true); assert.equal(item.tableRenderer.disposed, true); assert.equal(item.detailsRenderer.disposed, true);
});
test('busy and lock changes roll back both pane flags if second callback throws', () => {
  for (const [method, kind, field] of [['setPending', 'pending', 'pending'], ['setInteractionLocked', 'lock', 'locked']]) {
    const item = fixture(); item.renderer.apply(simple('0')); item.detailsRenderer.fail = (operation, value) => { if (operation === kind && value) throw new Error('flag patch'); };
    assert.throws(() => item.renderer[method](true), /flag patch/);
    assert.equal(item.tableRenderer[field], false); assert.equal(item.detailsRenderer[field], false); assert.equal(item.renderer.observations()[field], false);
  }
});
test('capture freeze blocks producers but permits the already-owned internal commit', () => {
  const item = fixture(); item.renderer.apply(simple('0')); item.renderer.freezeInputs(); assert.equal(item.renderer.canDispatch(), false);
  item.renderer.setPending(true); item.renderer.apply(simple('1')); item.renderer.setPending(false);
  assert.equal(item.renderer.snapshot().table.revision, '1'); assert.equal(item.renderer.canDispatch(), false);
});
test('synchronous reentry cannot publish a nested half checkpoint', () => {
  const item = fixture(); item.renderer.apply(simple('0'));
  item.detailsRenderer.fail = (kind, value) => { if (kind === 'apply' && value.revision === '1') item.renderer.apply(simple('nested')); };
  assert.throws(() => item.renderer.apply(simple('1')), /reentrant/); assert.equal(item.renderer.snapshot().table.revision, '0'); assert.equal(item.detailsRenderer.visible, '0');
});
test('admission callback reentry is blocked before either pane mutates', () => {
  const item = fixture(); let renderer;
  renderer = createAtomicRenderer({tableRenderer: item.tableRenderer, detailsRenderer: item.detailsRenderer,
    admitView(view) { if (view.table.revision === '1') renderer.apply(simple('nested')); return view; },
  });
  renderer.apply(simple('0')); item.calls.length = 0;
  assert.throws(() => renderer.apply(simple('1')), /reentrant/);
  assert.deepEqual(item.calls, []); assert.equal(renderer.snapshot().table.revision, '0');
});
test('manifest derives concrete child event identity and rejects a lookalike enum', () => {
  const manifest = composedManifestFixture(), profile = createComposedProfile(manifest);
  assert.deepEqual(profile.wrapDetailsEvent({variant: 'Close', fields: {}}), {variant: 'Details', fields: {event: {variant: 'Close', fields: {}}}});
  const wrong = composedManifestFixture(); wrong.types.push({...structuredClone(wrong.types[10]), id: '20', declaration: '20', runtime_name: 'fixture.origin#Lookalike'});
  wrong.types[18].variants.find(variant => variant.name === 'Button').fields.find(field => field.name === 'event').type_id = '20';
  assert.throws(() => createComposedProfile(wrong), /concrete Node argument/);
  manifest.models.view = '0'; assert.doesNotThrow(() => profile.admitView(composedViewFixture()));
});
test('recursive descriptor and parent wrapper mismatch fail before renderer construction', () => {
  for (const mutate of [manifest => manifest.types[19].element = '10', manifest => manifest.types[2].variants[1].fields[0].type_id = '9']) {
    const manifest = composedManifestFixture(); mutate(manifest); assert.throws(() => createComposedProfile(manifest), /recursive Node identity|distinct nominal event/);
  }
});
test('complete typed View and both product profiles are checked before DOM changes', () => {
  const dom = domFixture(), events = [], renderer = createComposedRenderer(dom.tableRoot, dom.detailsRoot, {manifest: composedManifestFixture(), onEvent: event => events.push(event), onCancel() {}, motion: {matches: true}, timers: dom.timers});
  const view = composedViewFixture(); renderer.apply(view); const beforeTable = dom.tableRoot.textContent, beforeDetails = dom.detailsRoot.textContent;
  const wrong = structuredClone(view); wrong.table.revision = '1'; wrong.details.root.fields.children[1].fields.event = {variant: 'Tick', fields: {}};
  assert.throws(() => renderer.apply(wrong), /typed enum variant/); assert.equal(dom.tableRoot.textContent, beforeTable); assert.equal(dom.detailsRoot.textContent, beforeDetails);
  const extra = structuredClone(view); extra.details.html = '<img>'; assert.throws(() => renderer.apply(extra));
  view.table.rows[0].stock_text = '999'; assert.equal(renderer.snapshot().table.rows[0].stock_text, '2');
});
test('actual table draft and detail controls emit distinct owned parent wrappers', () => {
  const dom = domFixture(), events = [], renderer = createComposedRenderer(dom.tableRoot, dom.detailsRoot, {manifest: composedManifestFixture(), onEvent: event => events.push(event), onCancel() {}, motion: {matches: true}, timers: dom.timers});
  renderer.apply(composedViewFixture()); renderer.setPending(true);
  const search = dom.document.getElementById('inventory-search'); search.value = 'বাংলা'; search.dispatch('input'); dom.timers.flush();
  assert.deepEqual(events[0], {variant: 'Table', fields: {event: {variant: 'Filter', fields: {query: 'বাংলা'}}}});
  assert.equal(renderer.pendingEventPolicy(events[0]), true); assert.equal(Object.isFrozen(events[0].fields.event.fields), true);
  renderer.setPending(false);
  const find = (node, label) => node.tagName === 'BUTTON' && node.textContent === label ? node : node.children.map(child => find(child, label)).find(Boolean);
  find(dom.detailsRoot, 'Increase stock').dispatch('click'); assert.equal(events[1].variant, 'Details'); assert.equal(events[1].fields.event.variant, 'Increase');
  search.value = 'final draft'; search.dispatch('input'); renderer.freezeInputs(); const owned = renderer.takeOwnedFilter();
  assert.equal(owned.variant, 'Table'); assert.equal(owned.fields.event.fields.query, 'final draft'); search.value = 'too late'; search.dispatch('input'); dom.timers.flush();
  assert.equal(renderer.observations().table.filter_draft, 'final draft'); assert.equal(events.length, 2);
});
