import assert from 'node:assert/strict';
import {parseGuestJson, validateGuestResult} from './host.mjs';
const bytes = value => new TextEncoder().encode(value);
const invalid = ['{"x":1}', '{"x":true,"x":false}', '[NaN]', '"\\ud800"', '{} {}'];
for (const value of invalid) assert.throws(() => parseGuestJson(bytes(value)), undefined, value);
assert.deepEqual({...parseGuestJson(bytes('{"__proto__":"data","x":"9007199254740993"}'))}, {['__proto__']: 'data', x: '9007199254740993'});
const empty = {schema_version: 'origin.wasm-result/0.1', host_abi: 'origin.wasm-host/1', runtime_abi: 'origin.native-runtime/2', integer_encoding: 'canonical_decimal_strings', status: 'configuration_error', source_schema_version: null, result: null, frames: null, error: {kind: 'configuration', message: 'bad'}};
assert.equal(validateGuestResult(empty, 2), empty);
assert.throws(() => validateGuestResult({...empty, result: {}}, 2));
assert.throws(() => validateGuestResult({...empty, error: {kind: 'response_capacity', message: 'bad'}}, 2));
assert.throws(() => validateGuestResult({...empty, error: {kind: 'configuration', message: '🧪'.repeat(513)}}, 2));
assert.throws(() => validateGuestResult({...empty, frames: {live_slot_limit: '65536\n', peak_slots: '0'}}, 2));
const success = {schema_version: empty.schema_version, host_abi: empty.host_abi, runtime_abi: empty.runtime_abi, integer_encoding: empty.integer_encoding, status: 'ok', source_schema_version: 'origin.execution/0.17', frames: {live_slot_limit: '65536', peak_slots: '1'}, error: null,
 result: {output: [], io: {scoped_boundary: 'virtual_directories', policy: 'explicit_authority', authority: {attempted_operations: '0', unrecorded_limit_rejections: '0', revocations: '0', events: []}, resources: {live_handles: '0', peak_handles: '0', opened_handles: '0', closed_handles: '0', finished_writers: '0', failed_writers: '0', aborted_writers: '0', events: []}, attempted_operations: '0', bytes_read: '0', bytes_written: '0', unrecorded_limit_rejections: '0', events: []}, virtual_io: {schema_version: 'origin.virtual-io-result/0.1', boundary: 'virtual_directories', durability: 'memory_only', directories: [], files: [{path: 'a', bytes_hex: '00'}]}, metrics: {steps: '1', value_work: '0', peak_depth: '1', named_calls: '0', closure_calls: '0', native_callbacks: '0', elapsed_ns: '1'}}};
validateGuestResult(success, 0);
for (const value of ['1\n', '1\r', '01', '+1', '-0', '18446744073709551616']) { const mutation = structuredClone(success); mutation.result.metrics.steps = value; assert.throws(() => validateGuestResult(mutation, 0), undefined, value); }
for (const value of ['00\n', 'AA', '0']) { const mutation = structuredClone(success); mutation.result.virtual_io.files[0].bytes_hex = value; assert.throws(() => validateGuestResult(mutation, 0), undefined, value); }
for (const value of ['../x', 'a//x', 'NUL', 'a/x', 'a\n']) { const mutation = structuredClone(success); mutation.result.virtual_io.files[0].path = value; assert.throws(() => validateGuestResult(mutation, 0), undefined, value); }
const signed = structuredClone(success); signed.result.io.events = [{sequence: '0', authority_scope: null, resource: null, operation: 'read_text', path: 'x', path_truncated: false, path_bytes: '1', outcome: {status: 'error', error: {kind: 'system', code: '-1\n'}}, transferred_bytes: '0', created: false}]; assert.throws(() => validateGuestResult(signed, 0));
console.log('Wasm host parser/canonical integer/hex mutation checks passed');
