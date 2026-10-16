import {startAttempt} from './browser-supervisor.mjs';

const element = id => document.getElementById(id);
const nonce = location.pathname.split('/')[2];
const status = element('status');
const preview = element('preview');
const violations = [];
document.addEventListener('securitypolicyviolation', event => {
  if (violations.length < 32) violations.push({directive: event.effectiveDirective, blocked_uri: event.blockedURI,
    source_file: event.sourceFile, line: event.lineNumber, column: event.columnNumber,
    disposition: event.disposition, status_code: event.statusCode, sample: event.sample});
});
let cases = [];
let active = null;
let generation = 0;
let running = false;
const rows = [];
const sha = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)),
  byte => byte.toString(16).padStart(2, '0')).join('');
async function post(path, body, metadata = null) {
  const headers = {'Content-Type': metadata ? 'application/octet-stream' : 'application/json', 'X-Origin-Session': nonce};
  if (metadata) headers['X-Origin-Metadata'] = encodeURIComponent(JSON.stringify(metadata));
  const response = await fetch(path, {method: 'POST', headers, body, credentials: 'same-origin'});
  if (!response.ok) throw new Error(`evidence retention failed (${response.status})`);
}
async function bytesAt(path, expected, cap) {
  const response = await fetch(path, {credentials: 'same-origin', cache: 'no-store'});
  if (!response.ok) throw new Error(`asset fetch failed (${response.status})`);
  const length = response.headers.get('content-length');
  if (!length || !/^\d+$/.test(length) || Number(length) > cap) throw new Error('invalid bounded asset length');
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.length !== Number(length) || bytes.length > cap || await sha(bytes) !== expected) throw new Error('asset identity mismatch');
  return bytes;
}
element('cancel').addEventListener('click', () => active?.cancel());
element('run').addEventListener('click', async () => {
  if (running) return;
  running = true;
  element('run').disabled = true;
  let completed = 0;
  try {
    await post('environment', JSON.stringify({user_agent: navigator.userAgent, platform: navigator.platform,
      language: navigator.language, cross_origin_isolated: crossOriginIsolated, secure_context: isSecureContext,
      origin: location.origin, clock_kind: 'performance.now relative milliseconds converted to BigInt nanoseconds',
      wasm_supported: typeof WebAssembly === 'object', worker_supported: typeof Worker === 'function'}));
    for (let index = 0; index < cases.length; index++) {
      const specification = cases[index];
      status.textContent = `Running ${index + 1}/${cases.length}: ${specification.name}`;
      rows[index].textContent = 'Loading';
      const wasm = await bytesAt(specification.wasm_url, specification.wasm_sha256, 128 * 1048576);
      const request = await bytesAt(specification.request_url, specification.request_sha256, 18 * 1048576);
      active = startAttempt({generation: ++generation, specification, wasm, request,
        onPhase: phase => { rows[index].textContent = phase; }});
      element('cancel').disabled = false;
      const observation = await active.result;
      active = null;
      element('cancel').disabled = true;
      const raw = observation.raw;
      const metadata = {...observation, raw: undefined, name: specification.name, profile: specification.profile,
        raw_sha256: raw === null ? null : await sha(raw), raw_bytes: raw === null ? null : String(raw.length)};
      const shown = raw === null ? `${observation.terminal}: ${observation.reason}` :
        new TextDecoder().decode(raw.subarray(0, 16384));
      // Source output is always text; hostile HTML is never parsed as markup.
      preview.textContent = shown;
      metadata.ui_preview_truncated = raw !== null && raw.length > 16384;
      element('preview-note').textContent = raw === null ?
        'No final guest response is available for this attempt. The host outcome is retained separately.' : metadata.ui_preview_truncated ?
        'Preview truncated to the first 16 KiB. Full raw response retained separately.' :
        'Full response fits within the 16 KiB preview. Raw bytes retained separately.';
      await post(`result/${index}`, raw ?? new Uint8Array(), metadata);
      rows[index].textContent = `${observation.terminal} · final observation ${observation.final_observation}`;
      completed++;
    }
    await post('final', JSON.stringify({completed, cases: cases.length, violations,
      ui: {preview_uses_text_content: true, preview_bytes_limit: 16384, workers_disposed_after_terminal: true},
      status: 'captured'}));
    status.textContent = `Captured ${completed}/${cases.length} browser attempts`;
    document.documentElement.dataset.observations = 'captured';
  } catch (error) {
    active?.cancel();
    active = null;
    status.textContent = String(error.message).slice(0, 512);
    document.documentElement.dataset.observations = 'failed';
  } finally {
    element('cancel').disabled = true;
    // A retained session is one-shot. Reloading cannot overwrite evidence.
    running = false;
  }
});
try {
  const response = await fetch('cases.json', {cache: 'no-store'});
  if (!response.ok) throw new Error('case manifest unavailable');
  const manifest = await response.json();
  if (manifest.report_version !== 'origin.wasm-browser-cases/1' || !Array.isArray(manifest.cases)) throw new Error('unsupported case manifest');
  cases = manifest.cases;
  for (const item of cases) {
    const row = document.createElement('tr');
    for (const text of [item.name, item.profile, 'Pending']) {
      const cell = document.createElement('td');
      cell.textContent = text;
      row.appendChild(cell);
    }
    rows.push(row.lastChild);
    element('cases').appendChild(row);
  }
  element('environment').textContent = navigator.userAgent;
  status.textContent = `Ready: ${cases.length} retained cases`;
  element('run').disabled = cases.length === 0;
  document.documentElement.dataset.observations = 'ready';
} catch (error) { status.textContent = error.message; }
