// Controlled DOM protocol fixture, not a browser/layout/a11y attestation.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createRenderer, validateView} from './renderer.mjs';
class NodeFixture {
  constructor(document, tag) { this.ownerDocument = document; this.tagName = tag; this.children = []; this.dataset = {}; this.listeners = new Map(); this.attributes = new Map(); this.value = ''; this.checked = false; this.disabled = false; this.text = ''; this.classList = {toggle() {}}; }
  append(...nodes) { for (const node of nodes) { node.remove(); this.children.push(node); node.parentNode = this; } }
  replaceChildren(...nodes) { for (const child of this.children) child.parentNode = null; this.children = []; this.append(...nodes); }
  remove() { if (this.parentNode) { const parent = this.parentNode; parent.children.splice(parent.children.indexOf(this), 1); this.parentNode = null; } }
  insertBefore(node, before) { node.remove(); const index = before === null ? this.children.length : this.children.indexOf(before); this.children.splice(index, 0, node); node.parentNode = this; }
  contains(node) { return this === node || this.children.some(child => child.contains(node)); }
  set textContent(value) { this.replaceChildren(); this.text = value; } get textContent() { return this.text + this.children.map(child => child.textContent).join(''); }
  addEventListener(type, callback) { if (!this.listeners.has(type)) this.listeners.set(type, []); this.listeners.get(type).push(callback); }
  dispatch(type, values = {}) { for (const callback of this.listeners.get(type) ?? []) callback({type, currentTarget: this, preventDefault() {}, ...values}); }
  setAttribute(name, value) { this.attributes.set(name, value); } removeAttribute(name) { this.attributes.delete(name); }
  setCustomValidity(value) { this.validityMessage = value; } focus() { this.ownerDocument.activeElement = this; }
}
function fixture() {
  const document = {createElement(tag) { return new NodeFixture(this, tag); }, getElementById(id) { const find = node => node.id === id ? node : node.children.map(find).find(Boolean); return find(this.body); }};
  document.body = document.createElement('body'); document.activeElement = document.body;
  const root = document.createElement('main'); document.body.append(root); const callbacks = new Map(); let sequence = 0;
  const timers = {setTimeout(callback) { callbacks.set(++sequence, callback); return sequence; }, clearTimeout(id) { callbacks.delete(id); }, flush() { const selected = [...callbacks.values()]; callbacks.clear(); selected.forEach(callback => callback()); }};
  const events = [], renderer = createRenderer(root, {onEvent: event => events.push(event), onCancel() {}, timers, motion: {matches: true}});
  const view = {title: 'Inventory', currency: 'USD', revision: '0', query: '', low_only: false, sort: {variant: 'Sku', fields: {}}, theme: {variant: 'System', fields: {}}, rows: [{key: '9007199254740993', title: 'Desk lamp', price_text: '1.00', stock_text: '2', value_text: '2.00', low: false, selected: false, can_decrease: true, can_increase: true}], shown_text: '1 of 1', units_text: '2', total_text: '2.00', low_text: '0', changed_key: '', summary: 'One item.'};
  renderer.apply(view); return {document, renderer, timers, events, view};
}
test('typed draft survives busy render before debounce and queues the actual query', () => {
  const item = fixture(), search = item.document.getElementById('inventory-search');
  search.value = ' lamp'; search.dispatch('input', {isComposing: false});
  item.renderer.setPending(true); assert.equal(search.value, ' lamp'); item.timers.flush();
  assert.deepEqual(item.events, [{variant: 'Filter', fields: {query: ' lamp'}}]);
  item.renderer.apply({...item.view, revision: '1'}); assert.equal(search.value, ' lamp');
  item.renderer.apply({...item.view, revision: '2', query: ' lamp', rows: [], shown_text: '0 of 1'}); assert.equal(search.value, ' lamp');
});
test('composition draft survives an overlapping commit and submits exactly once', () => {
  const item = fixture(), search = item.document.getElementById('inventory-search'); search.dispatch('compositionstart');
  search.value = 'বাংলা'; search.dispatch('compositionupdate'); search.dispatch('input', {isComposing: true}); item.renderer.setPending(true); item.timers.flush(); assert.equal(item.events.length, 0);
  search.dispatch('compositionend'); search.dispatch('input', {isComposing: false}); item.timers.flush(); assert.deepEqual(item.events, [{variant: 'Filter', fields: {query: 'বাংলা'}}]);
});
test('explicit cancellation discards uncommitted draft and pending timer', () => {
  const item = fixture(), search = item.document.getElementById('inventory-search'); search.value = 'draft'; search.dispatch('input'); item.renderer.clearDraft(); item.timers.flush(); assert.equal(search.value, ''); assert.equal(item.events.length, 0);
});
test('capture freezes new input and drains the already-owned pending draft once', () => {
  const item = fixture(), search = item.document.getElementById('inventory-search'); search.value = ' lamp'; search.dispatch('input');
  item.renderer.freezeInputs(); const owned = item.renderer.takeOwnedFilter(); assert.deepEqual(owned, {variant: 'Filter', fields: {query: ' lamp'}}); assert.equal(search.disabled, true);
  search.value = 'new unadmitted query'; search.dispatch('input'); item.timers.flush(); assert.equal(item.events.length, 0); assert.equal(item.renderer.observations().filter_draft, ' lamp');
});
test('conformance lock disables controls, preserves owned draft and reconciles on release', () => {
  const item = fixture(), search = item.document.getElementById('inventory-search'), low = item.document.getElementById('low-only'), sort = item.document.getElementById('inventory-sort');
  search.value = ' lamp'; search.dispatch('input'); item.renderer.setInteractionLocked(true);
  const owned = item.renderer.takeOwnedFilter(); assert.deepEqual(owned, {variant: 'Filter', fields: {query: ' lamp'}});
  for (const control of [search, low, sort, item.document.getElementById('appearance'), item.document.getElementById('reduce-motion')]) assert.equal(control.disabled, true);
  low.checked = true; low.dispatch('change'); sort.value = 'Stock'; sort.dispatch('change'); search.value = 'ignored'; search.dispatch('input'); item.timers.flush(); assert.equal(item.events.length, 0);
  item.renderer.apply({...item.view, revision: '1', query: ' lamp'}); assert.equal(low.disabled, true);
  item.renderer.setInteractionLocked(false); assert.equal(low.disabled, false); assert.equal(low.checked, false); assert.equal(sort.value, 'Sku'); assert.equal(search.value, ' lamp');
});
test('View validation rejects executable markup fields and numeric narrowing', () => {
  const item = fixture(); const hostile = structuredClone(item.view); hostile.title = '<script>alert(1)</script>'; item.renderer.apply(hostile); assert.equal(item.document.body.textContent.includes(hostile.title), true);
  const wrong = structuredClone(item.view); wrong.rows[0].key = 9007199254740993; assert.throws(() => validateView(wrong));
  const extra = structuredClone(item.view); extra.html = '<img>'; assert.throws(() => validateView(extra));
});
