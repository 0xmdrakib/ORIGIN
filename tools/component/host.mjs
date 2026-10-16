// One fresh instance for one fixed role. No DOM, filesystem or Node imports.
import {validateComponentGuest, MAX_MEMORY_BYTES} from './binary.mjs';
import {REQUEST_BYTES, RESPONSE_BYTES, U64, ROLES, exact, uint, text, encoder, parseComponentJson, validateManifest, validateData} from './codec.mjs';
export {REQUEST_BYTES, RESPONSE_BYTES, parseComponentJson, validateManifest, validateData, validateRequest, encodeRequest} from './codec.mjs';
const BRIDGE = ['admitted_nodes', 'materialized_nodes', 'encoded_nodes', 'invocations', 'input_value_work'];
const empty = (value, label) => { if (value !== null) throw new Error(label + ' must be null'); };
function observations(value) {
  exact(value.metrics, ['steps', 'value_work', 'peak_depth', 'named_calls', 'closure_calls', 'native_callbacks', 'elapsed_ns'], 'metrics');
  for (const number of Object.values(value.metrics)) uint(number);
  if (value.bridge.invocations !== (uint(value.metrics.named_calls) > 0n ? '1' : '0')) throw new Error('component invocation observation');
  if (uint(value.metrics.steps) > 10000n || uint(value.metrics.value_work) > 67108864n || uint(value.metrics.peak_depth) > 96n || uint(value.bridge.input_value_work) > uint(value.metrics.value_work)) throw new Error('component logical execution bounds');
  exact(value.frames, ['live_slot_limit', 'peak_slots'], 'frames'); if (value.frames.live_slot_limit !== '65536' || uint(value.frames.peak_slots) > 65536n) throw new Error('component frame bound');
  const io = value.io;
  exact(io, ['scoped_boundary', 'policy', 'authority', 'resources', 'attempted_operations', 'bytes_read', 'bytes_written', 'unrecorded_limit_rejections', 'events'], 'pure component IO');
  if (io.scoped_boundary !== 'virtual_directories' || io.policy !== 'explicit_authority') throw new Error('pure component boundary');
  for (const key of ['attempted_operations', 'bytes_read', 'bytes_written', 'unrecorded_limit_rejections']) if (io[key] !== '0') throw new Error('unexpected component IO work');
  exact(io.authority, ['attempted_operations', 'unrecorded_limit_rejections', 'revocations', 'events'], 'pure component authority');
  for (const key of ['attempted_operations', 'unrecorded_limit_rejections', 'revocations']) if (io.authority[key] !== '0') throw new Error('unexpected authority work');
  exact(io.resources, ['live_handles', 'peak_handles', 'opened_handles', 'closed_handles', 'finished_writers', 'failed_writers', 'aborted_writers', 'events'], 'pure component resources');
  for (const key of Object.keys(io.resources)) if (key !== 'events' && io.resources[key] !== '0') throw new Error('unexpected component resources');
  for (const events of [io.events, io.authority.events, io.resources.events]) if (!Array.isArray(events) || events.length) throw new Error('unexpected component IO events');
}
export function validateComponentResult(compiled, value, guestStatus, expectedRole = null) {
  exact(value, ['schema_version', 'runtime_abi', 'host_abi', 'integer_encoding', 'source_schema_version', 'role', 'status', 'stage', 'value', 'user_error', 'path', 'diagnostics', 'error', 'metrics', 'frames', 'io', 'bridge'], 'component result');
  if (value.schema_version !== 'origin.component-result/0.1' || value.runtime_abi !== 'origin.native-runtime/2' || value.host_abi !== 'origin.component-host/1' || value.integer_encoding !== 'canonical_decimal_strings') throw new Error('component result identity');
  const statuses = [['ok'], ['component_error', 'program_error'], ['invalid_request'], ['backend_error']];
  if (!Number.isInteger(guestStatus) || !statuses[guestStatus]?.includes(value.status)) throw new Error('component status/result mismatch');
  exact(value.bridge, BRIDGE, 'component bridge'); for (const number of Object.values(value.bridge)) uint(number);
  if (uint(value.bridge.admitted_nodes) > 262144n || uint(value.bridge.materialized_nodes) > uint(value.bridge.admitted_nodes) || uint(value.bridge.encoded_nodes) > 262144n || !['0', '1'].includes(value.bridge.invocations) || uint(value.bridge.input_value_work) > 67108864n) throw new Error('component bridge bounds');
  if (!Array.isArray(value.diagnostics) || value.diagnostics.length > 1) throw new Error('component diagnostic count');
  if (!['admission', 'input_materialization', 'invocation', 'result_encoding'].includes(value.stage)) throw new Error('component result stage');
  if (value.stage === 'admission') {
    if (!['invalid_request', 'backend_error'].includes(value.status)) throw new Error('admission status');
    for (const key of ['role', 'source_schema_version', 'value', 'user_error', 'path', 'metrics', 'frames', 'io']) empty(value[key], key);
    if (value.diagnostics.length || Object.values(value.bridge).some(number => number !== '0')) throw new Error('admission fabricated Core observations');
  } else {
    if (!ROLES.includes(value.role) || expectedRole !== null && value.role !== expectedRole) throw new Error('component result role');
    observations(value);
  }
  if (['invalid_request', 'backend_error'].includes(value.status)) {
    exact(value.error, ['kind', 'message'], 'component protocol error'); text(value.error.message, 2048); if ([...value.error.message].length > 512) throw new Error('protocol message capacity');
    const kinds = value.status === 'invalid_request' ? ['admission'] : value.stage === 'admission' ? ['backend_invariant', 'runtime_stack'] : ['backend_invariant', 'result_capacity'];
    if (!kinds.includes(value.error.kind)) throw new Error('protocol error kind');
    for (const key of ['source_schema_version', 'value', 'user_error', 'path']) empty(value[key], key);
    if (value.diagnostics.length || value.status === 'invalid_request' && value.stage !== 'admission') throw new Error('protocol failure lineage');
    return value;
  }
  empty(value.error, 'source error protocol');
  if (value.status === 'program_error') {
    if (!['input_materialization', 'invocation'].includes(value.stage) || value.source_schema_version !== 'origin.diagnostics/0.17' || value.diagnostics.length !== 1) throw new Error('source failure lineage');
    empty(value.value, 'failed value'); empty(value.user_error, 'failed user error'); text(value.path, 4096);
    const source = compiled.manifest.sources.find(source => source.path === value.path); if (!source) throw new Error('diagnostic source');
    const diagnostic = value.diagnostics[0]; exact(diagnostic, ['severity', 'code', 'message', 'span', 'line', 'column', 'help'], 'diagnostic');
    if (diagnostic.severity !== 'error' || typeof diagnostic.code !== 'string' || !/^E[0-9]{4}(?![\s\S])/.test(diagnostic.code)) throw new Error('diagnostic identity');
    text(diagnostic.message); if (diagnostic.help !== null) text(diagnostic.help);
    exact(diagnostic.span, ['start', 'end'], 'diagnostic span'); if (uint(diagnostic.span.end) < uint(diagnostic.span.start) || uint(diagnostic.span.end) > BigInt(encoder.encode(source.text).length) || uint(diagnostic.line) === 0n || uint(diagnostic.column) === 0n) throw new Error('diagnostic location');
    return value;
  }
  if (value.stage !== 'result_encoding' || value.source_schema_version !== null || value.path !== null || value.diagnostics.length || value.bridge.invocations !== '1' || value.bridge.materialized_nodes !== value.bridge.admitted_nodes) throw new Error('completed role lineage');
  const wrapped = value.status === 'component_error' ? {variant: 'Err', fields: {error: value.user_error}} : {variant: 'Ok', fields: {value: value.value}};
  const count = {nodes: 0}; validateData(compiled, compiled.roles.get(value.role).result, wrapped, count);
  if (value.status === 'component_error') empty(value.value, 'Err value'); else empty(value.user_error, 'Ok error');
  if (BigInt(count.nodes - 1) !== uint(value.bridge.encoded_nodes)) throw new Error('encoded node observation');
  return value;
}
const freeze = value => { if (value && typeof value === 'object') { for (const child of Object.values(value)) freeze(child); Object.freeze(value); } return value; };
export async function createComponentHost({bytes, manifest, clock, generation = '1', clockKind = 'provided_monotonic', enableProbes = false}) {
  if (uint(generation) === 0n || typeof clock !== 'function') throw new Error('component host configuration');
  // Clone the static data once so external mutations cannot change validation.
  const compiled = validateManifest(freeze(parseComponentJson(encoder.encode(JSON.stringify(manifest)))));
  const inventory = validateComponentGuest(bytes), module = await WebAssembly.compile(bytes);
  for (const [actual, retained, keys] of [[WebAssembly.Module.imports(module), inventory.imports, ['module', 'name', 'kind']], [WebAssembly.Module.exports(module), inventory.exports, ['name', 'kind']]]) {
    const select = value => Object.fromEntries(keys.map(key => [key, value[key]]));
    if (JSON.stringify(actual.map(select)) !== JSON.stringify(retained.map(select))) throw new Error('component parser/engine inventory mismatch');
  }
  let valid = true, state = 'fresh', phase = 'instantiate', calls = 0n, first = null, last = null;
  const instance = await WebAssembly.instantiate(module, {origin_host: {monotonic_ns() {
    const now = clock(); if (typeof now !== 'bigint' || now < 0n || now > U64 || last !== null && now < last) throw new Error('invalid monotonic clock');
    if (first === null) first = now; last = now; calls++; return BigInt.asIntN(64, now);
  }}});
  const api = instance.exports;
  if (!(api.memory instanceof WebAssembly.Memory) || typeof SharedArrayBuffer !== 'undefined' && api.memory.buffer instanceof SharedArrayBuffer || api.origin_component_abi() !== 1) throw new Error('component ABI/memory');
  const initial = api.memory.buffer.byteLength; let peak = initial;
  const memory = () => { const length = api.memory.buffer.byteLength; if (length < initial || length > MAX_MEMORY_BYTES) throw new Error('component memory ceiling'); peak = Math.max(peak, length); return api.memory.buffer; };
  const range = (pointer, length) => { if (!Number.isInteger(pointer) || pointer < -2147483648 || pointer > 2147483647 || !Number.isInteger(length) || length < 0 || length > RESPONSE_BYTES) throw new Error('component span scalar'); const start = pointer >>> 0, end = start + length, buffer = memory(); if (!Number.isSafeInteger(end) || length && start === 0 || end > buffer.byteLength) throw new Error('component owned span range'); return new Uint8Array(buffer, start, length); };
  const observation = (terminal, reason, raw, status, finalObservation = 'unavailable') => ({generation, terminal, reason, phase, guest_status: status === null ? null : String(status), raw, final_observation: finalObservation,
    memory: {initial_bytes: String(initial), peak_bytes: String(peak), max_bytes: String(MAX_MEMORY_BYTES)},
    clock: {kind: clockKind, calls: calls.toString(), first_ns: first === null ? null : first.toString(), last_ns: last === null ? null : last.toString()}});
  const host = {inventory,
    run(request, expectedRole = null) {
      if (!valid || state !== 'fresh') throw new Error('once-terminal or reentrant component invocation');
      state = 'running'; let raw = null, status = null;
      try {
        phase = 'request';
        if (!(request instanceof Uint8Array) || request.length > REQUEST_BYTES) { valid = false; state = 'terminal'; return observation('rejected', 'request_capacity', null, null); }
        const begun = api.origin_component_request_begin(request.length); if (begun !== 0) throw new Error('component request admission status ' + begun);
        range(api.origin_component_request_ptr(), request.length).set(request);
        phase = 'run'; status = api.origin_component_run(); memory(); if (!valid) throw new Error('invalidated component generation'); if (!Number.isInteger(status) || status < 0 || status > 3) throw new Error('component run status');
        phase = 'response'; const length = api.origin_component_response_len(); if (!Number.isInteger(length) || length <= 0 || length > RESPONSE_BYTES) throw new Error('component response unavailable/capacity');
        raw = range(api.origin_component_response_ptr(), length).slice(); const result = validateComponentResult(compiled, parseComponentJson(raw), status, expectedRole);
        valid = false; state = 'terminal'; phase = 'done'; return observation('completed', null, raw, status, result.metrics === null ? 'not_started' : 'available');
      } catch (error) { try { memory(); } catch {} valid = false; state = 'terminal'; return observation('unavailable', [...String(error?.message ?? error)].slice(0, 512).join(''), raw, status); }
    },
    invalidate() { valid = false; state = 'terminal'; },
  };
  if (enableProbes) host.probe = (name, ...arguments_) => { if (!['abi', 'request_begin', 'request_ptr', 'run', 'response_ptr', 'response_len'].includes(name)) throw new Error('unknown component probe'); const result = api['origin_component_' + name](...arguments_); memory(); return result; };
  return host;
}
