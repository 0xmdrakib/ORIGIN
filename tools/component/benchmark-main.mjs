import {createRenderer, validateView} from './renderer.mjs';
import {init, update, view} from './baseline.mjs';
import {startAttempt} from './browser-supervisor.mjs';
import {parseComponentJson, validateManifest, validateRequest, encodeRequest, canonicalStringify} from './codec.mjs';
import {validateComponentResult} from './host.mjs';
const element = id => document.getElementById(id), nonce = location.pathname.split('/')[2];
const status = element('benchmark-status'), root = element('benchmark-root'), preview = element('benchmark-preview');
const sha = async bytes => [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))].map(byte => byte.toString(16).padStart(2, '0')).join('');
const pageState = () => ({visibility_state: document.visibilityState, has_focus: document.hasFocus()});
const visiblePage = () => { if (document.visibilityState !== 'visible') throw new Error('Comparison timing requires a visible page.'); return pageState(); };
const nextFrame = () => new Promise((resolve, reject) => {
  try { visiblePage(); } catch (error) { reject(error); return; }
  let frame = null;
  const timer = setTimeout(() => { if (frame !== null) cancelAnimationFrame(frame); reject(new Error('Comparison frame deadline exceeded.')); }, 15000);
  try { frame = requestAnimationFrame(() => { clearTimeout(timer); try { visiblePage(); resolve(performance.now()); } catch (error) { reject(error); } }); }
  catch (error) { clearTimeout(timer); reject(error); }
});
const equal = (actual, expected) => { if (canonicalStringify(actual) !== canonicalStringify(expected)) throw new Error('Comparison View differs from the retained source oracle.'); };
const assets = [], violations = [];
document.addEventListener('securitypolicyviolation', event => { if (violations.length < 32) violations.push({directive: event.effectiveDirective, blocked_uri: event.blockedURI, source_file: event.sourceFile, line: event.lineNumber, column: event.columnNumber, disposition: event.disposition}); });
async function post(path, body, metadata = null) {
  const headers = {'Content-Type': metadata ? 'application/octet-stream' : 'application/json', 'X-Origin-Session': nonce}; if (metadata) headers['X-Origin-Metadata'] = encodeURIComponent(JSON.stringify(metadata));
  const response = await fetch(path, {method: 'POST', headers, body, credentials: 'same-origin'}); if (!response.ok) throw new Error('Comparison retention rejected (' + response.status + ').');
}
async function bytesAt(path, expected, cap) {
  const response = await fetch(path, {cache: 'no-store', credentials: 'same-origin'}); if (!response.ok) throw new Error('Comparison input unavailable.');
  const length = response.headers.get('content-length'); if (!length || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(length) || Number(length) > cap) throw new Error('Comparison input bound.');
  const reader = response.body.getReader(), parts = []; let count = 0;
  try { while (true) { const {done, value} = await reader.read(); if (done) break; count += value.length; if (count > Number(length) || count > cap) throw new Error('Comparison input grew.'); parts.push(value); } }
  finally { await reader.cancel(); reader.releaseLock(); }
  const bytes = new Uint8Array(count); let offset = 0; for (const part of parts) { bytes.set(part, offset); offset += part.length; }
  if (count !== Number(length) || await sha(bytes) !== expected) throw new Error('Comparison input identity.');
  assets.push({url: path, sha256: expected, bytes: String(count)}); return bytes;
}
let bundle, wasm, manifest, compiled, props, baseView, nextView, event, createSvelte, active = null, cancelled = false, running = false;
let sequence = 0;
async function role(name, arguments_) {
  if (cancelled) throw new Error('Comparison cancelled.');
  const index = sequence++, generation = String(index + 1), identity = crypto.randomUUID(), request = encodeRequest(compiled, name, arguments_);
  const label = 'benchmark-' + index + '-' + name;
  await post('attempt/' + index + '/request', request, {name: label, role: name, generation, worker_identity: identity, request_sha256: await sha(request), request_bytes: String(request.length)});
  let observation;
  if (cancelled) observation = {generation, worker_identity: identity, terminal: 'cancelled', reason: 'cancelled before Worker construction', phase: 'starting', guest_status: null, raw: null, memory: null, clock: null, final_observation: 'unavailable'};
  else { active = startAttempt({generation, identity, manifest, wasm: wasm.slice(), request: request.slice(), role: name, timeoutMs: bundle.timeout_ms ?? 15000}); observation = await active.result; active = null; }
  const raw = observation.raw;
  await post('attempt/' + index + '/result', raw ?? new Uint8Array(), {...observation, raw: undefined, name: label, role: name, raw_sha256: raw === null ? null : await sha(raw), raw_bytes: raw === null ? null : String(raw.length)});
  if (observation.terminal !== 'completed' || observation.guest_status !== '0') throw new Error('Comparison role did not return Ok.');
  return validateComponentResult(compiled, parseComponentJson(raw), 0, name).value;
}
const reducedMotionForComparison = {matches: true, addEventListener() {}, removeEventListener() {}};
async function engine(name) {
  root.replaceChildren();
  if (name === 'svelte') return createSvelte(root, structuredClone(props));
  let state;
  const renderer = createRenderer(root, {onEvent() {}, onCancel() {}, motion: reducedMotionForComparison});
  let current;
  const commit = next => { validateView(next); renderer.apply(next); current = next; };
  if (name === 'origin') { state = await role('init', [props]); commit(await role('view', [props, state])); }
  else { state = init(props).fields.value; commit(view(props, state).fields.value); }
  return {async dispatch(event) {
    const candidate = name === 'origin' ? await role('update', [props, state, event]) : update(props, state, event).fields.value;
    const next = name === 'origin' ? await role('view', [props, candidate]) : view(props, candidate).fields.value;
    commit(next); state = candidate;
  }, async showView(value) { commit(value); }, getView: () => current, dispose: () => renderer.dispose()};
}
element('cancel-benchmark').addEventListener('click', () => { cancelled = true; active?.cancel(); });
element('run-benchmark').addEventListener('click', async () => {
  if (running || !createSvelte) return; running = true; cancelled = false; element('run-benchmark').disabled = true; element('cancel-benchmark').disabled = false;
  const report = {report_version: 'origin.component-browser-benchmark/1', status: 'running',
    scope: 'Local serial fixture observations. Full ORIGIN paths include four fresh Workers per repetition and evidence-retention HTTP; JS/Svelte reducers run in the parent. Render-only inputs are shared precomputed Views; ORIGIN and plain JS use the same DOM renderer. Next-frame callback latency is not paint or INP. Caches are uncontrolled; no universal ranking.',
    configuration: {warmups: 2, samples: 9, canonical_order: ['origin', 'plain_js', 'svelte'], rotation: 'left by repetition modulo three', comparison_motion_disabled: true},
    framework_receipt_sha256: bundle.benchmark.receipt_sha256, local_uncompressed_asset_payloads: assets, page_start: pageState(), repetitions: [], violations};
  try {
    await post('environment', JSON.stringify({user_agent: navigator.userAgent, platform: navigator.platform, language: navigator.language, origin: location.origin, secure_context: isSecureContext, cross_origin_isolated: crossOriginIsolated, viewport: {width: innerWidth, height: innerHeight}, clock_kind: 'performance.now', scheduling_state_start: pageState()}));
    const canonical = ['origin', 'plain_js', 'svelte'];
    for (let repetition = 0; repetition < 11; repetition++) {
      const rotation = repetition % 3, order = [...canonical.slice(rotation), ...canonical.slice(0, rotation)], measurements = [], repetitionPageStart = visiblePage();
      for (const name of order) {
        if (cancelled) throw new Error('Comparison cancelled.');
        status.textContent = `${repetition < 2 ? 'Warmup' : 'Sample'} ${repetition + 1}/11 · ${name}`;
        await nextFrame();
        const enginePageStart = visiblePage(), mountedStart = performance.now(), current = await engine(name), mountedCommit = performance.now();
        try {
          equal(current.getView(), baseView); const mountedFrame = await nextFrame();
          const eventStart = performance.now(); await current.dispatch(structuredClone(event)); const eventCommit = performance.now(); equal(current.getView(), nextView); const eventFrame = await nextFrame();
          const renderStart = performance.now(); await current.showView(structuredClone(baseView)); const renderCommit = performance.now(); equal(current.getView(), baseView); const renderFrame = await nextFrame();
          const renderedRows = root.querySelectorAll('tbody tr').length; if (renderedRows !== 16) throw new Error('Comparison DOM row count.');
          measurements.push({engine: name, page_start: enginePageStart, page_end: visiblePage(), render_backend: name === 'svelte' ? 'svelte_compiled_keyed_template' : 'shared_typed_dom_renderer', mount_commit_ms: mountedCommit - mountedStart, mount_next_frame_ms: mountedFrame - mountedStart, event_commit_ms: eventCommit - eventStart, event_next_frame_ms: eventFrame - eventStart, render_commit_ms: renderCommit - renderStart, render_next_frame_ms: renderFrame - renderStart, typed_view_equal: true, rendered_rows: String(renderedRows)});
        } finally { await current.dispose(); }
      }
      report.repetitions.push({index: repetition, warmup: repetition < 2, order, page_start: repetitionPageStart, page_end: visiblePage(), engines: measurements});
    }
    report.status = 'passed'; report.role_attempts = sequence; report.page_end = visiblePage();
    await post('benchmark', JSON.stringify(report));
    await post('final', JSON.stringify({status: 'captured', attempts: sequence, ui_records: 0, violations, ui: {uses_text_content: true, workers_disposed_after_terminal: true, benchmark: true}}));
    preview.textContent = JSON.stringify(report, null, 2); status.textContent = 'Local comparison retained: 2 warmups and 9 samples.'; document.documentElement.dataset.observations = 'captured';
  } catch (error) { active?.cancel(); active = null; report.status = 'failed'; report.failure = String(error.message).slice(0, 512); preview.textContent = JSON.stringify(report, null, 2); status.textContent = report.failure; try { await post('benchmark', JSON.stringify(report)); } catch {} document.documentElement.dataset.observations = 'failed'; }
  finally { running = false; element('cancel-benchmark').disabled = true; }
});
try {
  const response = await fetch('bundle.json', {cache: 'no-store'}); if (!response.ok) throw new Error('Comparison bundle unavailable.'); bundle = await response.json();
  if (bundle.report_version !== 'origin.component-browser-bundle/1' || !bundle.benchmark) throw new Error('Pinned compiled comparison unavailable.');
  wasm = await bytesAt(bundle.wasm_url, bundle.wasm_sha256, 128 * 1048576); manifest = parseComponentJson(await bytesAt(bundle.manifest_url, bundle.manifest_sha256, 8 * 1048576)); compiled = validateManifest(manifest); props = parseComponentJson(await bytesAt(bundle.props_url, bundle.props_sha256, 18874368));
  const find = name => { const value = bundle.cases.find(case_ => case_.name === name); if (!value) throw new Error('Comparison case missing.'); return value; };
  baseView = find('initial-view').expected_value; nextView = find('adjust-large-id-view').expected_value; validateView(baseView); validateView(nextView);
  const adjust = find('adjust-large-id'), request = validateRequest(compiled, parseComponentJson(await bytesAt(adjust.request_url, adjust.request_sha256, 18874368))); event = request.arguments[2];
  await bytesAt(bundle.benchmark.svelte_url, bundle.benchmark.svelte_sha256, 8 * 1048576);
  ({createSvelte} = await import(new URL(bundle.benchmark.svelte_url, location.href)));
  element('run-benchmark').disabled = false; status.textContent = 'Ready for the pinned local comparison.'; document.documentElement.dataset.component = 'ready';
} catch (error) { status.textContent = String(error.message).slice(0, 512); element('run-benchmark').disabled = true; document.documentElement.dataset.component = 'failed'; }
