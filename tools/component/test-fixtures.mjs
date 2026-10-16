// Independently assembled unit-test data; these are not execution observations.
import {validateManifest, validateData} from './codec.mjs';
export function manifestFixture() {
  const field = (name, type_id) => ({name, type_id});
  const nominal = (id, kind, name, body) => ({id, kind, declaration: id, arguments: [], runtime_name: 'm.origin#' + name, ...body});
  const result = (id, value) => ({...nominal(id, 'enum', 'unused', {}), declaration: '7', arguments: [value, '4'], runtime_name: 'std:result#Result', variants: [{name: 'Ok', fields: [field('value', value)]}, {name: 'Err', fields: [field('error', '4')]}]});
  return {schema_version: 'origin.component-manifest/0.1', host_abi: 'origin.component-host/1', runtime_abi: 'origin.native-runtime/2', context: 'project', entry: 'm.origin', sources: [{path: 'm.origin', text: 'fn init update view', read_only: false}], models: {props: '0', state: '1', event: '2', view: '3', error: '4'},
    types: [nominal('0', 'record', 'Props', {fields: []}), nominal('1', 'record', 'State', {fields: [field('revision', '5')]}), nominal('2', 'enum', 'Event', {variants: [{name: 'Tick', fields: []}, {name: 'Filter', fields: [field('query', '6')]}]}), nominal('3', 'record', 'View', {fields: [field('revision', '5')]}), nominal('4', 'enum', 'Error', {variants: [{name: 'Invalid', fields: [field('message', '6')]}]}), {id: '5', kind: 'int'}, {id: '6', kind: 'text'}, result('7', '1'), result('8', '3')],
    exports: ['init', 'update', 'view'].map((role, index) => ({role, function: String(index), symbol: 'm.origin#s' + index, path: 'm.origin', span: {start: '0', end: '1'}, parameters: role === 'init' ? ['0'] : role === 'update' ? ['0', '1', '2'] : ['0', '1'], result: role === 'view' ? '8' : '7', transitive_effects: []})),
    limits: {descriptor_nodes: '4096', descriptor_work: '65536', source_bytes: '33554432', request_bytes: '18874368', response_bytes: '67108864', stack_bytes: '16777216', max_memory_bytes: '536870912', value_depth: '64', value_nodes: '262144'}};
}
export function resultFixture(manifest, request, value, userError = null) {
  const compiled = validateManifest(manifest), count = {nodes: 0};
  request.arguments.forEach((arg, index) => validateData(compiled, compiled.roles.get(request.role).parameters[index], arg, count));
  const encoded = {nodes: 0}; validateData(compiled, compiled.roles.get(request.role).result, userError === null ? {variant: 'Ok', fields: {value}} : {variant: 'Err', fields: {error: userError}}, encoded);
  const resources = Object.fromEntries(['live_handles', 'peak_handles', 'opened_handles', 'closed_handles', 'finished_writers', 'failed_writers', 'aborted_writers'].map(name => [name, '0'])); resources.events = [];
  return {schema_version: 'origin.component-result/0.1', runtime_abi: 'origin.native-runtime/2', host_abi: 'origin.component-host/1', integer_encoding: 'canonical_decimal_strings', source_schema_version: null, role: request.role, status: userError === null ? 'ok' : 'component_error', stage: 'result_encoding', value: userError === null ? value : null, user_error: userError, path: null, diagnostics: [], error: null,
    metrics: {steps: '1', value_work: '1000', peak_depth: '1', named_calls: '1', closure_calls: '0', native_callbacks: '0', elapsed_ns: '10'}, frames: {live_slot_limit: '65536', peak_slots: '3'}, io: {scoped_boundary: 'virtual_directories', policy: 'explicit_authority', authority: {attempted_operations: '0', unrecorded_limit_rejections: '0', revocations: '0', events: []}, resources, attempted_operations: '0', bytes_read: '0', bytes_written: '0', unrecorded_limit_rejections: '0', events: []},
    bridge: {admitted_nodes: String(count.nodes), materialized_nodes: String(count.nodes), encoded_nodes: String(encoded.nodes - 1), invocations: '1', input_value_work: '100'}};
}
