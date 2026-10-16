// Experimental host profile for experiments/component/composition/app.origin.
import {validateManifest, validateData} from './codec.mjs';
import {createRenderer, validateView as validateTableView} from './renderer.mjs';
import {prepareTree, createTreeRenderer} from './tree-renderer.mjs';
import {createAtomicRenderer} from './atomic-renderer.mjs';
import {tableFilterPendingEventPolicy} from './pending-event-policy.mjs';
const freeze = value => { if (value && typeof value === 'object') { for (const child of Object.values(value)) freeze(child); Object.freeze(value); } return value; };
const copy = value => freeze(structuredClone(value));
const fail = message => { throw new TypeError('composed manifest profile: ' + message); };
export function createComposedProfile(manifest, {treeLimits = {}} = {}) {
  const compiled = validateManifest(copy(manifest));
  // Only a known host layout selects names. Type IDs come from the checked
  // manifest graph and remain in this closure; Event data cannot select them.
  const type = (id, kind) => { const value = compiled.types.get(id); if (value?.kind !== kind) fail(kind + ' descriptor required'); return value; };
  const fields = (values, names) => { if (values.length !== names.length || names.some(name => !values.some(field => field.name === name))) fail('descriptor fields'); return new Map(values.map(field => [field.name, field.type_id])); };
  const viewFields = fields(type(compiled.manifest.models.view, 'record').fields, ['table', 'details']);
  type(viewFields.get('table'), 'record');
  const detailsFields = fields(type(viewFields.get('details'), 'record').fields, ['root']);
  const nodeId = detailsFields.get('root'), node = type(nodeId, 'enum');
  if (node.arguments.length !== 1 || node.variants.length !== 3) fail('one concrete Node<Event> required');
  const detailEventId = node.arguments[0]; type(detailEventId, 'enum');
  const variants = new Map(node.variants.map(variant => [variant.name, variant]));
  for (const name of ['Text', 'Button', 'Group']) if (!variants.has(name)) fail('semantic Node variants');
  const textFields = fields(variants.get('Text').fields, ['key', 'value']);
  for (const id of textFields.values()) type(id, 'text');
  const buttonFields = fields(variants.get('Button').fields, ['key', 'label', 'enabled', 'event']);
  type(buttonFields.get('key'), 'text'); type(buttonFields.get('label'), 'text'); type(buttonFields.get('enabled'), 'bool');
  if (buttonFields.get('event') !== detailEventId) fail('Button event differs from concrete Node argument');
  const groupFields = fields(variants.get('Group').fields, ['key', 'children']); type(groupFields.get('key'), 'text');
  if (type(groupFields.get('children'), 'list').element !== nodeId) fail('Group recursive Node identity');
  const parentEvent = type(compiled.manifest.models.event, 'enum');
  if (parentEvent.variants.length !== 2) fail('two explicit parent Event wrappers required');
  const wrappers = new Map(parentEvent.variants.map(variant => [variant.name, variant]));
  for (const name of ['Table', 'Details']) if (!wrappers.has(name)) fail('parent wrapper name');
  const tableEventId = fields(wrappers.get('Table').fields, ['event']).get('event'); type(tableEventId, 'enum');
  if (fields(wrappers.get('Details').fields, ['event']).get('event') !== detailEventId) fail('Details wrapper has a distinct nominal event');
  const filter = type(tableEventId, 'enum').variants.find(variant => variant.name === 'Filter');
  if (!filter) fail('Table Filter variant required');
  type(fields(filter.fields, ['query']).get('query'), 'text');
  // Detach trusted limit configuration too, so later caller edits cannot alter
  // the admission/apply profile between the two panes.
  const limits = copy(treeLimits);
  const validateDetailsEvent = event => validateData(compiled, detailEventId, event);
  const wrap = (variant, id, event) => {
    const owned = copy(event); validateData(compiled, id, owned);
    const parent = freeze({variant, fields: {event: owned}});
    validateData(compiled, compiled.manifest.models.event, parent); return parent;
  };
  const admitView = view => {
    const owned = copy(view);
    validateData(compiled, compiled.manifest.models.view, owned);
    validateTableView(owned.table);
    prepareTree(owned.details, {validateEvent: validateDetailsEvent, limits});
    return owned;
  };
  return Object.freeze({admitView, validateDetailsEvent,
    wrapTableEvent: event => wrap('Table', tableEventId, event),
    wrapDetailsEvent: event => wrap('Details', detailEventId, event),
    pendingEventPolicy: tableFilterPendingEventPolicy,
    treeLimits: limits,
  });
}
export function createComposedRenderer(tableRoot, detailsRoot, {manifest, onEvent, onCancel, onFatal = () => {}, motion = null, timers = globalThis, treeLimits = {}}) {
  if (tableRoot?.ownerDocument !== detailsRoot?.ownerDocument || tableRoot === detailsRoot || tableRoot?.contains(detailsRoot) || detailsRoot?.contains(tableRoot)) throw new TypeError('disjoint composed host containers required');
  if (typeof onEvent !== 'function' || typeof onCancel !== 'function' || typeof onFatal !== 'function') throw new TypeError('trusted composed event callbacks required');
  const profile = createComposedProfile(manifest, {treeLimits}); let adapter = null;
  const tableRenderer = createRenderer(tableRoot, {motion, timers, deferHighlights: true,
    onEvent(event) { if (adapter?.canDispatch()) onEvent(profile.wrapTableEvent(event)); },
    onCancel() { if (adapter?.canDispatch()) onCancel(); },
  });
  let detailsRenderer;
  try { detailsRenderer = createTreeRenderer(detailsRoot, {validateEvent: profile.validateDetailsEvent, limits: profile.treeLimits,
    onEvent(event) { if (adapter?.canDispatch()) onEvent(profile.wrapDetailsEvent(event)); },
  }); } catch (error) { tableRenderer.dispose(); throw error; }
  adapter = createAtomicRenderer({tableRenderer, detailsRenderer, admitView: profile.admitView, onFatal});
  return Object.freeze({...adapter, validateView: profile.admitView, pendingEventPolicy: profile.pendingEventPolicy,
    announce: message => tableRenderer.announce(message), clearDraft: () => tableRenderer.clearDraft(),
    // Capture/check-lock code freezes producers first, then drains this exact
    // wrapped owned draft through controller.dispatch before whenIdle/snapshot.
    takeOwnedFilter() { const event = tableRenderer.takeOwnedFilter(); return event === null ? null : profile.wrapTableEvent(event); },
    observations: () => ({...adapter.observations(), table: tableRenderer.observations(), details: detailsRenderer.observations()}),
  });
}
