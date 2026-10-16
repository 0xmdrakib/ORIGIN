// Controlled semantic-tree/DOM fault regressions; actual browser proof is separate.
// Controlled DOM faults are not browser/keyboard/accessibility certification.
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createTreeRenderer, prepareTree, PROVISIONAL_LIMITS} from './tree-renderer.mjs';

const freshView = () => JSON.parse(readFileSync(new URL('./fixtures/tree-initial-view.json', import.meta.url), 'utf8'));
const leftEvent = () => ({variant: 'Left', fields: {event: {variant: 'Increment', fields: {}}}});
const node = (variant, fields) => ({variant, fields});
const buttonNode = key => node('Button', {key, label: 'Increase ' + key, enabled: true, event: leftEvent()});
function typedEvent(value) {
  assert.deepEqual(Object.keys(value).sort(), ['fields', 'variant']);
  assert.ok(['Left', 'Right'].includes(value.variant));
  assert.deepEqual(Object.keys(value.fields), ['event']);
  assert.deepEqual(value.fields.event, {variant: 'Increment', fields: {}});
}

class Element {
  constructor(document, tag) {
    this.ownerDocument = document; this.tagName = tag.toUpperCase(); this.children = []; this.parentElement = null;
    this.listeners = new Map(); this.attributes = new Map(); this.text = ''; this._disabled = false;
    this.hidden = false; this.inert = false; this.cssDisplay = 'block'; this.cssVisibility = 'visible'; this.focusCalls = 0;
  }
  get childNodes() { return this.children; }
  get disabled() { return this._disabled; }
  set disabled(value) {
    this._disabled = value;
    if (value && this.ownerDocument.activeElement === this) this.ownerDocument.activate(this.ownerDocument.body);
    if (this.ownerDocument.failDisabled) { if (this.ownerDocument.failDisabled !== 'always') this.ownerDocument.failDisabled--; throw new Error('controlled disabled setter failure'); }
  }
  get textContent() { return this.text + this.children.map(child => child.textContent).join(''); }
  set textContent(value) {
    for (const child of [...this.children]) this.removeChild(child); this.text = value;
    if (this.ownerDocument.failText) { if (this.ownerDocument.failText !== 'always') this.ownerDocument.failText--; throw new Error('controlled text setter failure'); }
  }
  set innerHTML(_) { throw new Error('innerHTML is forbidden'); }
  append(...nodes) { for (const item of nodes) this.insertBefore(item, null); }
  removeChild(child) {
    const index = this.children.indexOf(child); if (index < 0) throw new Error('child absent');
    if (child.contains(this.ownerDocument.activeElement)) this.ownerDocument.activate(this.ownerDocument.body);
    this.children.splice(index, 1); child.parentElement = null; return child;
  }
  remove() { this.parentElement?.removeChild(this); }
  insertBefore(child, before) {
    if (this.ownerDocument.failInsert) { if (this.ownerDocument.failInsert !== 'always') this.ownerDocument.failInsert--; throw new Error('controlled insertion failure'); }
    child.remove(); const index = before === null ? this.children.length : this.children.indexOf(before);
    if (index < 0) throw new Error('reference absent'); this.children.splice(index, 0, child); child.parentElement = this; return child;
  }
  contains(node) { return this === node || this.children.some(child => child.contains(node)); }
  setAttribute(name, value) { this.attributes.set(name, value); }
  getAttribute(name) { return this.attributes.get(name) ?? null; }
  addEventListener(type, callback) { if (!this.listeners.has(type)) this.listeners.set(type, new Set()); this.listeners.get(type).add(callback); }
  removeEventListener(type, callback) { this.listeners.get(type)?.delete(callback); }
  click() { for (const callback of this.listeners.get('click') ?? []) callback({target: this}); }
  getClientRects() { for (let item = this; item; item = item.parentElement) if (item.hidden || item.cssDisplay === 'none') return []; return this.ownerDocument.body.contains(this) ? [{}] : []; }
  focus() { if (this.disabled || this.hidden || this.inert || !this.getClientRects().length) throw new Error('unsafe focus'); this.focusCalls++; this.ownerDocument.activate(this); }
}
function fixture({limits = {}, validateEvent = typedEvent} = {}) {
  const listeners = new Map(), created = [], events = [];
  const document = {
    createElement(tag) { const element = new Element(this, tag); created.push(element); return element; },
    addEventListener(type, callback) { if (!listeners.has(type)) listeners.set(type, new Set()); listeners.get(type).add(callback); },
    removeEventListener(type, callback) { listeners.get(type)?.delete(callback); },
    emit(type, target) { for (const callback of listeners.get(type) ?? []) callback({target}); },
    activate(element) { if (this.activeElement !== element) { this.activeElement = element; this.emit('focusin', element); } },
    hasFocus() { return false; },
    defaultView: {getComputedStyle(element) { return {display: element.cssDisplay, visibility: element.cssVisibility}; }},
  };
  document.body = document.createElement('body'); document.documentElement = document.body; document.activeElement = document.body;
  const root = document.createElement('main'); document.body.append(root);
  const renderer = createTreeRenderer(root, {validateEvent, onEvent: event => events.push(event), limits});
  const walk = element => [element, ...element.children.flatMap(walk)];
  const findButton = label => walk(root).find(element => element.tagName === 'BUTTON' && element.textContent === label);
  const snapshot = () => { const copy = element => ({tag: element.tagName, text: element.text, disabled: element.disabled, children: element.children.map(copy)}); return copy(root); };
  return {document, root, renderer, events, created, listeners, findButton, snapshot};
}
const leftButton = item => item.findButton('Increase left counter');
const rightButton = item => item.findButton('Increase right counter');

test('closed tree uses native buttons and textContent for hostile literal text', () => {
  const item = fixture(), view = freshView(); view.root.fields.children[0].fields.children[0].fields.value = '<img src=x onerror=alert(1)><script>alert(2)</script>';
  item.renderer.apply(view);
  assert.equal(item.renderer.observations().nodes, '7'); assert.equal(item.renderer.observations().controls, '2');
  assert.equal(leftButton(item).type, 'button'); assert.match(item.root.textContent, /<script>alert\(2\)<\/script>/);
  assert.ok(item.created.every(element => ['BODY', 'MAIN', 'DIV', 'SPAN', 'BUTTON'].includes(element.tagName)));
});

test('typed events are bounded owned frozen data independent of caller mutation', () => {
  const item = fixture(), view = freshView(); item.renderer.apply(view);
  view.root.fields.children[0].fields.children[1].fields.event.fields.event.variant = 'Unknown';
  leftButton(item).click(); assert.deepEqual(item.events, [leftEvent()]);
  assert.equal(Object.isFrozen(item.events[0]), true); assert.equal(Object.isFrozen(item.events[0].fields.event.fields), true);
  assert.throws(() => { item.events[0].fields.event.variant = 'Unknown'; }, TypeError);
});

test('late invalid node and duplicate global key reject before any DOM creation/change', () => {
  for (const mutation of [view => { view.root.fields.children[1].fields.children[1].variant = 'Html'; }, view => { view.root.fields.children[1].fields.key = 'left'; }]) {
    const item = fixture(); item.renderer.apply(freshView()); const before = item.snapshot(), count = item.created.length, owned = leftButton(item);
    const next = freshView(); mutation(next); assert.throws(() => item.renderer.apply(next), TypeError);
    assert.deepEqual(item.snapshot(), before); assert.equal(item.created.length, count); assert.ok(leftButton(item) === owned, 'reject must retain the owned button');
  }
});

test('tree and nested event accessors are rejected without invoking getters', () => {
  for (const atTree of [true, false]) {
    const item = fixture(); item.renderer.apply(freshView()); const before = item.snapshot(); let called = 0;
    const next = freshView();
    const target = atTree ? next.root.fields : next.root.fields.children[0].fields.children[1].fields.event.fields;
    Object.defineProperty(target, atTree ? 'children' : 'event', {enumerable: true, get() { called++; throw new Error('must never execute'); }});
    assert.throws(() => item.renderer.apply(next), /accessor/); assert.equal(called, 0); assert.deepEqual(item.snapshot(), before);
  }
});

test('cyclic and unsupported event authority rejects with unchanged DOM', () => {
  const values = [42, 1n, undefined, () => {}, new Date(), Object.create({hiddenAuthority: true})];
  const cycle = {}; cycle.self = cycle; values.push(cycle);
  const symbol = {}; symbol[Symbol('authority')] = true; values.push(symbol);
  const hidden = {}; Object.defineProperty(hidden, 'authority', {value: true}); values.push(hidden);
  for (const value of values) {
    const item = fixture(); item.renderer.apply(freshView()); const before = item.snapshot(), next = freshView();
    next.root.fields.children[0].fields.children[1].fields.event = value;
    assert.throws(() => item.renderer.apply(next)); assert.deepEqual(item.snapshot(), before); assert.equal(item.events.length, 0);
  }
});

test('huge event list/record reject before typed callback or DOM mutation', () => {
  for (const huge of [Array(1000000), Object.fromEntries(Array.from({length: 100}, (_, index) => ['field' + index, null]))]) {
    let called = 0; const item = fixture({limits: {eventNodes: 16}, validateEvent(value) { called++; typedEvent(value); }});
    item.renderer.apply(freshView()); called = 0; const before = item.snapshot(), next = freshView();
    next.root.fields.children[0].fields.children[1].fields.event = huge;
    assert.throws(() => item.renderer.apply(next), /capacity/); assert.equal(called, 0); assert.deepEqual(item.snapshot(), before);
  }
});

test('event depth and UTF-8 aggregate budgets reject before DOM mutation', () => {
  for (const mode of ['depth', 'text']) {
    const item = fixture({limits: mode === 'depth' ? {eventDepth: 8} : {textBytes: 1024}}); item.renderer.apply(freshView());
    const before = item.snapshot(), next = freshView(); let value = mode === 'text' ? '🧪'.repeat(1024) : null;
    if (mode === 'depth') for (let index = 0; index < 20; index++) value = {nested: value};
    next.root.fields.children[0].fields.children[1].fields.event = value;
    assert.throws(() => item.renderer.apply(next), /capacity/); assert.deepEqual(item.snapshot(), before);
  }
});

test('event aggregate-node admission includes repeated buttons', () => {
  const item = fixture({limits: {eventTotalNodes: 12}}); item.renderer.apply(freshView()); const before = item.snapshot();
  const next = {root: node('Group', {key: 'root', children: [buttonNode('one'), buttonNode('two'), buttonNode('three')]})};
  assert.throws(() => item.renderer.apply(next), /capacity/); assert.deepEqual(item.snapshot(), before);
});

test('provisional 128 controls admit 48 row-style controls and reject 129', () => {
  assert.equal(PROVISIONAL_LIMITS.controls, 128);
  const item = fixture(), tree = count => ({root: node('Group', {key: 'root', children: Array.from({length: count}, (_, index) => buttonNode('button-' + index))})});
  item.renderer.apply(tree(48)); assert.equal(item.renderer.observations().controls, '48'); const before = item.snapshot();
  assert.throws(() => item.renderer.apply(tree(129)), /control capacity/); assert.deepEqual(item.snapshot(), before);
});

test('key, text, unknown field and lowered tree limits are checked before mutation', () => {
  const mutations = [
    view => { view.root.fields.key = 'shell\n'; }, view => { view.root.fields.key = 'x'.repeat(65); },
    view => { view.root.fields.children[0].fields.children[0].fields.value = '\ud800'; },
    view => { view.root.fields.children[0].fields.children[1].fields.label = ''; },
    view => { view.root.fields.children[1].fields.rawHtml = '<b>bad</b>'; },
  ];
  for (const mutate of mutations) { const item = fixture(); item.renderer.apply(freshView()); const before = item.snapshot(), next = freshView(); mutate(next); assert.throws(() => item.renderer.apply(next)); assert.deepEqual(item.snapshot(), before); }
  assert.throws(() => prepareTree(freshView(), {validateEvent: typedEvent, limits: {depth: 2}}), /capacity/);
  assert.throws(() => prepareTree(freshView(), {validateEvent: typedEvent, limits: {nodes: 6}}), /capacity/);
  assert.throws(() => prepareTree(freshView(), {validateEvent: typedEvent, limits: {controls: true}}), /limit/);
  assert.throws(() => prepareTree(freshView(), {validateEvent: typedEvent, limits: {nodes: 513}}), /limit/);
});

test('busy disable and keyed reorder retain the exact owned button without OS focus', () => {
  const item = fixture(); item.renderer.apply(freshView()); const owned = leftButton(item); owned.focus();
  assert.equal(item.document.hasFocus(), false); item.renderer.setPending(true);
  assert.ok(item.document.activeElement === item.document.body, 'busy disable should blur');
  const next = freshView(); next.root.fields.children.reverse(); item.renderer.apply(next);
  assert.ok(leftButton(item) === owned, 'same key/kind/parent should keep the DOM node'); assert.ok(item.document.activeElement === owned, 'owned focus should return after reorder');
});

test('newer external editor focus/selection is not stolen by old recovery', () => {
  const item = fixture(); item.renderer.apply(freshView()); leftButton(item).focus(); item.renderer.setPending(true);
  const editor = item.document.createElement('input'); item.document.body.append(editor); editor.focus(); editor.value = 'বাংলা'; editor.selectionStart = 1; editor.selectionEnd = 4;
  item.renderer.apply(freshView()); assert.ok(item.document.activeElement === editor, 'newer editor owns focus');
  assert.equal(editor.value, 'বাংলা'); assert.equal(editor.selectionStart, 1); assert.equal(editor.selectionEnd, 4);
});

test('removed newer focus and newer pointer intent invalidate old focus ownership', () => {
  for (const mode of ['removed-focus', 'pointer']) {
    const item = fixture(); item.renderer.apply(freshView()); leftButton(item).focus(); item.renderer.setPending(true);
    if (mode === 'removed-focus') { const external = item.document.createElement('button'); item.document.body.append(external); external.focus(); external.remove(); }
    else item.document.emit('pointerdown', item.document.body);
    item.renderer.apply(freshView()); assert.ok(item.document.activeElement === item.document.body, mode + ' must not resurrect an older owner');
  }
});

test('disabled owner falls back to a safe button, or leaves BODY when none exists', () => {
  for (const none of [false, true]) {
    const item = fixture(); item.renderer.apply(freshView()); leftButton(item).focus(); item.renderer.setPending(true);
    const next = freshView(); next.root.fields.children[0].fields.children[1].fields.enabled = false;
    if (none) next.root.fields.children[1].fields.children[1].fields.enabled = false;
    item.renderer.apply(next); assert.ok(item.document.activeElement === (none ? item.document.body : rightButton(item)), 'fallback must be enabled and owned');
  }
});

test('hidden/inert fallback candidates are never focused', () => {
  const item = fixture(); item.renderer.apply(freshView()); leftButton(item).focus(); item.renderer.setPending(true); rightButton(item).inert = true;
  const next = freshView(); next.root.fields.children[0].fields.children[1].fields.enabled = false;
  item.renderer.apply(next); assert.ok(item.document.activeElement === item.document.body, 'inert fallback must not receive focus');
});

test('same key moved to a different parent replaces node and releases its old binding', () => {
  const item = fixture(); item.renderer.apply(freshView()); const old = leftButton(item), next = freshView(); next.root.fields.children[0].fields.key = 'new-left-owner';
  item.renderer.apply(next); assert.ok(leftButton(item) !== old, 'changed parent ownership must not reuse the old node');
  old.click(); assert.equal(item.events.length, 0); leftButton(item).click(); assert.equal(item.events.length, 1);
});

test('pending/lock/freeze/dispose gate bindings and disposal removes ownership listeners', () => {
  const item = fixture(); item.renderer.apply(freshView()); const button = leftButton(item); button.focus();
  item.renderer.setPending(true); button.click(); assert.equal(item.events.length, 0);
  item.renderer.setPending(false); assert.ok(item.document.activeElement === button, 'idle should restore the owned button');
  item.renderer.setInteractionLocked(true); button.click(); assert.equal(item.events.length, 0);
  item.renderer.setInteractionLocked(false); button.click(); assert.equal(item.events.length, 1);
  item.renderer.freezeInputs(); item.renderer.apply(freshView()); button.click(); assert.equal(item.events.length, 1);
  item.renderer.dispose(); button.click(); assert.equal(item.events.length, 1);
  assert.equal(item.listeners.get('focusin').size, 0); assert.equal(item.listeners.get('pointerdown').size, 0);
});

test('partial DOM mutation restores the previous validated tree before returning failure', () => {
  const item = fixture(); item.renderer.apply(freshView()); const before = item.snapshot(), old = leftButton(item), next = freshView();
  next.root.fields.children[0].fields.children[0].fields.value = 'candidate text'; next.root.fields.children.reverse(); item.document.failInsert = 1;
  assert.throws(() => item.renderer.apply(next), /insertion failure/); assert.deepEqual(item.snapshot(), before);
  assert.ok(leftButton(item) === old, 'rollback should retain the old owned node'); assert.equal(item.renderer.observations().applications, '1'); assert.equal(item.renderer.observations().fatal_visible_state, false);
});

test('failed restoration blocks future events and reports visible-state uncertainty', () => {
  const item = fixture(); item.renderer.apply(freshView()); const next = freshView(); next.root.fields.children[0].fields.children[0].fields.value = 'candidate'; item.document.failText = 'always';
  assert.throws(() => item.renderer.apply(next), /visible state is uncertain/); assert.equal(item.renderer.observations().fatal_visible_state, true);
  leftButton(item).click(); assert.equal(item.events.length, 0); assert.throws(() => item.renderer.apply(freshView()), /uncertain/); item.renderer.dispose();
});

test('busy flag failure rolls back flags; a second restoration failure blocks the renderer', () => {
  for (const fatal of [false, true]) {
    const item = fixture(); item.renderer.apply(freshView()); item.document.failDisabled = fatal ? 'always' : 1;
    assert.throws(() => item.renderer.setPending(true)); assert.equal(item.renderer.observations().pending, false);
    assert.equal(item.renderer.observations().fatal_visible_state, fatal);
    if (!fatal) { leftButton(item).click(); assert.equal(item.events.length, 1); }
    else { leftButton(item).click(); assert.equal(item.events.length, 0); }
    item.renderer.dispose();
  }
});

test('async and reentrant typed validators cannot mutate DOM or start a render', () => {
  const asyncItem = fixture({validateEvent: () => Promise.resolve(true)});
  assert.throws(() => asyncItem.renderer.apply(freshView()), /synchronously/); assert.equal(asyncItem.root.children.length, 0);
  let renderer;
  const item = fixture({validateEvent() { renderer.setPending(true); }}); renderer = item.renderer;
  assert.throws(() => renderer.apply(freshView()), /reentrant/); assert.equal(item.root.children.length, 0);
});

test('disposal during trusted validation aborts before creating candidate DOM', () => {
  let renderer;
  const item = fixture({validateEvent(value) { typedEvent(value); renderer.dispose(); }}); renderer = item.renderer;
  const created = item.created.length;
  assert.throws(() => renderer.apply(freshView()), /ended during validation/);
  assert.equal(item.created.length, created); assert.equal(item.root.children.length, 0);
  assert.equal(item.renderer.observations().disposed, true);
  assert.equal(item.listeners.get('focusin').size, 0);
});
