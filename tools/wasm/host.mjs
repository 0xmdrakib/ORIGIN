// Shared browser/Node adapter: no DOM, filesystem, Worker or Node imports.
import {validateGuest, MAX_MEMORY_BYTES} from './binary.mjs';
export const REQUEST_BYTES = 18874368;
export const RESPONSE_BYTES = 67108864;
const U64 = (1n << 64n) - 1n;
const decoder = new TextDecoder('utf-8', {fatal: true});
const encoder = new TextEncoder();
const EXPORTS = ['abi', 'request_begin', 'request_ptr', 'run', 'response_ptr', 'response_len'];
const boundedMessage = error => String(error?.message ?? error).slice(0, 1024);
const fields = (value, names, label) => { if (!value || typeof value !== 'object' || Array.isArray(value) || Object.keys(value).length !== names.length || names.some(name => !Object.hasOwn(value, name))) throw new Error(label + ' fields'); };
const unsigned = value => { if (typeof value !== 'string' || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(value) || value.length > 20 || BigInt(value) > U64) throw new Error('noncanonical unsigned integer'); };
const signed = value => { if (typeof value !== 'string' || !/^(0|-?[1-9][0-9]*)(?![\s\S])/.test(value) || value.length > 20 || BigInt(value) < -(1n << 63n) || BigInt(value) >= (1n << 63n)) throw new Error('noncanonical signed integer'); };
const bool = value => { if (typeof value !== 'boolean') throw new Error('expected boolean'); };
const nullableUnsigned = value => { if (value !== null) unsigned(value); };
const text = value => { if (typeof value !== 'string') throw new Error('expected text'); };
const enumeration = (value, values) => { if (!values.includes(value)) throw new Error('unexpected enum value'); };
const array = (value, limit, check) => { if (!Array.isArray(value) || value.length > limit) throw new Error('array capacity'); for (const item of value) check(item); };

// Duplicate fields and JSON numbers cannot disappear through JSON.parse. This
// bounded parser creates only data objects with no prototype or executable keys.
export function parseGuestJson(raw) {
  if (!(raw instanceof Uint8Array) || raw.length > RESPONSE_BYTES) throw new Error('response byte capacity');
  const source = decoder.decode(raw); let position = 0;
  const whitespace = () => { while (position < source.length && ' \n\r\t'.includes(source[position])) position++; };
  function string() {
    const start = position++; let escaped = false;
    while (position < source.length) {
      const character = source[position++];
      if (!escaped && character === '"') {
        const value = JSON.parse(source.slice(start, position));
        for (let index = 0; index < value.length; index++) { const code = value.charCodeAt(index); if (code >= 0xd800 && code <= 0xdbff) { const next = value.charCodeAt(++index); if (!(next >= 0xdc00 && next <= 0xdfff)) throw new Error('invalid Unicode surrogate'); } else if (code >= 0xdc00 && code <= 0xdfff) throw new Error('invalid Unicode surrogate'); }
        return value;
      }
      if (!escaped && character === '\\') escaped = true; else escaped = false;
    }
    throw new Error('unterminated JSON string');
  }
  function read(depth = 0) {
    if (depth > 64) throw new Error('response nesting capacity'); whitespace(); const character = source[position];
    if (character === '"') return string();
    if (character === '{') {
      position++; const result = Object.create(null); whitespace(); if (source[position] === '}') { position++; return result; }
      while (true) { whitespace(); if (source[position] !== '"') throw new Error('JSON object key'); const key = string(); if (Object.hasOwn(result, key)) throw new Error('duplicate JSON field'); whitespace(); if (source[position++] !== ':') throw new Error('JSON object separator'); result[key] = read(depth + 1); whitespace(); const end = source[position++]; if (end === '}') return result; if (end !== ',') throw new Error('JSON object delimiter'); }
    }
    if (character === '[') {
      position++; const result = []; whitespace(); if (source[position] === ']') { position++; return result; }
      while (true) { if (result.length >= 1048576) throw new Error('response array capacity'); result.push(read(depth + 1)); whitespace(); const end = source[position++]; if (end === ']') return result; if (end !== ',') throw new Error('JSON array delimiter'); }
    }
    for (const [literal, value] of [['null', null], ['true', true], ['false', false]]) if (source.startsWith(literal, position)) { position += literal.length; return value; }
    throw new Error('unexpected JSON value; integer observations must be strings');
  }
  const value = read(); whitespace(); if (position !== source.length) throw new Error('JSON trailing bytes'); return value;
}

function ioError(value) { fields(value, value?.kind === 'system' ? ['kind', 'code'] : ['kind'], 'IO error'); enumeration(value.kind, ['authority_denied', 'invalid_path', 'not_found', 'already_exists', 'permission_denied', 'invalid_utf8', 'too_large', 'limit_reached', 'system']); if (value.kind === 'system') signed(value.code); }
function outcome(value) { fields(value, value?.status === 'ok' ? ['status'] : ['status', 'error'], 'IO outcome'); enumeration(value.status, ['ok', 'error']); if (value.status === 'error') ioError(value.error); }
function finalization(value) { fields(value, ['status', 'created', 'bytes', 'error'], 'write finalization'); enumeration(value.status, ['finished', 'failed', 'aborted']); bool(value.created); unsigned(value.bytes); if (value.error !== null) ioError(value.error); }
function io(value) {
  fields(value, ['scoped_boundary', 'policy', 'authority', 'resources', 'attempted_operations', 'bytes_read', 'bytes_written', 'unrecorded_limit_rejections', 'events'], 'IO');
  if (value.scoped_boundary !== 'virtual_directories') throw new Error('virtual IO boundary'); enumeration(value.policy, ['explicit_authority', 'ambient_compatible']);
  for (const name of ['attempted_operations', 'bytes_read', 'bytes_written', 'unrecorded_limit_rejections']) unsigned(value[name]);
  fields(value.authority, ['attempted_operations', 'unrecorded_limit_rejections', 'revocations', 'events'], 'authority'); for (const name of ['attempted_operations', 'unrecorded_limit_rejections', 'revocations']) unsigned(value.authority[name]);
  array(value.authority.events, 256, event => { fields(event, ['sequence', 'operation', 'scope', 'parent', 'path', 'path_bytes', 'path_truncated', 'outcome'], 'authority event'); unsigned(event.sequence); unsigned(event.path_bytes); nullableUnsigned(event.scope); nullableUnsigned(event.parent); text(event.path); bool(event.path_truncated); enumeration(event.operation, ['acquire_read', 'acquire_create', 'narrow_read', 'narrow_create', 'revoke_all']); outcome(event.outcome); });
  fields(value.resources, ['live_handles', 'peak_handles', 'opened_handles', 'closed_handles', 'finished_writers', 'failed_writers', 'aborted_writers', 'events'], 'resources'); for (const name of Object.keys(value.resources)) if (name !== 'events') unsigned(value.resources[name]);
  if (value.resources.live_handles !== '0' || value.resources.opened_handles !== value.resources.closed_handles || BigInt(value.resources.peak_handles) > 32n) throw new Error('unbalanced guest resource ownership');
  array(value.resources.events, 512, event => { fields(event, ['sequence', 'operation', 'resource', 'authority_scope', 'reason', 'finalization'], 'resource event'); for (const name of ['sequence', 'resource', 'authority_scope']) unsigned(event[name]); enumeration(event.operation, ['open_read', 'close_read', 'open_write', 'close_write']); if (event.reason !== null) enumeration(event.reason, ['scope_exit', 'return', 'break', 'continue', 'propagate', 'trap', 'explicit']); if (event.finalization !== null) finalization(event.finalization); });
  array(value.events, 256, event => { fields(event, ['sequence', 'authority_scope', 'resource', 'operation', 'path', 'path_truncated', 'path_bytes', 'outcome', 'transferred_bytes', 'created'], 'IO event'); for (const name of ['sequence', 'path_bytes', 'transferred_bytes']) unsigned(event[name]); nullableUnsigned(event.authority_scope); nullableUnsigned(event.resource); text(event.path); bool(event.path_truncated); bool(event.created); enumeration(event.operation, ['read_text', 'write_text_new', 'open_read', 'read_line', 'open_write', 'write_text', 'finish_write']); outcome(event.outcome); });
}
function snapshot(value) {
  fields(value, ['schema_version', 'boundary', 'durability', 'directories', 'files'], 'virtual snapshot');
  if (value.schema_version !== 'origin.virtual-io-result/0.1' || value.boundary !== 'virtual_directories' || value.durability !== 'memory_only') throw new Error('virtual snapshot contract');
  const paths = new Set();
  const path = value => { text(value); const parts = value.split('/'); if (!value || encoder.encode(value).length > 4096 || parts.length > 128) throw new Error('virtual portable path'); for (const part of parts) { const base = part.split('.')[0].replace(/ +$/, '').replace(/[a-z]/g, c => c.toUpperCase()); if (!part || part === '.' || part === '..' || encoder.encode(part).length > 255 || part.endsWith('.') || part.endsWith(' ') || /[\x00-\x1f\x7f-\x9f\\:<>"|?*]/.test(part) || ['CON','PRN','AUX','NUL','CONIN$','CONOUT$','CLOCK$'].includes(base) || /^(COM|LPT)[1-9¹²³](?![\s\S])/.test(base)) throw new Error('virtual portable component'); } if (paths.has(value)) throw new Error('virtual duplicate path'); paths.add(value); };
  const sorted = values => { for (let index = 1; index < values.length; index++) { const left = [...values[index - 1]].map(c => c.codePointAt(0)), right = [...values[index]].map(c => c.codePointAt(0)); let order = left.length - right.length; for (let n = 0; n < Math.min(left.length, right.length); n++) if (left[n] !== right[n]) { order = left[n] - right[n]; break; } if (order >= 0) throw new Error('virtual path order'); } };
  array(value.directories, 1024, path); sorted(value.directories); let total = 0;
  array(value.files, 1024, file => { fields(file, ['path', 'bytes_hex'], 'virtual file'); path(file.path); if (typeof file.bytes_hex !== 'string' || file.bytes_hex.length % 2 || file.bytes_hex.length > 16777216 || /[^0-9a-f]/.test(file.bytes_hex)) throw new Error('virtual file hex'); total += file.bytes_hex.length / 2; });
  sorted(value.files.map(file => file.path)); const directories = new Set(value.directories); for (const name of paths) { const slash = name.lastIndexOf('/'); if (slash !== -1 && !directories.has(name.slice(0, slash))) throw new Error('virtual parent directory'); }
  if (total > 8388608 || value.files.length + value.directories.length > 1024) throw new Error('virtual snapshot storage capacity');
}
export function validateGuestResult(value, guestStatus) {
  fields(value, ['schema_version', 'host_abi', 'runtime_abi', 'integer_encoding', 'status', 'source_schema_version', 'result', 'frames', 'error'], 'Wasm result');
  if (value.schema_version !== 'origin.wasm-result/0.1' || value.host_abi !== 'origin.wasm-host/1' || value.runtime_abi !== 'origin.native-runtime/2' || value.integer_encoding !== 'canonical_decimal_strings') throw new Error('Wasm result identity');
  const expected = ['ok', 'program_error', 'configuration_error', 'transport_error'][guestStatus]; if (!expected || value.status !== expected) throw new Error('guest status/result mismatch');
  if (guestStatus >= 2) { if (value.result !== null || value.frames !== null || value.source_schema_version !== null) throw new Error('rejected request fabricated execution'); fields(value.error, ['kind', 'message'], 'transport error'); if (value.error.kind !== (guestStatus === 2 ? 'configuration' : 'response_capacity')) throw new Error('transport error kind'); text(value.error.message); if ([...value.error.message].length > 512) throw new Error('transport error message capacity'); return value; }
  if (value.error !== null || value.source_schema_version !== (guestStatus ? 'origin.diagnostics/0.17' : 'origin.execution/0.17')) throw new Error('execution lineage');
  fields(value.frames, ['live_slot_limit', 'peak_slots'], 'frames'); unsigned(value.frames.live_slot_limit); unsigned(value.frames.peak_slots); if (value.frames.live_slot_limit !== '65536' || BigInt(value.frames.peak_slots) > 65536n) throw new Error('frame bound');
  const result = value.result;
  fields(result, guestStatus ? ['path', 'diagnostics', 'io', 'virtual_io', 'metrics'] : ['output', 'io', 'virtual_io', 'metrics'], 'execution result');
  if (guestStatus) { text(result.path); array(result.diagnostics, 1, diagnostic => { fields(diagnostic, ['severity', 'code', 'message', 'span', 'line', 'column', 'help'], 'diagnostic'); if (diagnostic.severity !== 'error') throw new Error('diagnostic severity'); text(diagnostic.code); text(diagnostic.message); fields(diagnostic.span, ['start', 'end'], 'span'); unsigned(diagnostic.span.start); unsigned(diagnostic.span.end); unsigned(diagnostic.line); unsigned(diagnostic.column); if (diagnostic.help !== null) text(diagnostic.help); }); if (result.diagnostics.length !== 1) throw new Error('diagnostic count'); }
  else array(result.output, 10000, text);
  io(result.io); snapshot(result.virtual_io); fields(result.metrics, ['steps', 'value_work', 'peak_depth', 'named_calls', 'closure_calls', 'native_callbacks', 'elapsed_ns'], 'metrics'); for (const metric of Object.values(result.metrics)) unsigned(metric);
  if (BigInt(result.metrics.steps) > 10000n || BigInt(result.metrics.value_work) > 67108864n || BigInt(result.metrics.peak_depth) > 96n) throw new Error('logical execution bounds'); return value;
}

export async function createOneShotHost({bytes, clock, generation = 1, expectedClass = 'production', testCheckpoint = null, clockKind = 'provided_monotonic', enableProbes = false}) {
  if (!Number.isSafeInteger(generation) || generation <= 0 || typeof clock !== 'function' || !['production', 'instrumented'].includes(expectedClass)) throw new Error('host configuration');
  const instrumented = expectedClass === 'instrumented';
  if (instrumented !== (typeof testCheckpoint === 'function')) throw new Error('host checkpoint classification');
  const inventory = validateGuest(bytes, instrumented);
  const module = await WebAssembly.compile(bytes);
  const actualImports = WebAssembly.Module.imports(module).map(({module, name, kind}) => ({module, name, kind}));
  const actualExports = WebAssembly.Module.exports(module).map(({name, kind}) => ({name, kind}));
  if (JSON.stringify(actualImports) !== JSON.stringify(inventory.imports.map(({module, name, kind}) => ({module, name, kind}))) || JSON.stringify(actualExports) !== JSON.stringify(inventory.exports.map(({name, kind}) => ({name, kind})))) throw new Error('engine/parser inventory mismatch');
  let phase = 'instantiate', state = 'fresh', valid = true, calls = 0, first = null, last = null, checkpointCalls = 0, instance;
  const imports = {origin_host: {monotonic_ns() { const value = clock(); if (typeof value !== 'bigint' || value < 0n || value > U64 || (last !== null && value < last)) throw new Error('invalid monotonic clock'); if (first === null) first = value; last = value; calls++; return BigInt.asIntN(64, value); }}};
  if (instrumented) imports.origin_test = {checkpoint() { checkpointCalls++; testCheckpoint({generation, calls: checkpointCalls}); }};
  instance = await WebAssembly.instantiate(module, imports);
  const api = instance.exports;
  if (!(api.memory instanceof WebAssembly.Memory) || (typeof SharedArrayBuffer !== 'undefined' && api.memory.buffer instanceof SharedArrayBuffer) || api.origin_wasm_abi() !== 1) throw new Error('guest ABI/memory');
  let initial = api.memory.buffer.byteLength, peak = initial;
  const memory = () => { const length = api.memory.buffer.byteLength; if (length > MAX_MEMORY_BYTES || length < initial) throw new Error('guest memory ceiling'); peak = Math.max(peak, length); return api.memory.buffer; };
  const range = (pointer, length) => { if (!Number.isInteger(pointer) || pointer < -2147483648 || pointer > 2147483647 || !Number.isInteger(length) || length < 0 || length > RESPONSE_BYTES) throw new Error('guest span scalar'); const start = pointer >>> 0; const end = start + length; const buffer = memory(); if (!Number.isSafeInteger(end) || (length && start === 0) || end > buffer.byteLength) throw new Error('guest span range'); return new Uint8Array(buffer, start, length); };
  const observation = (terminal, reason, raw, status) => ({generation: String(generation), terminal, reason, phase, guest_status: status === null ? null : String(status), raw, memory: {initial_bytes: String(initial), peak_bytes: String(peak), max_bytes: String(MAX_MEMORY_BYTES)}, clock: {kind: clockKind, calls: String(calls), first_ns: first === null ? null : first.toString(), last_ns: last === null ? null : last.toString()}, checkpoint: {observed: checkpointCalls !== 0, calls: String(checkpointCalls)}});
  const controller = {
    inventory,
    run(request) {
      if (!valid || state !== 'fresh') throw new Error('once-terminal or reentrant host invocation');
      state = 'running'; let raw = null, status = null;
      try {
        phase = 'request';
        if (!(request instanceof Uint8Array) || request.length > REQUEST_BYTES) { valid = false; state = 'terminal'; return observation('rejected', 'request_capacity', null, null); }
        const begun = api.origin_wasm_request_begin(request.length); if (begun !== 0) throw new Error('guest request admission status ' + begun);
        const destination = range(api.origin_wasm_request_ptr(), request.length); destination.set(request);
        phase = 'run'; status = api.origin_wasm_run(); memory(); if (!valid) throw new Error('invalidated host generation'); if (!Number.isInteger(status) || status < 0 || status > 3) throw new Error('guest run status');
        phase = 'response'; const length = api.origin_wasm_response_len(); if (!Number.isInteger(length) || length <= 0 || length > RESPONSE_BYTES) throw new Error('guest response capacity');
        raw = range(api.origin_wasm_response_ptr(), length).slice(); validateGuestResult(parseGuestJson(raw), status);
        state = 'terminal'; valid = false; phase = 'done'; return observation(status === 3 ? 'unavailable' : 'completed', status === 3 ? 'guest_transport_error' : null, raw, status);
      } catch (error) { try { memory(); } catch {} state = 'terminal'; valid = false; return observation('unavailable', boundedMessage(error), raw, status); }
    },
    invalidate() { valid = false; state = 'terminal'; },
  };
  if (enableProbes) controller.probe = (name, ...args) => { if (!EXPORTS.includes(name)) throw new Error('unknown test export'); const result = api['origin_wasm_' + name](...args); memory(); return result; };
  return controller;
}
