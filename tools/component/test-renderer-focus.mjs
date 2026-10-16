// Controlled DOM focus regression; actual browser keyboard proof is separate.
// The stub deliberately models disable/remove/move blur to BODY. It is not
// browser, layout or accessibility certification; actual keyboard proof remains.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createRenderer} from './renderer.mjs';

class NodeFixture {
  constructor(document, tag) {
    this.ownerDocument = document; this.tagName = tag; this.children = []; this.dataset = {};
    this.listeners = new Map(); this.attributes = new Map(); this.value = ''; this.checked = false;
    this._disabled = false; this._hidden = false; this.text = ''; this.tabIndex = 0;
    this.cssVisibility = 'visible'; this.cssDisplay = 'block'; this.focusCalls = 0;
    this.classList = {toggle() {}};
  }
  get parentElement() { return this.parentNode; }
  get disabled() { return this._disabled; }
  set disabled(value) { this._disabled = value; if (value && this.ownerDocument.activeElement === this) this.ownerDocument.activate(this.ownerDocument.body); }
  get hidden() { return this._hidden; }
  set hidden(value) { this._hidden = value; if (value && this.contains(this.ownerDocument.activeElement)) this.ownerDocument.activate(this.ownerDocument.body); }
  append(...nodes) { for (const node of nodes) { node.remove(); this.children.push(node); node.parentNode = this; } }
  replaceChildren(...nodes) { for (const child of [...this.children]) child.remove(); this.append(...nodes); }
  remove() {
    if (this.parentNode) { if (this.contains(this.ownerDocument.activeElement)) this.ownerDocument.activate(this.ownerDocument.body); const parent = this.parentNode; parent.children.splice(parent.children.indexOf(this), 1); this.parentNode = null; }
  }
  insertBefore(node, before) { node.remove(); const index = before === null ? this.children.length : this.children.indexOf(before); this.children.splice(index, 0, node); node.parentNode = this; }
  contains(node) { return this === node || this.children.some(child => child.contains(node)); }
  set textContent(value) { this.replaceChildren(); this.text = value; }
  get textContent() { return this.text + this.children.map(child => child.textContent).join(''); }
  addEventListener(type, callback) { if (!this.listeners.has(type)) this.listeners.set(type, []); this.listeners.get(type).push(callback); }
  dispatch(type, values = {}) { for (const callback of this.listeners.get(type) ?? []) callback({type, currentTarget: this, target: this, preventDefault() {}, ...values}); }
  setAttribute(name, value) { this.attributes.set(name, value); }
  getAttribute(name) { return this.attributes.get(name) ?? null; }
  removeAttribute(name) { this.attributes.delete(name); }
  setCustomValidity(value) { this.validityMessage = value; }
  getClientRects() { for (let node = this; node; node = node.parentNode) if (node.hidden || node.cssDisplay === 'none') return []; return this.ownerDocument.body.contains(this) ? [{}] : []; }
  focus() {
    if (this.disabled || this.hidden || !this.getClientRects().length || this.cssVisibility !== 'visible') throw new Error('attempted unsafe focus');
    this.focusCalls++; this.ownerDocument.activate(this);
  }
}
function fixture() {
  const listeners = new Map();
  const document = {
    createElement(tag) { return new NodeFixture(this, tag); },
    addEventListener(type, callback) { if (!listeners.has(type)) listeners.set(type, new Set()); listeners.get(type).add(callback); },
    removeEventListener(type, callback) { listeners.get(type)?.delete(callback); },
    emit(type, target) { for (const callback of listeners.get(type) ?? []) callback({type, target}); },
    activate(node) { if (this.activeElement !== node) { this.activeElement = node; this.emit('focusin', node); } },
    hasFocus() { return this.windowFocused; }, windowFocused: true,
    defaultView: {getComputedStyle(node) { return {visibility: node.cssVisibility, display: node.cssDisplay}; }},
    getElementById(id) { const find = node => node.id === id ? node : node.children.map(find).find(Boolean); return find(this.body); },
  };
  document.body = document.createElement('body'); document.documentElement = document.body; document.activeElement = document.body;
  const root = document.createElement('main'); document.body.append(root);
  const callbacks = new Map(); let next = 0;
  const timers = {setTimeout(callback) { callbacks.set(++next, callback); return next; }, clearTimeout(id) { callbacks.delete(id); }};
  const events = [], renderer = createRenderer(root, {onEvent: event => events.push(event), onCancel() {}, timers, motion: {matches: true}});
  const row = (key, title) => ({key, title, price_text: '1.00', stock_text: '2', value_text: '2.00', low: false, selected: false, can_decrease: true, can_increase: true});
  const view = {title: 'Inventory', currency: 'USD', revision: '0', query: '', low_only: false, sort: {variant: 'Sku', fields: {}}, theme: {variant: 'System', fields: {}}, rows: [row('102', 'Desk lamp'), row('9007199254740993', 'Canvas notebook')], shown_text: '2 of 2', units_text: '4', total_text: '4.00', low_text: '0', changed_key: '', summary: 'Two items.'};
  renderer.apply(view);
  const all = () => { const walk = node => [node, ...node.children.flatMap(walk)]; return walk(root); };
  const key = value => all().find(node => node.dataset.focusKey === value);
  return {document, root, renderer, view, events, key, listeners};
}

test('Space-equivalent Low stock change regains checkbox focus after disable blur', () => {
  const item = fixture(), low = item.document.getElementById('low-only'); low.focus(); low.checked = true; low.dispatch('change');
  assert.deepEqual(item.events, [{variant: 'LowOnly', fields: {enabled: true}}]);
  item.renderer.setPending(true); assert.ok(item.document.activeElement === item.document.body, 'disabling Low stock should blur to BODY');
  item.renderer.apply({...item.view, revision: '1', low_only: true});
  assert.ok(item.document.activeElement === low, 'Low stock should regain focus after commit'); assert.equal(low.dataset.focusKey, 'toolbar:low-only');
});
test('Sort, Theme and Reset retain stable static focus across a busy boundary', () => {
  for (const id of ['inventory-sort', 'appearance', 'reset-inventory']) {
    const item = fixture(), control = item.document.getElementById(id); control.focus(); item.renderer.setPending(true);
    assert.ok(item.document.activeElement === item.document.body, 'busy static control should blur to BODY'); item.renderer.apply({...item.view, revision: '1'}); assert.ok(item.document.activeElement === control, id + ' should regain focus');
  }
});
test('row focus survives disable blur and keyed reorder with the same DOM node', () => {
  const item = fixture(), select = item.key('select:9007199254740993'); select.focus(); item.renderer.setPending(true);
  item.renderer.apply({...item.view, revision: '1', rows: [...item.view.rows].reverse()});
  assert.ok(item.document.activeElement === select, 'row selection should regain focus after busy reorder'); assert.ok(item.key('select:9007199254740993') === select, 'keyed row selection should keep the same DOM node');
  item.renderer.apply({...item.view, revision: '2'}); assert.ok(item.document.activeElement === select, 'row focus should survive a direct keyed reorder');
});
test('newer search/IME focus and selection are not stolen by an older checkbox', () => {
  const item = fixture(), low = item.document.getElementById('low-only'), search = item.document.getElementById('inventory-search');
  low.focus(); item.renderer.setPending(true); search.focus(); search.value = 'বাংলা'; search.selectionStart = 1; search.selectionEnd = 4; search.dispatch('compositionstart');
  const calls = search.focusCalls; item.renderer.apply({...item.view, revision: '1', low_only: true});
  assert.ok(item.document.activeElement === search, 'newer composing Search should retain focus'); assert.equal(search.value, 'বাংলা'); assert.equal(search.selectionStart, 1); assert.equal(search.selectionEnd, 4); assert.equal(search.focusCalls, calls);
});
test('a newer focus that later disappears still invalidates old recovery', () => {
  const item = fixture(), low = item.document.getElementById('low-only'); low.focus(); item.renderer.setPending(true);
  const external = item.document.createElement('button'); item.document.body.append(external); external.focus(); external.remove();
  assert.ok(item.document.activeElement === item.document.body, 'removed newer target should leave BODY active'); item.renderer.apply({...item.view, revision: '1'}); assert.ok(item.document.activeElement === item.document.body, 'commit must not resurrect an older focus owner');
});
test('new pointer intent on an unfocusable area prevents stale focus stealing', () => {
  const item = fixture(), low = item.document.getElementById('low-only'); low.focus(); item.renderer.setPending(true); item.document.emit('pointerdown', item.document.body);
  item.renderer.apply({...item.view, revision: '1'}); assert.ok(item.document.activeElement === item.document.body, 'new pointer intent must prevent stale restoration');
});
test('a newly disabled stock button falls back to its row selection control', () => {
  const item = fixture(), decrease = item.key('decrease:102'); decrease.focus(); item.renderer.setPending(true);
  const rows = item.view.rows.map(row => row.key === '102' ? {...row, stock_text: '0', value_text: '0.00', can_decrease: false} : row);
  item.renderer.apply({...item.view, revision: '1', rows, units_text: '2', total_text: '2.00'});
  assert.ok(item.document.activeElement === item.key('select:102'), 'disabled Decrease should fall back to row Select');
});
test('removed row or hidden scroll region falls back to visible Search', () => {
  for (const focusKey of ['select:102', 'region:table']) {
    const item = fixture(); item.key(focusKey).focus(); item.renderer.setPending(true);
    item.renderer.apply({...item.view, revision: '1', rows: [], shown_text: '0 of 2'});
    assert.ok(item.document.activeElement === item.document.getElementById('inventory-search'), 'removed or hidden target should fall back to Search');
  }
});
test('Cancel completion never tries to focus its newly disabled button', () => {
  const item = fixture(); item.key('increase:102').focus(); item.renderer.setPending(true); const cancel = item.document.getElementById('cancel-update'); cancel.focus();
  item.renderer.setPending(false); assert.equal(cancel.disabled, true); assert.ok(item.document.activeElement === item.document.getElementById('inventory-search'), 'disabled Cancel should fall back to Search');
});
test('interaction lock restores its owner but preserves newer scroll focus', () => {
  const item = fixture(), low = item.document.getElementById('low-only'); low.focus(); item.renderer.setInteractionLocked(true); assert.ok(item.document.activeElement === item.document.body, 'interaction lock should blur disabled owner');
  item.renderer.setInteractionLocked(false); assert.ok(item.document.activeElement === low, 'unlock should restore the owned control');
  item.renderer.setInteractionLocked(true); const region = item.key('region:table'); region.focus(); item.renderer.setInteractionLocked(false); assert.ok(item.document.activeElement === region, 'unlock must retain newer scroll-region focus');
});
test('frozen and disposed states do not restore focus', () => {
  for (const mode of ['freeze', 'dispose']) {
    const item = fixture(); item.document.getElementById('low-only').focus(); item.renderer.setPending(true);
    if (mode === 'freeze') { item.renderer.freezeInputs(); item.renderer.setPending(false); }
    else if (mode === 'dispose') { item.renderer.dispose(); assert.equal(item.listeners.get('focusin').size, 0); assert.equal(item.listeners.get('pointerdown').size, 0); }
    assert.ok(item.document.activeElement === item.document.body, mode + ' must not restore focus');
  }
});
test('captured DOM ownership restores Low stock even when hasFocus stays false', () => {
  const item = fixture(); item.document.windowFocused = false;
  const low = item.document.getElementById('low-only'); low.focus(); assert.equal(item.document.hasFocus(), false);
  item.renderer.setPending(true); assert.ok(item.document.activeElement === item.document.body, 'disabled owner should blur while window focus remains false'); assert.equal(item.document.hasFocus(), false);
  item.renderer.apply({...item.view, revision: '1', low_only: true});
  assert.ok(item.document.activeElement === low, 'DOM-owned Low stock should regain focus independently of hasFocus'); assert.equal(item.document.hasFocus(), false);
});
test('hidden fallback targets are never focused', () => {
  const item = fixture(), low = item.document.getElementById('low-only'), search = item.document.getElementById('inventory-search'); low.focus(); item.renderer.setPending(true); low.hidden = true; search.hidden = true;
  item.renderer.apply({...item.view, revision: '1', rows: [], shown_text: '0 of 2'}); assert.ok(item.document.activeElement === item.document.body, 'hidden fallback targets must never receive focus');
});
