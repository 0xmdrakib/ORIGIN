import test from 'node:test';
import assert from 'node:assert/strict';
import {encoder, parseComponentJson, validateManifest, validateData, encodeRequest} from './codec.mjs';
import {validateComponentResult} from './host.mjs';
import {manifestFixture, resultFixture} from './test-fixtures.mjs';
test('lossless parser rejects duplicate, numeric, malformed Unicode and excessive wire nesting', () => {
  for (const source of ['{"a":true,"a":false}', '{"a":1}', '"\\ud800"', 'true false', '['.repeat(198) + 'null' + ']'.repeat(198)]) assert.throws(() => parseComponentJson(encoder.encode(source)));
  const parsed = parseComponentJson(encoder.encode('{"__proto__":{"polluted":true}}'));
  assert.equal(Object.getPrototypeOf(parsed), null); assert.equal({}.polluted, undefined);
  assert.throws(() => parseComponentJson(new Uint8Array([255])));
});
test('descriptor authority requires fixed typed roles and canonical outer Result', () => {
  validateManifest(manifestFixture());
  for (const mutate of [manifest => manifest.exports[1].parameters.shift(), manifest => manifest.exports[0].transitive_effects.push('print'), manifest => manifest.types[7].runtime_name = 'm.origin#Result', manifest => manifest.types[0].fields.push({name: 'unknown', type_id: '999'}), manifest => manifest.types[5].id = '05', manifest => manifest.exports[2].function = '0']) {
    const manifest = manifestFixture(); mutate(manifest); assert.throws(() => validateManifest(manifest));
  }
});
test('typed Int64 handles exact endpoints and rejects narrowing/noncanonical data', () => {
  const compiled = validateManifest(manifestFixture());
  for (const value of ['-9223372036854775808', '9223372036854775807', '9007199254740993']) validateData(compiled, '5', value);
  for (const value of [42, '01', '-0', '1\n', '9223372036854775808', '-9223372036854775809', '١']) assert.throws(() => validateData(compiled, '5', value));
  assert.throws(() => validateData(compiled, '0', {unchecked: true}));
  assert.throws(() => validateData(compiled, '2', {variant: 'constructor', fields: {}}));
  assert.throws(() => validateData(compiled, '1', {revision: '1'}, {nodes: 0}, 64));
});
test('complete result checks typed data, real observations and encoded counts', () => {
  const manifest = manifestFixture(), compiled = validateManifest(manifest), request = {schema_version: 'origin.component-invoke/0.1', role: 'init', arguments: [{}]};
  const result = resultFixture(manifest, request, {revision: '0'});
  validateComponentResult(compiled, result, 0, 'init');
  for (const mutate of [value => value.value.revision = 1, value => value.bridge.encoded_nodes = '0', value => value.io.resources.live_handles = '1', value => value.metrics.steps = '10001', value => value.role = 'view', value => value.status = 'component_error', value => value.bridge.invocations = '0', value => value.frames.peak_slots = '65537']) {
    const bad = structuredClone(result); mutate(bad); assert.throws(() => validateComponentResult(compiled, bad, 0, 'init'));
  }
});
test('admission errors cannot fabricate execution; no key-order dependency', () => {
  const manifest = manifestFixture(), compiled = validateManifest(manifest), request = {schema_version: 'origin.component-invoke/0.1', role: 'init', arguments: [{}]};
  const result = resultFixture(manifest, request, {revision: '0'});
  Object.assign(result, {status: 'invalid_request', stage: 'admission', role: null, value: null, metrics: null, frames: null, io: null, error: {kind: 'admission', message: 'bad request'}, bridge: Object.fromEntries(Object.keys(result.bridge).map(key => [key, '0']))});
  validateComponentResult(compiled, result, 2);
  const bad = structuredClone(result); bad.bridge.invocations = '1'; assert.throws(() => validateComponentResult(compiled, bad, 2));
  assert.deepEqual(parseComponentJson(encodeRequest(compiled, 'init', [{}])).arguments[0], Object.create(null));
});
test('invocation-stage frame/charge failure may truthfully have zero entered calls', () => {
  const manifest = manifestFixture(), compiled = validateManifest(manifest), request = {schema_version: 'origin.component-invoke/0.1', role: 'init', arguments: [{}]};
  const result = resultFixture(manifest, request, {revision: '0'});
  Object.assign(result, {status: 'program_error', stage: 'invocation', value: null, path: 'm.origin', source_schema_version: 'origin.diagnostics/0.17', diagnostics: [{severity: 'error', code: 'E0300', message: 'fuel', span: {start: '0', end: '1'}, line: '1', column: '1', help: null}]});
  result.bridge.invocations = '0'; result.bridge.encoded_nodes = '0'; result.metrics.named_calls = '0';
  validateComponentResult(compiled, result, 1, 'init');
});
