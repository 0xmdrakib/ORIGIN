// Bounded semantic tree adapter for the provisional Text/Button/Group View.
// The caller must first validate the complete component DTO against its manifest.

export const PROVISIONAL_LIMITS = Object.freeze({
  nodes: 512, depth: 16, controls: 128, keyBytes: 64, textScalars: 512,
  textBytes: 262144, eventNodes: 4096, eventDepth: 32, eventTotalNodes: 16384,
});
const encoder = new TextEncoder();
const own = (value, key) => Object.prototype.hasOwnProperty.call(value, key);
const fail = message => { throw new TypeError('Semantic tree: ' + message); };

function dataProperties(value, label, allowed = null, maximum = 16) {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) fail(label + ' must be a data record');
  const prototype = Object.getPrototypeOf(value);
  if (prototype !== null && prototype !== Object.prototype) fail(label + ' has an unsupported prototype');
  const entries = [];
  // Stop enumerable-field traversal before building a large entry/clone array.
  // Plain JSON is the input model; same-realm hostile Proxies are not a sandbox.
  for (const key in value) {
    if (!own(value, key)) fail(label + ' has inherited enumerable fields');
    if (entries.length >= (allowed?.length ?? maximum)) fail(label + ' field capacity');
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    if (!descriptor || !descriptor.enumerable || !own(descriptor, 'value')) fail(label + ' has an accessor or hidden field');
    entries.push([key, descriptor.value]);
  }
  const keys = Reflect.ownKeys(value);
  if (keys.length !== entries.length || keys.some(key => typeof key !== 'string')) fail(label + ' has a hidden or symbol field');
  if (allowed && (keys.length !== allowed.length || allowed.some(key => !keys.includes(key)))) fail(label + ' has unknown or missing fields');
  return entries;
}
function record(value, allowed, label) { return Object.fromEntries(dataProperties(value, label, allowed)); }
function limitsFor(overrides = {}) {
  const entries = dataProperties(overrides, 'limits');
  const limits = {...PROVISIONAL_LIMITS};
  for (const [key, value] of entries) {
    if (!own(limits, key) || !Number.isSafeInteger(value) || value < 1 || value > limits[key]) fail('invalid or increased limit ' + key);
    limits[key] = value;
  }
  return Object.freeze(limits);
}
function utf8(value, label, remaining) {
  if (typeof value !== 'string' || value.length > remaining) fail(label + ' text capacity');
  let scalars = 0;
  for (let index = 0; index < value.length; index++, scalars++) {
    const code = value.charCodeAt(index);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = value.charCodeAt(++index);
      if (!(next >= 0xdc00 && next <= 0xdfff)) fail(label + ' has an unpaired surrogate');
    } else if (code >= 0xdc00 && code <= 0xdfff) fail(label + ' has an unpaired surrogate');
  }
  const bytes = encoder.encode(value).length;
  if (bytes > remaining) fail(label + ' text capacity');
  return {bytes, scalars};
}
function takeText(value, label, budget, limits, scalarLimit = null) {
  const size = utf8(value, label, limits.textBytes - budget.textBytes);
  if (scalarLimit !== null && size.scalars > scalarLimit) fail(label + ' scalar capacity');
  budget.textBytes += size.bytes;
  return value;
}
function dataArray(value, label, maximum) {
  if (!Array.isArray(value) || Object.getPrototypeOf(value) !== Array.prototype) fail(label + ' must be a plain data list');
  const length = Object.getOwnPropertyDescriptor(value, 'length')?.value;
  if (!Number.isSafeInteger(length) || length > maximum) fail(label + ' list capacity');
  const keys = Reflect.ownKeys(value);
  if (keys.length !== length + 1) fail(label + ' must be dense with no extra fields');
  const entries = [];
  for (let index = 0; index < length; index++) {
    const descriptor = Object.getOwnPropertyDescriptor(value, String(index));
    if (!descriptor || !descriptor.enumerable || !own(descriptor, 'value')) fail(label + ' has a hole or accessor');
    entries.push([String(index), descriptor.value]);
  }
  return entries;
}

// Iterative, bounded ownership transfer. No getters, stringify, structuredClone,
// arbitrary authority objects or recursive traversal before checking its bounds.
function ownEvent(value, budget, limits, validateEvent) {
  const holder = {}, active = new WeakSet(), containers = [];
  const tasks = [{value, depth: 1, target: holder, key: 'event'}];
  let nodes = 0;
  while (tasks.length) {
    const task = tasks.pop();
    if (task.exit) { active.delete(task.value); continue; }
    if (++nodes > limits.eventNodes || ++budget.eventNodes > limits.eventTotalNodes || task.depth > limits.eventDepth) fail('event node/depth capacity');
    const item = task.value;
    let clone;
    if (item === null || typeof item === 'boolean') clone = item;
    else if (typeof item === 'string') clone = takeText(item, 'event', budget, limits);
    else if (typeof item === 'object') {
      if (active.has(item)) fail('cyclic event');
      const remaining = Math.min(limits.eventNodes - nodes, limits.eventTotalNodes - budget.eventNodes);
      const entries = Array.isArray(item) ? dataArray(item, 'event', remaining) : dataProperties(item, 'event', null, remaining);
      if (entries.length > remaining) fail('event node capacity');
      clone = Array.isArray(item) ? [] : {};
      active.add(item); containers.push(clone); tasks.push({exit: true, value: item});
      for (let index = entries.length - 1; index >= 0; index--) {
        const [key, child] = entries[index];
        if (!Array.isArray(item)) takeText(key, 'event field', budget, limits, limits.keyBytes);
        tasks.push({value: child, depth: task.depth + 1, target: clone, key});
      }
    } else fail('unsupported event value');
    Object.defineProperty(task.target, task.key, {value: clone, enumerable: true, configurable: true, writable: true});
  }
  // Each container was admitted once; freezing is another bounded linear pass.
  for (let index = containers.length - 1; index >= 0; index--) Object.freeze(containers[index]);
  const accepted = validateEvent(holder.event);
  if (accepted === false || accepted && typeof accepted.then === 'function') fail('typed Event validation must succeed synchronously');
  return holder.event;
}

export function prepareTree(view, {validateEvent, limits: overrides = {}}) {
  if (typeof validateEvent !== 'function') fail('trusted typed Event validator required');
  const limits = limitsFor(overrides), input = record(view, ['root'], 'View');
  const budget = {nodes: 0, controls: 0, textBytes: 0, eventNodes: 0, peakDepth: 0};
  const keys = new Set();
  function visit(value, depth) {
    if (++budget.nodes > limits.nodes || depth > limits.depth) fail('tree node/depth capacity');
    budget.peakDepth = Math.max(budget.peakDepth, depth);
    const node = record(value, ['variant', 'fields'], 'Node');
    const fields = node.variant === 'Text' ? ['key', 'value'] : node.variant === 'Button' ? ['key', 'label', 'enabled', 'event'] : node.variant === 'Group' ? ['key', 'children'] : null;
    if (fields === null) fail('unknown Node variant');
    const data = record(node.fields, fields, node.variant);
    if (typeof data.key !== 'string' || data.key.length > limits.keyBytes || !/^[A-Za-z0-9_-]+(?![\s\S])/.test(data.key)) fail('invalid host-map key');
    if (keys.has(data.key)) fail('duplicate global key');
    keys.add(data.key); takeText(data.key, 'key', budget, limits);
    if (node.variant === 'Text') {
      return Object.freeze({kind: 'Text', key: data.key, value: takeText(data.value, 'Text', budget, limits, limits.textScalars)});
    }
    if (node.variant === 'Button') {
      if (++budget.controls > limits.controls || typeof data.enabled !== 'boolean') fail('Button control capacity or enabled type');
      const label = takeText(data.label, 'Button label', budget, limits, limits.textScalars);
      if (label.length === 0) fail('Button label is empty');
      return Object.freeze({kind: 'Button', key: data.key, label, enabled: data.enabled, event: ownEvent(data.event, budget, limits, validateEvent)});
    }
    const entries = dataArray(data.children, 'Group children', limits.nodes - budget.nodes);
    const children = entries.map(([, child]) => visit(child, depth + 1));
    return Object.freeze({kind: 'Group', key: data.key, children: Object.freeze(children)});
  }
  return Object.freeze({root: visit(input.root, 1), budget: Object.freeze(budget), limits});
}

export function createTreeRenderer(root, {validateEvent, onEvent, limits = {}}) {
  const document = root?.ownerDocument;
  if (!document || typeof root.insertBefore !== 'function' || root.childNodes.length !== 0) fail('an empty exclusive host container is required');
  if (typeof validateEvent !== 'function' || typeof onEvent !== 'function') fail('trusted callbacks required');
  const fixedLimits = limitsFor(limits);
  let records = new Map(), current = null, pending = false, locked = false, frozen = false, disposed = false, transaction = false, uncertain = false;
  const allocatedRows = new Set();
  let focusVersion = 0n, savedFocus = null, applications = 0;
  const focusIntent = event => { if (event.target !== document.body && event.target !== document.documentElement) focusVersion++; };
  const pointerIntent = () => { if (pending || locked || transaction) focusVersion++; };
  document.addEventListener('focusin', focusIntent, true);
  document.addEventListener('pointerdown', pointerIntent, true);
  const available = () => { if (disposed || uncertain) fail('renderer is disposed or visibly uncertain'); if (transaction) fail('reentrant renderer operation'); };
  const captureFocus = () => {
    const active = document.activeElement;
    for (const row of records.values()) if (row.model.kind === 'Button' && row.element === active) return {key: row.model.key, parent: row.parent, element: active, version: focusVersion};
    return null;
  };
  const canFocus = row => {
    const element = row?.element;
    if (!row || row.model.kind !== 'Button' || !element || element.disabled || !root.contains(element)) return false;
    for (let parent = element; parent; parent = parent.parentElement) if (parent.hidden || parent.inert || parent.getAttribute?.('aria-hidden') === 'true') return false;
    if (element.getClientRects().length === 0) return false;
    const style = document.defaultView?.getComputedStyle?.(element);
    return !style || style.display !== 'none' && !['hidden', 'collapse'].includes(style.visibility);
  };
  const restoreFocus = captured => {
    if (pending || locked || frozen || disposed || uncertain) return;
    const active = document.activeElement, neutral = active === null || active === document.body || active === document.documentElement;
    const owned = captured && captured.version === focusVersion && (neutral || active === captured.element) ? captured :
      savedFocus && savedFocus.version === focusVersion && (neutral || active === savedFocus.element) ? savedFocus : null;
    if (!owned) return;
    const same = records.get(owned.key), candidates = [...records.values()];
    const target = [same?.parent === owned.parent ? same : null, ...candidates.filter(row => row.parent === owned.parent), ...candidates].find(canFocus);
    if (target && active !== target.element) target.element.focus({preventScroll: true});
  };
  const releaseRow = row => { if (row.click) row.element.removeEventListener('click', row.click); allocatedRows.delete(row); };
  function plan(tree, previous) {
    const next = new Map();
    function visit(model, parent) {
      let row = previous.get(model.key);
      if (!row || row.model.kind !== model.kind || row.parent !== parent) {
        const element = document.createElement(model.kind === 'Group' ? 'div' : model.kind === 'Button' ? 'button' : 'span');
        element.className = 'origin-tree-' + model.kind.toLowerCase();
        row = {element, parent, model, click: null}; allocatedRows.add(row);
        if (model.kind === 'Button') {
          element.type = 'button';
          row.click = () => { if (!disposed && !uncertain && !transaction && !pending && !locked && !frozen && row.model.enabled && !element.disabled) onEvent(row.model.event); };
          element.addEventListener('click', row.click);
        }
      }
      next.set(model.key, {row, model, parent});
      if (model.kind === 'Group') for (const child of model.children) visit(child, model.key);
    }
    if (tree) visit(tree.root, null);
    return next;
  }
  function place(parent, children) {
    const keep = new Set(children);
    for (const child of [...parent.childNodes]) if (!keep.has(child)) parent.removeChild(child);
    for (let index = 0; index < children.length; index++) if (parent.childNodes[index] !== children[index]) parent.insertBefore(children[index], parent.childNodes[index] ?? null);
  }
  function patch(tree, next) {
    for (const {row, model} of next.values()) {
      if (model.kind === 'Text' && row.element.textContent !== model.value) row.element.textContent = model.value;
      if (model.kind === 'Button') {
        if (row.element.textContent !== model.label) row.element.textContent = model.label;
        row.element.disabled = pending || locked || frozen || !model.enabled;
      }
    }
    const groups = [...next.values()].filter(item => item.model.kind === 'Group').reverse();
    for (const {row, model} of groups) place(row.element, model.children.map(child => next.get(child.key).row.element));
    place(root, tree ? [next.get(tree.root.key).row.element] : []);
    root.setAttribute('aria-busy', String(pending));
  }
  function publish(next) {
    const previous = records;
    records = new Map([...next].map(([key, {row, model, parent}]) => { row.model = model; row.parent = parent; return [key, row]; }));
    for (const [key, row] of previous) if (records.get(key) !== row) releaseRow(row);
  }
  const block = () => {
    uncertain = true; frozen = true; savedFocus = null;
    for (const row of records.values()) if (row.model.kind === 'Button') { try { row.element.disabled = true; } catch {} }
  };
  function apply(view, {busy = false} = {}) {
    available(); if (typeof busy !== 'boolean') fail('busy must be Bool');
    const captured = captureFocus(), oldPending = pending, previous = current;
    if ((busy || locked) && captured) savedFocus = captured;
    transaction = true; let next = null, mutated = false;
    const priorRows = new Set(records.values());
    try {
      const prepared = prepareTree(view, {validateEvent, limits: fixedLimits});
      if (disposed || uncertain) fail('renderer ended during validation');
      next = plan(prepared, records); pending = busy; mutated = true;
      patch(prepared, next); publish(next); current = prepared; applications++;
    } catch (error) {
      pending = oldPending;
      if (mutated) {
        try { patch(previous, plan(previous, records)); }
        catch (restoration) {
          block(); for (const row of [...allocatedRows]) if (!priorRows.has(row)) releaseRow(row);
          const failure = new Error('Semantic tree restoration failed; visible state is uncertain', {cause: error}); failure.restoration = restoration; throw failure;
        }
      }
      for (const row of [...allocatedRows]) if (!priorRows.has(row)) releaseRow(row);
      throw error;
    } finally { transaction = false; }
    restoreFocus(captured);
    if (!pending && !locked) savedFocus = null;
  }
  function flags(change) {
    available(); const captured = captureFocus(), before = {pending, locked};
    if (captured) savedFocus = captured;
    transaction = true;
    try { change(); for (const row of records.values()) if (row.model.kind === 'Button') row.element.disabled = pending || locked || frozen || !row.model.enabled; root.setAttribute('aria-busy', String(pending)); }
    catch (error) {
      pending = before.pending; locked = before.locked;
      try { for (const row of records.values()) if (row.model.kind === 'Button') row.element.disabled = pending || locked || frozen || !row.model.enabled; root.setAttribute('aria-busy', String(pending)); }
      catch (restoration) { block(); const failure = new Error('Semantic tree flag restoration failed; visible state is uncertain', {cause: error}); failure.restoration = restoration; throw failure; }
      throw error;
    } finally { transaction = false; }
    restoreFocus(captured); if (!pending && !locked) savedFocus = null;
  }
  return {
    apply,
    setPending(value) { if (typeof value !== 'boolean') fail('pending must be Bool'); if (value !== pending) flags(() => { pending = value; }); },
    setInteractionLocked(value) { if (typeof value !== 'boolean') fail('lock must be Bool'); if (value !== locked) flags(() => { locked = value; }); },
    freezeInputs() { available(); frozen = true; savedFocus = null; try { for (const row of records.values()) if (row.model.kind === 'Button') row.element.disabled = true; } catch (error) { block(); throw error; } },
    dispose() {
      if (disposed) return;
      disposed = true; frozen = true; pending = false; savedFocus = null;
      for (const row of [...allocatedRows]) { releaseRow(row); if (row.model.kind === 'Button') { try { row.element.disabled = true; } catch { uncertain = true; } } }
      document.removeEventListener('focusin', focusIntent, true); document.removeEventListener('pointerdown', pointerIntent, true);
      try { root.setAttribute('aria-busy', 'false'); } catch { uncertain = true; }
    },
    observations() { return {prepared_renderer: true, applications: String(applications), nodes: String(current?.budget.nodes ?? 0), controls: String(current?.budget.controls ?? 0), text_bytes: String(current?.budget.textBytes ?? 0), event_nodes: String(current?.budget.eventNodes ?? 0), pending, locked, frozen, disposed, fatal_visible_state: uncertain}; },
  };
}
