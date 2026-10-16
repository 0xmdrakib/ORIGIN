// Actual staged Table renderer + controlled pane/DOM fixture. This observes
// animation API calls and commit gates, not browser paint or GPU performance.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createRenderer} from './renderer.mjs';
import {createAtomicRenderer} from './atomic-renderer.mjs';
import {createComposedRenderer} from './composed-renderer.mjs';
import {domFixture, composedViewFixture, composedManifestFixture} from './composed-test-fixtures.mjs';
const walk = node => [node, ...node.children.flatMap(walk)];
const changed = (view, revision = '1') => {
  const result = structuredClone(view); result.table.revision = revision;
  result.table.rows[0].stock_text = '3'; result.table.rows[0].value_text = '3.00';
  result.table.units_text = '3'; result.table.total_text = '3.00'; result.table.changed_key = result.table.rows[0].key;
  result.details = {revision}; return result;
};
function fixture({reduced = false} = {}) {
  const dom = domFixture(), motion = {matches: reduced}, calls = [], fatals = [];
  const table = createRenderer(dom.tableRoot, {onEvent() {}, onCancel() {}, motion, timers: dom.timers, deferHighlights: true});
  const details = {revision: null, pending: false, locked: false, frozen: false, disposed: false, fail: null,
    apply(view) { this.fail?.('apply', view); this.revision = view.revision; },
    setPending(value) { this.fail?.('pending', value); this.pending = value; },
    setInteractionLocked(value) { this.fail?.('lock', value); this.locked = value; },
    freezeInputs() { this.frozen = true; }, dispose() { this.disposed = true; this.frozen = true; },
  };
  const renderer = createAtomicRenderer({tableRenderer: table, detailsRenderer: details,
    admitView: view => structuredClone(view), onFatal: error => fatals.push(error)});
  const original = {table: composedViewFixture().table, details: {revision: '0'}};
  renderer.apply(original);
  const stock = walk(dom.tableRoot).find(node => node.className === 'stock-badge');
  stock.animate = (frames, options) => {
    assert.equal(details.revision, table.observations().view_revision, 'both pane Views must already agree before animation');
    assert.equal(table.observations().pending, false, 'table controls remain busy until composed unbusy');
    assert.equal(details.pending, false, 'details pane must also complete unbusy before animation');
    const animation = {playState: 'running', cancel() { this.playState = 'idle'; }};
    calls.push({frames, options, animation}); return animation;
  };
  return {...dom, renderer, table, details, motion, calls, fatals, original, stock};
}
test('normal stock highlight starts exactly once after both Views and both busy flags commit', () => {
  const item = fixture(); item.renderer.setPending(true); item.renderer.apply(changed(item.original));
  assert.equal(item.calls.length, 0);
  assert.ok(walk(item.tableRoot).filter(node => node.tagName === 'BUTTON' && node.id !== 'cancel-update').every(node => node.disabled));
  assert.equal(item.document.getElementById('cancel-update').disabled, false, 'Cancel stays enabled while mutation controls are pending');
  item.renderer.setPending(false);
  assert.equal(item.calls.length, 1); assert.equal(item.table.observations().animation_starts, '1');
  assert.equal(item.calls[0].options.duration, 160);
  item.renderer.setPending(false); item.renderer.apply(changed(item.original));
  assert.equal(item.calls.length, 1, 'same revision cannot replay highlight');
});
test('second-pane candidate failure restores both sides and starts no deferred highlight', () => {
  const item = fixture(); item.renderer.setPending(true);
  item.details.fail = (kind, view) => { if (kind === 'apply' && view.revision === '1') throw new Error('detail patch'); };
  assert.throws(() => item.renderer.apply(changed(item.original)), /detail patch/);
  item.renderer.setPending(false);
  assert.equal(item.stock.textContent, '2'); assert.equal(item.details.revision, '0');
  assert.equal(item.calls.length, 0); assert.equal(item.table.observations().animation_starts, '0');
});
test('explicit parent restoration discards deferred candidate highlight before unbusy', () => {
  const item = fixture(); item.renderer.setPending(true); item.renderer.apply(changed(item.original));
  item.renderer.restore(item.original); item.renderer.setPending(false);
  assert.equal(item.calls.length, 0); assert.equal(item.stock.textContent, '2');
});
test('failed second-pane unbusy rolls back flags and discards deferred highlight', () => {
  const item = fixture(); item.renderer.setPending(true); item.renderer.apply(changed(item.original));
  item.details.fail = (kind, value) => { if (kind === 'pending' && value === false) throw new Error('detail unbusy'); };
  assert.throws(() => item.renderer.setPending(false), /detail unbusy/);
  assert.equal(item.calls.length, 0); assert.equal(item.renderer.observations().pending, true);
  item.details.fail = null; item.renderer.setPending(false);
  assert.equal(item.calls.length, 0, 'retry after rollback cannot replay discarded highlight');
});
test('system reduced motion suppresses deferred stock highlight', () => {
  const item = fixture({reduced: true}); item.renderer.setPending(true); item.renderer.apply(changed(item.original)); item.renderer.setPending(false);
  assert.equal(item.calls.length, 0); assert.equal(item.table.observations().animation_starts, '0');
});
test('user Reduce motion change clears an already-deferred stock highlight', () => {
  const item = fixture(); item.renderer.setPending(true); item.renderer.apply(changed(item.original));
  const checkbox = item.document.getElementById('reduce-motion'); checkbox.checked = true; checkbox.dispatch('change');
  item.renderer.setPending(false); assert.equal(item.calls.length, 0);
  checkbox.checked = false; checkbox.dispatch('change'); item.table.flushDeferredHighlight();
  assert.equal(item.calls.length, 0, 'turning preference off cannot resurrect old deferred work');
});
test('capture freeze allows the internal stock View commit but suppresses its effect', () => {
  const item = fixture(); item.renderer.setPending(true); item.renderer.freezeInputs();
  item.renderer.apply(changed(item.original)); item.renderer.setPending(false);
  assert.equal(item.renderer.snapshot().table.revision, '1'); assert.equal(item.calls.length, 0);
  assert.ok(walk(item.tableRoot).filter(node => node.tagName === 'BUTTON').every(node => node.disabled));
});
test('disposal discards pending highlight and cancels a live highlight', () => {
  const pending = fixture(); pending.renderer.setPending(true); pending.renderer.apply(changed(pending.original)); pending.renderer.dispose();
  pending.table.flushDeferredHighlight(); assert.equal(pending.calls.length, 0);
  const live = fixture(); live.renderer.setPending(true); live.renderer.apply(changed(live.original)); live.renderer.setPending(false);
  assert.equal(live.calls.length, 1); live.renderer.dispose(); assert.equal(live.calls[0].animation.playState, 'idle');
});
test('concrete composed profile wires deferral and flush behind its existing adapter API', () => {
  const dom = domFixture(), renderer = createComposedRenderer(dom.tableRoot, dom.detailsRoot, {
    manifest: composedManifestFixture(), onEvent() {}, onCancel() {}, motion: {matches: false}, timers: dom.timers,
  });
  const original = composedViewFixture(); renderer.apply(original);
  const stock = walk(dom.tableRoot).find(node => node.className === 'stock-badge'); let calls = 0;
  stock.animate = () => { calls++; return {cancel() {}}; };
  const next = structuredClone(original); next.table.revision = '1'; next.table.changed_key = next.table.rows[0].key;
  next.table.rows[0].stock_text = '3'; next.table.rows[0].value_text = '3.00'; next.table.units_text = '3'; next.table.total_text = '3.00';
  renderer.setPending(true); renderer.apply(next); assert.equal(calls, 0);
  renderer.setPending(false); assert.equal(calls, 1); assert.equal(renderer.observations().table.animation_starts, '1');
});
