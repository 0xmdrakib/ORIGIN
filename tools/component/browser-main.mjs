import {startAttempt, createCaptureBarrier, captureSession} from './browser-supervisor.mjs';
import {createController} from './controller.mjs';
import {createRenderer, validateView} from './renderer.mjs';
import {canonicalStringify, parseComponentJson, validateManifest, validateRequest} from './codec.mjs';
import {validateComponentResult} from './host.mjs';
const node = id => document.getElementById(id), nonce = location.pathname.split('/')[2];
const status = node('session-status'), preview = node('session-preview'), root = node('inventory-root');
const sha = async bytes => [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))].map(byte => byte.toString(16).padStart(2, '0')).join('');
const violations = [];
document.addEventListener('securitypolicyviolation', event => { if (violations.length < 32) violations.push({directive: event.effectiveDirective, blocked_uri: event.blockedURI, source_file: event.sourceFile, line: event.lineNumber, column: event.columnNumber, disposition: event.disposition}); });
async function post(path, body, metadata = null) {
  const headers = {'Content-Type': metadata ? 'application/octet-stream' : 'application/json', 'X-Origin-Session': nonce};
  if (metadata) headers['X-Origin-Metadata'] = encodeURIComponent(JSON.stringify(metadata));
  const response = await fetch(path, {method: 'POST', headers, body, credentials: 'same-origin'});
  if (!response.ok) throw new Error('Session record could not be retained (' + response.status + ').');
}
async function bytesAt(path, expected, cap) {
  const response = await fetch(path, {credentials: 'same-origin', cache: 'no-store'});
  if (!response.ok) throw new Error('Page asset unavailable.');
  const length = response.headers.get('content-length');
  if (length === null || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(length) || Number(length) > cap) throw new Error('Page asset capacity.');
  const reader = response.body.getReader(), parts = []; let count = 0;
  try { while (true) { const {value, done} = await reader.read(); if (done) break; count += value.length; if (count > cap || count > Number(length)) throw new Error('Page asset grew beyond capacity.'); parts.push(value); } }
  finally { await reader.cancel(); reader.releaseLock(); }
  if (count !== Number(length)) throw new Error('Page asset size changed.');
  const bytes = new Uint8Array(count); let offset = 0; for (const part of parts) { bytes.set(part, offset); offset += part.length; }
  if (await sha(bytes) !== expected) throw new Error('Page asset identity changed.'); return bytes;
}
let bundle, wasm, manifest, props, compiled, renderer, controller, environmentSaved = false, recordSaved = false, runningChecks = false, blocked = false;
let sequence = 0, generation = 0n, chain = Promise.resolve();
const capture = createCaptureBarrier(); let captureDraining = false;
const events = [], roleResults = [], samples = [];
const recordEvent = value => { if (events.length < 256) events.push({...value, at_ms: performance.now()}); };
async function environment() {
  if (environmentSaved) return;
  await post('environment', JSON.stringify({user_agent: navigator.userAgent, platform: navigator.platform, language: navigator.language, cross_origin_isolated: crossOriginIsolated, secure_context: isSecureContext, origin: location.origin, clock_kind: 'performance.now coarsened milliseconds converted to BigInt nanoseconds', viewport: {width: innerWidth, height: innerHeight}, reduced_motion: matchMedia('(prefers-reduced-motion: reduce)').matches}));
  environmentSaved = true;
}
function invoke({role, request, name = null, clockMode = 'real'}) {
  const attemptGeneration = (++generation).toString(), identity = crypto.randomUUID();
  let active = null, cancelled = false;
  const result = chain.then(async () => {
    if (blocked || recordSaved || !capture.isOpen() && !captureDraining) throw new Error('This session is closed. Open a fresh page session.');
    if (sequence >= 256) throw new Error('This session has reached its operation limit.');
    const index = sequence++, actualName = name ?? 'interactive-' + index + '-' + role;
    const requestHash = await sha(request), started = performance.now();
    // Admission must be retained BEFORE even constructing the guest Worker.
    await post('attempt/' + index + '/request', request, {name: actualName, role, generation: attemptGeneration, worker_identity: identity, request_sha256: requestHash, request_bytes: String(request.length)});
    let observation;
    if (cancelled) observation = {generation: attemptGeneration, worker_identity: identity, terminal: 'cancelled', reason: 'cancelled before Worker construction', phase: 'starting', guest_status: null, raw: null, memory: null, clock: null, final_observation: 'unavailable'};
    else { active = startAttempt({generation: attemptGeneration, identity, manifest, wasm: wasm.slice(), request: request.slice(), role, timeoutMs: bundle.timeout_ms ?? 15000, clockMode}); observation = await active.result; }
    const raw = observation.raw;
    const metadata = {...observation, raw: undefined, name: actualName, role, raw_sha256: raw === null ? null : await sha(raw), raw_bytes: raw === null ? null : String(raw.length)};
    await post('attempt/' + index + '/result', raw ?? new Uint8Array(), metadata);
    const completed = performance.now();
    samples.push({name: actualName, role, generation: attemptGeneration, total_ms: completed - started, includes_retention_network: true, terminal: observation.terminal});
    roleResults.push({name: actualName, role, generation: attemptGeneration, terminal: observation.terminal, final_observation: observation.final_observation, guest_status: observation.guest_status});
    return observation;
  });
  chain = result.then(() => undefined, error => { blocked = true; status.textContent = String(error.message).slice(0, 512); });
  return {result, cancel() { if (cancelled) return false; cancelled = true; active?.cancel(); return true; }};
}
node('open-inventory').addEventListener('click', async () => {
  if (!controller || !capture.isOpen() || recordSaved || blocked || runningChecks || controller.observations().pending) return;
  node('open-inventory').disabled = true;
  try { await environment(); const mounted = await controller.mount(); status.textContent = mounted ? 'Inventory ready. Changes stay in this session.' : 'Inventory could not open. You can retry.'; node('run-checks').disabled = !mounted; node('save-evidence').disabled = false; recordEvent({kind: 'mount', accepted: mounted}); }
  catch (error) { status.textContent = String(error.message).slice(0, 512); }
  finally { node('open-inventory').disabled = recordSaved || blocked || controller.snapshot().state !== null; }
});
node('run-checks').addEventListener('click', async () => {
  if (!capture.isOpen() || runningChecks || recordSaved || blocked || controller.observations().pending) return;
  if (renderer.observations().composing) { renderer.announce('Finish composing search text before running checks.'); return; }
  runningChecks = true; node('run-checks').disabled = true; node('save-evidence').disabled = true;
  try {
    renderer.setInteractionLocked(true);
    const owned = renderer.takeOwnedFilter(); if (owned !== null) { recordEvent({kind: 'checks-owned-filter', event: owned}); controller.dispatch(owned); await controller.whenIdle(); }
    for (const case_ of bundle.cases ?? []) {
      status.textContent = 'Checking ' + case_.name + '…';
      const request = await bytesAt(case_.request_url, case_.request_sha256, 18874368);
      const packet = validateRequest(compiled, parseComponentJson(request));
      const observation = await invoke({role: packet.role, request, name: case_.name}).result;
      if (observation.terminal !== 'completed') throw new Error('Session check unavailable: ' + case_.name);
      const result = validateComponentResult(compiled, parseComponentJson(observation.raw), Number(observation.guest_status), packet.role);
      if (result.status !== case_.expected_status || case_.expected_value !== undefined && canonicalStringify(result.value) !== canonicalStringify(case_.expected_value) || case_.expected_user_error !== undefined && canonicalStringify(result.user_error) !== canonicalStringify(case_.expected_user_error)) throw new Error('Session check disagrees: ' + case_.name);
      // Conformance cases never overwrite the interactive State checkpoint.
    }
    status.textContent = 'All session checks passed. Your inventory is unchanged.'; recordEvent({kind: 'checks', passed: true, count: bundle.cases.length});
  } catch (error) { status.textContent = String(error.message).slice(0, 512); recordEvent({kind: 'checks', passed: false}); }
  finally {
    runningChecks = false;
    try { renderer.setInteractionLocked(false); }
    catch (error) { blocked = true; controller.dispose(); renderer.dispose(); status.textContent = 'The visible inventory could not be restored. Open a fresh page session.'; recordEvent({kind: 'checks-restore-failed', message: String(error.message).slice(0, 512)}); }
    node('save-evidence').disabled = blocked;
  }
});
node('save-evidence').addEventListener('click', async () => {
  if (!capture.isOpen() || recordSaved || blocked || runningChecks || controller.observations().pending) return;
  if (renderer.observations().composing) { renderer.announce('Finish composing search text before saving.'); return; }
  node('save-evidence').disabled = true;
  try {
    await captureSession({barrier: capture,
      freeze() { renderer.freezeInputs(); node('open-inventory').disabled = node('run-checks').disabled = node('save-evidence').disabled = true; },
      async drain() { captureDraining = true; const owned = renderer.takeOwnedFilter(); if (owned !== null) { recordEvent({kind: 'capture-owned-filter', event: owned}); controller.dispatch(owned); } await controller.whenIdle(); await chain; captureDraining = false; if (controller.observations().fatal_visible_state) throw new Error('Visible inventory state is uncertain; a final record cannot be published.'); controller.dispose(); renderer.dispose(); },
      observe() { return {events, roles: roleResults, samples, controller: controller.observations(), renderer: renderer.observations(), view: controller.snapshot().view, active_element: document.activeElement?.id ?? null, viewport: {width: innerWidth, height: innerHeight}, violations, uses_text_content: true, timing_scope: 'Serial role attempts include Worker construction, compilation, typed transport and evidence retention; not paint or INP.'}; },
      async retain(ui) { const raw = JSON.stringify(ui); preview.textContent = raw.slice(0, 16384); await post('ui', raw); await post('final', JSON.stringify({status: 'captured', attempts: sequence, ui_records: 1, violations, ui: {uses_text_content: true, workers_disposed_after_terminal: true}})); },
    }); recordSaved = true; status.textContent = 'Session record saved.'; document.documentElement.dataset.observations = 'captured';
  } catch (error) { captureDraining = false; controller.dispose(); renderer.dispose(); blocked = true; status.textContent = String(error.message).slice(0, 512); }
});
try {
  const response = await fetch('bundle.json', {cache: 'no-store'}); if (!response.ok) throw new Error('Page bundle unavailable.');
  bundle = await response.json(); if (bundle.report_version !== 'origin.component-browser-bundle/1' || !Array.isArray(bundle.cases) || bundle.cases.length > 256) throw new Error('Unsupported page bundle.');
  wasm = await bytesAt(bundle.wasm_url, bundle.wasm_sha256, 128 * 1048576);
  manifest = parseComponentJson(await bytesAt(bundle.manifest_url, bundle.manifest_sha256, 8 * 1048576)); compiled = validateManifest(manifest);
  props = parseComponentJson(await bytesAt(bundle.props_url, bundle.props_sha256, 18874368));
  renderer = createRenderer(root, {onEvent(event) { if (!capture.isOpen() || runningChecks || recordSaved || blocked) return; recordEvent({kind: 'event', event}); controller.dispatch(event); }, onCancel() { if (!capture.isOpen()) return; recordEvent({kind: 'cancel', accepted: controller.cancel()}); renderer.clearDraft(); }});
  controller = createController({manifest, props, invoke, validateView,
    onCommit(view) { renderer.apply(view); recordEvent({kind: 'commit', revision: view.revision}); }, onRestore(view) { renderer.apply(view); recordEvent({kind: 'restore', revision: view.revision}); }, onBusy(value) { renderer.setPending(value); node('save-evidence').disabled = !capture.isOpen() || value || runningChecks || blocked || recordSaved; }, onError(message) { renderer.announce(message); recordEvent({kind: 'rejected', message}); }, onNotice: message => renderer.announce(message)});
  node('open-inventory').disabled = false; status.textContent = 'Ready to open your inventory.'; document.documentElement.dataset.component = 'ready';
} catch (error) { blocked = true; node('open-inventory').disabled = true; status.textContent = String(error.message).slice(0, 512); document.documentElement.dataset.component = 'failed'; }
addEventListener('pagehide', () => { controller?.dispose(); renderer?.dispose(); });
