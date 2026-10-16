// Independent protocol fixture. Not compiler output or guest observations.
import {manifestFixture} from './test-fixtures.mjs';
export function composedManifestFixture() {
  const manifest = manifestFixture(), field = (name, type_id) => ({name, type_id});
  const nominal = (id, kind, name, body, arguments_ = []) => ({id, kind, declaration: id, arguments: arguments_, runtime_name: 'fixture.origin#' + name, ...body});
  const variant = (name, fields = []) => ({name, fields});
  manifest.types[2].variants = [variant('Table', [field('event', '9')]), variant('Details', [field('event', '10')])];
  manifest.types[3].fields = [field('table', '11'), field('details', '12')];
  manifest.types.push(
    nominal('9', 'enum', 'TableEvent', {variants: [variant('Tick'), variant('Filter', [field('query', '6')]), variant('Adjust', [field('id', '5'), field('delta', '5')]), variant('Select', [field('id', '5')]), variant('LowOnly', [field('enabled', '13')]), variant('SortBy', [field('order', '16')]), variant('SetTheme', [field('theme', '17')]), variant('Reset')]}),
    nominal('10', 'enum', 'DetailsEvent', {variants: [variant('Close'), variant('Increase'), variant('Decrease')]}),
    nominal('11', 'record', 'TableView', {fields: [field('title', '6'), field('currency', '6'), field('revision', '5'), field('query', '6'), field('low_only', '13'), field('sort', '16'), field('theme', '17'), field('rows', '15'), ...['shown_text', 'units_text', 'total_text', 'low_text', 'changed_key', 'summary'].map(name => field(name, '6'))]}),
    nominal('12', 'record', 'DetailsView', {fields: [field('root', '18')]}),
    {id: '13', kind: 'bool'},
    nominal('14', 'record', 'RowView', {fields: [field('key', '5'), ...['title', 'price_text', 'stock_text', 'value_text'].map(name => field(name, '6')), ...['low', 'selected', 'can_decrease', 'can_increase'].map(name => field(name, '13'))]}),
    {id: '15', kind: 'list', element: '14'},
    nominal('16', 'enum', 'Sort', {variants: ['Sku', 'Stock', 'Value'].map(name => variant(name))}),
    nominal('17', 'enum', 'Theme', {variants: ['System', 'Light', 'Dark'].map(name => variant(name))}),
    nominal('18', 'enum', 'Node', {variants: [variant('Text', [field('key', '6'), field('value', '6')]), variant('Button', [field('key', '6'), field('label', '6'), field('enabled', '13'), field('event', '10')]), variant('Group', [field('key', '6'), field('children', '19')])]}, ['10']),
    {id: '19', kind: 'list', element: '18'},
  );
  return manifest;
}
export function composedViewFixture() {
  const empty = variant => ({variant, fields: {}});
  return {table: {title: 'Inventory', currency: 'USD', revision: '0', query: '', low_only: false, sort: empty('Sku'), theme: empty('System'), rows: [{key: '9007199254740993', title: 'Desk lamp বাংলা', price_text: '1.00', stock_text: '2', value_text: '2.00', low: false, selected: true, can_decrease: true, can_increase: true}], shown_text: '1 of 1', units_text: '2', total_text: '2.00', low_text: '0', changed_key: '', summary: 'One item.'},
    details: {root: {variant: 'Group', fields: {key: 'selection-panel', children: [
      {variant: 'Text', fields: {key: 'selection-title', value: 'Selected: Desk lamp বাংলা'}},
      {variant: 'Button', fields: {key: 'selection-increase', label: 'Increase stock', enabled: true, event: empty('Increase')}},
      {variant: 'Button', fields: {key: 'selection-close', label: 'Close details', enabled: true, event: empty('Close')}},
    ]}}}};
}
export class NodeFixture {
  constructor(document, tag) { this.ownerDocument = document; this.tagName = tag.toUpperCase(); this.children = []; this.dataset = {}; this.listeners = new Map(); this.attributes = new Map(); this.value = ''; this.checked = false; this.disabled = false; this.text = ''; this.classList = {toggle() {}}; this.tabIndex = ['BUTTON', 'INPUT', 'SELECT'].includes(this.tagName) ? 0 : -1; }
  get childNodes() { return this.children; } get parentElement() { return this.parentNode ?? null; }
  append(...nodes) { for (const node of nodes) { node.remove(); this.children.push(node); node.parentNode = this; } }
  replaceChildren(...nodes) { for (const child of this.children) child.parentNode = null; this.children = []; this.text = ''; this.append(...nodes); }
  remove() { if (this.parentNode) this.parentNode.removeChild(this); }
  removeChild(node) { const index = this.children.indexOf(node); if (index < 0) throw new Error('not a child'); this.children.splice(index, 1); node.parentNode = null; if (this.ownerDocument.activeElement === node || node.contains(this.ownerDocument.activeElement)) this.ownerDocument.activeElement = this.ownerDocument.body; return node; }
  insertBefore(node, before) { node.remove(); const index = before === null ? this.children.length : this.children.indexOf(before); if (index < 0) throw new Error('missing sibling'); this.children.splice(index, 0, node); node.parentNode = this; }
  contains(node) { return this === node || this.children.some(child => child.contains(node)); }
  set textContent(value) { this.replaceChildren(); this.text = value; } get textContent() { return this.text + this.children.map(child => child.textContent).join(''); }
  addEventListener(type, callback) { if (!this.listeners.has(type)) this.listeners.set(type, new Set()); this.listeners.get(type).add(callback); }
  removeEventListener(type, callback) { this.listeners.get(type)?.delete(callback); }
  dispatch(type, values = {}) { for (const callback of this.listeners.get(type) ?? []) callback({type, currentTarget: this, target: this, preventDefault() {}, ...values}); }
  setAttribute(name, value) { this.attributes.set(name, value); } getAttribute(name) { return this.attributes.get(name) ?? null; } removeAttribute(name) { this.attributes.delete(name); }
  setCustomValidity(value) { this.validityMessage = value; } getClientRects() { return this.hidden ? [] : [{}]; }
  focus() { this.ownerDocument.activeElement = this; this.ownerDocument.dispatch('focusin', {target: this}); }
}
export function domFixture() {
  const listeners = new Map();
  const document = {createElement(tag) { return new NodeFixture(this, tag); }, getElementById(id) { const find = node => node.id === id ? node : node.children.map(find).find(Boolean); return find(this.body); },
    addEventListener(type, callback) { if (!listeners.has(type)) listeners.set(type, new Set()); listeners.get(type).add(callback); }, removeEventListener(type, callback) { listeners.get(type)?.delete(callback); },
    dispatch(type, event) { for (const callback of listeners.get(type) ?? []) callback(event); }, defaultView: {getComputedStyle: () => ({display: 'block', visibility: 'visible'})},
  };
  document.body = document.createElement('body'); document.documentElement = document.createElement('html'); document.activeElement = document.body;
  const tableRoot = document.createElement('main'), detailsRoot = document.createElement('aside'); document.body.append(tableRoot, detailsRoot);
  const callbacks = new Map(); let sequence = 0;
  const timers = {setTimeout(callback) { callbacks.set(++sequence, callback); return sequence; }, clearTimeout(id) { callbacks.delete(id); }, flush() { const selected = [...callbacks.values()]; callbacks.clear(); selected.forEach(callback => callback()); }};
  return {document, tableRoot, detailsRoot, timers};
}
