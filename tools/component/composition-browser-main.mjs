// Current-Source inventory composition browser; the confined server pins this
// same-directory host graph before any session request can select an action.
import {startAttempt, createCaptureBarrier, captureSession} from './browser-supervisor.mjs';
import {canonicalStringify, parseComponentJson, validateManifest, validateRequest, validateData} from './codec.mjs';
import {validateComponentResult} from './host.mjs';
import {createController} from './controller.mjs';
import {createComposedRenderer} from './composed-renderer.mjs';

const VERSION = 'origin.composition-browser-ui/1';
const byId = id => document.getElementById(id), nonce = location.pathname.split('/')[2];
const workspace = byId('composed-workspace'), tableRoot = byId('inventory-root'), detailsRoot = byId('details-root');
const openButton = byId('open-inventory'), checkButton = byId('run-checks'), saveButton = byId('save-session');
const sessionStatus = byId('session-status'), updateStatus = byId('update-status');
const barrier = createCaptureBarrier(), violations = [], events = [], roles = [], samples = [];
let bundle, manifest, compiled, props, wasm, controller, renderer;
let sequence = 0, generation = 0n, chain = Promise.resolve(), environmentSaved = false;
let blocked = false, saved = false, runningChecks = false, captureDraining = false, intentVersion = 0n, sourceOwner = null;
const sha = async bytes => [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))].map(byte => byte.toString(16).padStart(2, '0')).join('');
const recordEvent = value => { if (events.length >= 256) throw new Error('This session has reached its record limit. Open a fresh page.'); events.push({...value, at_ms: performance.now()}); };
function capacity(eventSlots, roleSlots) {
  // Reserve before accepting a new action; outstanding completion, cancellation
  // and restoration records fit even if no further action can be accepted.
  if (events.length + eventSlots > 256 || generation + BigInt(roleSlots) > 256n) throw new Error('This session has reached its change limit. Open a fresh page.');
}
const plainMessage = value => [...String(value)].slice(0, 512).join('');
const announce = value => { updateStatus.textContent = plainMessage(value); renderer?.announce(value); };
const focusIntent = event => { if (event.target !== document.body && event.target !== document.documentElement) intentVersion++; };
const pointerIntent = () => { if (runningChecks || controller?.observations().pending || !barrier.isOpen()) intentVersion++; };
const compositionIntent = () => { intentVersion++; };
document.addEventListener('focusin', focusIntent, true);
document.addEventListener('pointerdown', pointerIntent, true);
document.addEventListener('compositionstart', compositionIntent, true);
document.addEventListener('securitypolicyviolation', event => { if (violations.length < 32) violations.push({directive: event.effectiveDirective, blocked_uri: event.blockedURI, source_file: event.sourceFile, line: event.lineNumber, column: event.columnNumber, disposition: event.disposition}); });

function focusable(element) {
  if (!element || element.disabled || !element.isConnected || !element.getClientRects().length) return false;
  for (let parent = element; parent; parent = parent.parentElement) if (parent.hidden || parent.inert || parent.getAttribute('aria-hidden') === 'true') return false;
  const style = getComputedStyle(element); return style.display !== 'none' && !['hidden', 'collapse'].includes(style.visibility);
}
const ownFocus = element => document.activeElement === element ? {element, version: intentVersion} : null;
function restoreHostFocus(owner, target, reason) {
  if (!owner || owner.version !== intentVersion || blocked || saved || runningChecks || !barrier.isOpen() || renderer?.observations().table.composing) return;
  const active = document.activeElement;
  if ((active === document.body || active === document.documentElement || active === null || active === owner.element) && focusable(target) && active !== target) {
    target.focus({preventScroll: target.id !== 'inventory-search'}); recordEvent({kind: 'focus-fallback', reason, target_id: target.id || null});
  }
}
function controls() {
  const pending = controller?.observations().pending ?? false, mounted = controller !== undefined && controller.snapshot().state !== null;
  const closed = blocked || saved || !barrier.isOpen();
  openButton.disabled = closed || runningChecks || pending || mounted;
  checkButton.disabled = closed || runningChecks || pending || !mounted;
  // Saving owns and drains an in-flight transition as well as the input draft.
  saveButton.disabled = closed || runningChecks || !mounted;
  workspace.dataset.pending = String(pending); workspace.dataset.checks = String(runningChecks);
  workspace.dataset.mounted = String(mounted); workspace.dataset.capture = barrier.state();
  byId('details-intro').hidden = mounted;
  const reduced = renderer?.observations().table.reduced_motion ?? matchMedia('(prefers-reduced-motion: reduce)').matches;
  workspace.dataset.reducedMotion = document.documentElement.dataset.reducedMotion = String(reduced);
}
function halt(error) {
  blocked = true;
  try { controller?.dispose(); } catch {}
  try { renderer?.freezeInputs(); } catch { try { renderer?.dispose(); } catch {} }
  sessionStatus.textContent = plainMessage(error?.message ?? error); updateStatus.textContent = 'This page session is closed. Open a fresh page to continue.'; controls();
}
async function post(path, body, metadata = null) {
  const headers = {'Content-Type': metadata ? 'application/octet-stream' : 'application/json', 'X-Origin-Session': nonce};
  if (metadata) headers['X-Origin-Metadata'] = encodeURIComponent(JSON.stringify(metadata));
  const response = await fetch(path, {method: 'POST', headers, body, credentials: 'same-origin'});
  if (!response.ok) throw new Error('This session could not be saved (' + response.status + '). Open a fresh page.');
}
async function bytesAt(path, expected, cap) {
  const response = await fetch(path, {credentials: 'same-origin', cache: 'no-store'});
  if (!response.ok) throw new Error('A page asset is unavailable. Open a fresh page.');
  const length = response.headers.get('content-length');
  if (length === null || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(length) || Number(length) > cap) throw new Error('A page asset is too large. Open a fresh page.');
  const reader = response.body.getReader(), parts = []; let size = 0;
  try { while (true) { const {value, done} = await reader.read(); if (done) break; size += value.length; if (size > cap || size > Number(length)) throw new Error('A page asset changed while opening. Open a fresh page.'); parts.push(value); } }
  finally { await reader.cancel(); reader.releaseLock(); }
  if (size !== Number(length)) throw new Error('A page asset changed while opening. Open a fresh page.');
  const bytes = new Uint8Array(size); let offset = 0; for (const part of parts) { bytes.set(part, offset); offset += part.length; }
  if (expected !== null && (typeof expected !== 'string' || !/^[0-9a-f]{64}(?![\s\S])/.test(expected) || await sha(bytes) !== expected)) throw new Error('A page asset changed. Open a fresh page.');
  return bytes;
}
async function environment() {
  if (environmentSaved) return;
  await post('environment', JSON.stringify({probe_version: VERSION, user_agent: navigator.userAgent, platform: navigator.platform, language: navigator.language, cross_origin_isolated: crossOriginIsolated, secure_context: isSecureContext, origin: location.origin, viewport: {width: innerWidth, height: innerHeight}, visibility_state: document.visibilityState, has_focus: document.hasFocus(), system_reduced_motion: matchMedia('(prefers-reduced-motion: reduce)').matches, clock_kind: 'performance.now coarsened milliseconds converted to BigInt nanoseconds'}));
  environmentSaved = true;
}
function invoke({role, request, name = null}) {
  const attemptGeneration = (++generation).toString(), identity = crypto.randomUUID(); let active = null, cancelled = false;
  const result = chain.then(async () => {
    if (blocked || saved || !barrier.isOpen() && !captureDraining) throw new Error('This session is closed. Open a fresh page.');
    if (sequence >= 256) throw new Error('This session has reached its change limit. Open a fresh page.');
    const index = sequence++, actualName = name ?? 'interactive-' + index + '-' + role, started = performance.now();
    await post('attempt/' + index + '/request', request, {name: actualName, role, generation: attemptGeneration, worker_identity: identity, request_sha256: await sha(request), request_bytes: String(request.length)});
    let observed;
    if (cancelled) observed = {generation: attemptGeneration, worker_identity: identity, terminal: 'cancelled', reason: 'cancelled before Worker construction', phase: 'starting', guest_status: null, raw: null, memory: null, clock: null, final_observation: 'unavailable'};
    else { active = startAttempt({generation: attemptGeneration, identity, manifest, wasm: wasm.slice(), request: request.slice(), role, timeoutMs: bundle.timeout_ms, clockMode: 'real'}); observed = await active.result; }
    const raw = observed.raw, metadata = {...observed, raw: undefined, name: actualName, role, raw_sha256: raw === null ? null : await sha(raw), raw_bytes: raw === null ? null : String(raw.length)};
    // The raw result is retained before the controller may adopt its value.
    await post('attempt/' + index + '/result', raw ?? new Uint8Array(), metadata);
    roles.push({name: actualName, role, generation: attemptGeneration, terminal: observed.terminal, guest_status: observed.guest_status, final_observation: observed.final_observation});
    samples.push({name: actualName, role, total_ms: performance.now() - started, includes_retention_network: true, terminal: observed.terminal});
    return observed;
  });
  chain = result.then(() => undefined, error => halt(error));
  return {result, cancel() { if (cancelled) return false; cancelled = true; active?.cancel(); return true; }};
}
function correction(action) {
  const table = renderer.observations().table;
  const message = table.composing ? 'Finish composing search text before ' + (action === 'save' ? 'saving.' : 'running checks.') :
    table.filter_draft !== null && ([...table.filter_draft].length > 64 || !table.filter_draft.isWellFormed()) ? 'Search is limited to 64 valid characters. Correct it before ' + (action === 'save' ? 'saving.' : 'running checks.') : null;
  if (message === null) return false;
  try { capacity(4, 0); announce(message); recordEvent({kind: 'correction', action, message}); } catch (error) { halt(error); }
  return true;
}
openButton.addEventListener('click', async () => {
  if (!controller || blocked || saved || runningChecks || !barrier.isOpen() || controller.observations().pending || controller.snapshot().state !== null) return;
  const owner = ownFocus(openButton); openButton.disabled = true;
  try { capacity(16, 6); await environment(); const mounted = await controller.mount();
    sessionStatus.textContent = mounted ? 'Inventory ready. Changes stay in this page.' : 'The inventory could not open. Open a fresh page.';
    recordEvent({kind: 'mount', accepted: mounted}); if (!mounted && controller.observations().disposed) blocked = true;
    controls(); if (mounted) restoreHostFocus(owner, byId('inventory-search'), 'open-inventory');
  } catch (error) { halt(error); } finally { controls(); }
});
async function runChecks() {
  if (blocked || saved || runningChecks || !barrier.isOpen() || controller.observations().pending || controller.snapshot().state === null || correction('checks')) return;
  const owner = ownFocus(checkButton); runningChecks = true; controls();
  try {
    capacity(16, bundle.cases.length + 6);
    renderer.setInteractionLocked(true);
    const owned = renderer.takeOwnedFilter();
    if (owned !== null) { const accepted = controller.dispatch(owned); recordEvent({kind: 'checks-owned-filter', event: owned, accepted}); if (!accepted) throw new Error('Your search could not finish. Open a fresh page.'); }
    await controller.whenIdle(); await chain;
    if (blocked || controller.observations().fatal_visible_state || renderer.observations().fatal_visible_state) throw new Error('The inventory could not be restored. Open a fresh page.');
    const previous = canonicalStringify(controller.snapshot());
    for (let index = 0; index < bundle.cases.length; index++) {
      const case_ = bundle.cases[index]; sessionStatus.textContent = 'Checking inventory… ' + (index + 1) + ' of ' + bundle.cases.length + '.';
      const request = await bytesAt(case_.request_url, case_.request_sha256, 18874368), packet = validateRequest(compiled, parseComponentJson(request));
      const observed = await invoke({role: packet.role, request, name: 'check-' + case_.name}).result;
      if (observed.terminal !== 'completed') throw new Error('An inventory check could not finish. Open a fresh page.');
      const actual = validateComponentResult(compiled, parseComponentJson(observed.raw), Number(observed.guest_status), packet.role);
      if (actual.status !== case_.expected_status || canonicalStringify(actual.value) !== canonicalStringify(case_.expected_value) || canonicalStringify(actual.user_error) !== canonicalStringify(case_.expected_user_error)) throw new Error('An inventory check found a mismatch. Open a fresh page.');
    }
    if (canonicalStringify(controller.snapshot()) !== previous) throw new Error('The checks changed your inventory. Open a fresh page.');
    recordEvent({kind: 'checks', passed: true, count: bundle.cases.length}); sessionStatus.textContent = 'All checks passed. Your inventory is unchanged.';
  } catch (error) { try { recordEvent({kind: 'checks', passed: false}); } catch {} halt(error); }
  finally {
    runningChecks = false;
    try { if (!blocked) renderer.setInteractionLocked(false); } catch (error) { halt(new Error('The inventory could not be restored. Open a fresh page.', {cause: error})); }
    controls(); restoreHostFocus(owner, checkButton, 'checks-complete');
  }
}
checkButton.addEventListener('click', () => { void runChecks(); });
function domObservation() {
  let nodes = 0;
  const copy = (element, depth = 0) => {
    if (depth > 24 || ++nodes > 8192) throw new Error('This page could not be saved. Open a fresh page.');
    const input = element.tagName === 'INPUT', control = input || ['BUTTON', 'SELECT'].includes(element.tagName);
    return {tag: element.tagName, text: element.children.length === 0 ? element.textContent : null, disabled: control ? element.disabled : null,
      value: input || element.tagName === 'SELECT' ? element.value : null, checked: input && element.type === 'checkbox' ? element.checked : null,
      children: [...element.children].map(child => copy(child, depth + 1))};
  };
  return {scope: 'Page-reported DOM snapshot; actual external browser/keyboard evidence is separate.', table_root: copy(tableRoot), details_root: copy(detailsRoot), table_busy: tableRoot.getAttribute('aria-busy'), details_busy: detailsRoot.getAttribute('aria-busy'),
    active_element: {tag: document.activeElement?.tagName ?? null, id: document.activeElement?.id || null, text: document.activeElement?.tagName === 'BUTTON' ? plainMessage(document.activeElement.textContent) : null},
    inventory_row_count: tableRoot.querySelectorAll('.inventory-table tbody tr').length, details_button_count: detailsRoot.querySelectorAll('button').length,
    markup_elements: tableRoot.querySelectorAll('script,img,iframe,object,embed,a').length + detailsRoot.querySelectorAll('script,img,iframe,object,embed,a').length};
}
function healthyCapture() {
  if (blocked || controller.observations().fatal_visible_state || renderer.observations().fatal_visible_state) throw new Error('The inventory could not be restored. A final session cannot be saved.');
  if (roles.length !== sequence || samples.length !== sequence || generation !== BigInt(sequence)) throw new Error('This session record is incomplete. Open a fresh page.');
}
saveButton.addEventListener('click', async () => {
  if (blocked || saved || runningChecks || !barrier.isOpen() || controller.snapshot().state === null || correction('save')) return;
  // Pure preflight above and producer freeze below occur in this same turn.
  // An invalid/unfinished draft remains correctable while the barrier is open.
  const beforeCapture = domObservation();
  try {
    const table = renderer.observations().table, pending = controller.observations().pending;
    const ownsDraft = table.filter_draft !== null && (pending || table.filter_draft !== controller.snapshot().view.table.query);
    capacity(16, pending ? 4 : ownsDraft ? 2 : 0);
    await captureSession({barrier,
      freeze() { renderer.freezeInputs(); controls(); },
      async drain() {
        captureDraining = true;
        const owned = renderer.takeOwnedFilter();
        if (owned !== null) { const accepted = controller.dispatch(owned); recordEvent({kind: 'capture-owned-filter', event: owned, accepted}); if (!accepted) throw new Error('Your search could not finish before saving. Open a fresh page.'); }
        await controller.whenIdle(); await chain; captureDraining = false; healthyCapture();
        controller.dispose(); renderer.dispose();
        // Disposal can record uncertainty without throwing; check after both.
        healthyCapture();
      },
      observe() { healthyCapture(); return {probe_version: VERSION, scope: 'Actual retained role bytes and page self-observations; independent keyboard/DOM tool proof is separate.', events, roles, samples, controller: controller.observations(), renderer: renderer.observations(), state: controller.snapshot().state, view: controller.snapshot().view, before_capture_dom: beforeCapture, dom: domObservation(), viewport: {width: innerWidth, height: innerHeight}, visibility_state: document.visibilityState, has_focus: document.hasFocus(), violations, timing_scope: 'Serial fresh role Workers and typed transport plus retention network; not paint, INP or a performance comparison.'}; },
      async retain(ui) {
        const table = ui.view.table;
        const summary = 'Inventory session saved\n' + table.shown_text + ' items shown\n' + table.units_text + ' units in stock\n' + table.currency + ' ' + table.total_text + ' total value\n' + (table.query === '' ? 'No search filter' : 'Search: ' + table.query) + '\nAll controls are closed for this session.';
        await post('ui', JSON.stringify(ui));
        await post('final', JSON.stringify({status: 'captured', attempts: sequence, ui_records: 1, violations, ui: {probe_version: VERSION, uses_text_content: true, workers_disposed_after_terminal: true}}));
        byId('session-preview').textContent = summary;
      },
    });
    saved = true; sessionStatus.textContent = 'Session saved. Open a fresh page to begin again.'; updateStatus.textContent = 'Your inventory session has been saved.'; document.documentElement.dataset.observations = 'captured';
  } catch (error) { captureDraining = false; try { controller.dispose(); } catch {} try { renderer.dispose(); } catch {} halt(error); }
  finally { controls(); }
});

try {
  bundle = JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(await bytesAt('bundle.json', null, 8 * 1048576)));
  if (bundle.report_version !== 'origin.composition-browser-bundle/1' || bundle.profile !== 'release' || !Array.isArray(bundle.cases) || bundle.cases.length !== 79 || !Number.isSafeInteger(bundle.timeout_ms) || bundle.timeout_ms < 50 || bundle.timeout_ms > 60000) throw new Error('This inventory page is unavailable. Open a fresh page.');
  wasm = await bytesAt(bundle.wasm_url, bundle.wasm_sha256, 128 * 1048576);
  manifest = parseComponentJson(await bytesAt(bundle.manifest_url, bundle.manifest_sha256, 8 * 1048576)); compiled = validateManifest(manifest);
  props = parseComponentJson(await bytesAt(bundle.props_url, bundle.props_sha256, 18874368)); validateData(compiled, manifest.models.props, props);
  if (!Array.isArray(props.table?.items) || props.table.items.length !== 16) throw new Error('This inventory page is unavailable. Open a fresh page.');
  renderer = createComposedRenderer(tableRoot, detailsRoot, {manifest,
    onEvent(event) {
      if (blocked || saved || runningChecks || !barrier.isOpen()) return;
      sourceOwner = event.variant === 'Details' && detailsRoot.contains(document.activeElement) ? {...ownFocus(document.activeElement), reason: event.fields.event.variant === 'Close' ? 'close-details' : 'details-update'} : null;
      try { capacity(16, 4); const accepted = controller.dispatch(event); recordEvent({kind: 'event', event, accepted}); } catch (error) { halt(error); }
    },
    onCancel() {
      if (blocked || saved || runningChecks || !barrier.isOpen()) return;
      const owner = ownFocus(byId('cancel-update'));
      try { capacity(4, 0); const accepted = controller.cancel(); renderer.clearDraft(); recordEvent({kind: 'cancel', accepted}); controls(); if (accepted) restoreHostFocus(owner, byId('inventory-search'), 'cancel-update'); } catch (error) { halt(error); }
    },
    onFatal() { blocked = true; sessionStatus.textContent = 'The inventory could not be restored. Open a fresh page.'; updateStatus.textContent = 'This page session is closed.'; controls(); },
  });
  controller = createController({manifest, props, invoke, pendingEventPolicy: renderer.pendingEventPolicy, validateView: renderer.validateView,
    onCommit(view, candidate) {
      renderer.apply(view); workspace.dataset.theme = document.documentElement.dataset.theme = view.table.theme.variant;
      updateStatus.textContent = view.table.summary; recordEvent({kind: 'commit', candidate_state: candidate, revision: view.table.revision, selected_id: candidate.table.selected_id, shown: view.table.shown_text});
    },
    onRestore(view) { renderer.restore(view); workspace.dataset.theme = document.documentElement.dataset.theme = view.table.theme.variant; recordEvent({kind: 'restore', revision: view.table.revision}); },
    onBusy(value) {
      renderer.setPending(value); controls();
      if (value) updateStatus.textContent = 'Updating your inventory…';
      else if (sourceOwner) {
        const owner = sourceOwner; sourceOwner = null;
        const target = owner.element?.isConnected && focusable(owner.element) ? owner.element : detailsRoot.querySelector('button:not(:disabled)') ?? byId('inventory-search');
        restoreHostFocus(owner, target, owner.reason);
      }
    },
    onError(message) { announce(message); recordEvent({kind: 'rejected', message}); if (controller.observations().fatal_visible_state || renderer.observations().fatal_visible_state) halt(new Error('The inventory could not be restored. Open a fresh page.')); },
    onNotice(message) { announce(message); recordEvent({kind: 'notice', controller_notice: message}); },
  });
  byId('reduce-motion').addEventListener('change', controls);
  announce('Open inventory to begin.'); controls(); sessionStatus.textContent = 'Ready to open your inventory.'; document.documentElement.dataset.component = 'ready';
} catch (error) { halt(error); document.documentElement.dataset.component = 'failed'; }
addEventListener('pagehide', () => { try { controller?.dispose(); } catch {} try { renderer?.dispose(); } catch {} document.removeEventListener('focusin', focusIntent, true); document.removeEventListener('pointerdown', pointerIntent, true); document.removeEventListener('compositionstart', compositionIntent, true); });
