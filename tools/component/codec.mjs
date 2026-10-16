// Pure data boundary shared by browser and Node. It never executes a sidecar.
export const REQUEST_BYTES = 18874368, RESPONSE_BYTES = 67108864;
export const U64 = (1n << 64n) - 1n;
export const ROLES = ['init', 'update', 'view'];
export const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', {fatal: true});
export const exact = (value, names, label) => { if (!value || typeof value !== 'object' || Array.isArray(value) || Object.keys(value).length !== names.length || names.some(name => !Object.hasOwn(value, name))) throw new Error(label + ' fields'); };
export const uint = value => { if (typeof value !== 'string' || value.length > 20 || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(value) || BigInt(value) > U64) throw new Error('noncanonical unsigned integer'); return BigInt(value); };
export const sint = value => { if (typeof value !== 'string' || value.length > 20 || !/^(0|-?[1-9][0-9]*)(?![\s\S])/.test(value) || BigInt(value) < -(1n << 63n) || BigInt(value) >= (1n << 63n)) throw new Error('noncanonical signed Int64'); return BigInt(value); };
export const text = (value, maximum = 1048576) => { if (typeof value !== 'string' || !value.isWellFormed() || encoder.encode(value).length > maximum) throw new Error('bounded Unicode text'); return value; };
const list = (value, maximum) => { if (!Array.isArray(value) || value.length > maximum) throw new Error('array capacity'); return value; };
export function parseComponentJson(raw, cap = RESPONSE_BYTES) {
  if (!(raw instanceof Uint8Array) || raw.length > cap) throw new Error('component JSON byte capacity');
  const source = decoder.decode(raw); let position = 0, nodes = 0;
  const whitespace = () => { while (position < source.length && ' \n\r\t'.includes(source[position])) position++; };
  function string() {
    const start = position++; let escaped = false;
    while (position < source.length) {
      const character = source[position++];
      if (!escaped && character === '"') { const value = JSON.parse(source.slice(start, position)); if (!value.isWellFormed()) throw new Error('invalid Unicode surrogate'); return value; }
      if (!escaped && character === '\\') escaped = true; else escaped = false;
    }
    throw new Error('unterminated JSON string');
  }
  function read(depth = 0) {
    if (depth > 196 || ++nodes > 262144 * 3 + 256) throw new Error('component JSON depth/node capacity');
    whitespace(); const character = source[position];
    if (character === '"') return string();
    if (character === '{') {
      position++; const result = Object.create(null); whitespace(); if (source[position] === '}') { position++; return result; }
      while (true) { whitespace(); if (source[position] !== '"') throw new Error('JSON object key'); const key = string(); if (Object.hasOwn(result, key)) throw new Error('duplicate JSON field'); whitespace(); if (source[position++] !== ':') throw new Error('JSON object separator'); result[key] = read(depth + 1); whitespace(); const end = source[position++]; if (end === '}') return result; if (end !== ',') throw new Error('JSON object delimiter'); }
    }
    if (character === '[') {
      position++; const result = []; whitespace(); if (source[position] === ']') { position++; return result; }
      while (true) { if (result.length >= 262144) throw new Error('JSON array capacity'); result.push(read(depth + 1)); whitespace(); const end = source[position++]; if (end === ']') return result; if (end !== ',') throw new Error('JSON array delimiter'); }
    }
    for (const [literal, value] of [['null', null], ['true', true], ['false', false]]) if (source.startsWith(literal, position)) { position += literal.length; return value; }
    throw new Error('JSON numbers/executable data are forbidden');
  }
  const value = read(); whitespace(); if (position !== source.length) throw new Error('JSON trailing bytes'); return value;
}
const LIMITS = {descriptor_nodes: '4096', descriptor_work: '65536', source_bytes: '33554432', request_bytes: '18874368', response_bytes: '67108864', stack_bytes: '16777216', max_memory_bytes: '536870912', value_depth: '64', value_nodes: '262144'};
export function validateManifest(manifest) {
  exact(manifest, ['schema_version', 'host_abi', 'runtime_abi', 'context', 'entry', 'sources', 'models', 'types', 'exports', 'limits'], 'component manifest');
  if (manifest.schema_version !== 'origin.component-manifest/0.1' || manifest.host_abi !== 'origin.component-host/1' || manifest.runtime_abi !== 'origin.native-runtime/2' || manifest.context !== 'project') throw new Error('component manifest identity');
  exact(manifest.limits, Object.keys(LIMITS), 'manifest limits'); for (const [key, value] of Object.entries(LIMITS)) if (manifest.limits[key] !== value) throw new Error('manifest limits');
  text(manifest.entry, 4096); const sources = new Map(); let sourceBytes = 0;
  for (const source of list(manifest.sources, 64)) { exact(source, ['path', 'text', 'read_only'], 'source'); text(source.path, 4096); text(source.text, 33554432); if (sources.has(source.path) || typeof source.read_only !== 'boolean' || source.read_only !== source.path.startsWith('std:')) throw new Error('source identity'); sourceBytes += encoder.encode(source.text).length; sources.set(source.path, source); }
  if (!sources.has(manifest.entry) || sourceBytes > 33554432) throw new Error('source graph capacity/entry');
  exact(manifest.models, ['props', 'state', 'event', 'view', 'error'], 'component models');
  const types = new Map(); let work = 0;
  const fields = values => { const names = new Set(); for (const field of list(values, 4096)) { exact(field, ['name', 'type_id'], 'descriptor field'); text(field.name, 256); if (!field.name || names.has(field.name)) throw new Error('descriptor field identity'); names.add(field.name); uint(field.type_id); work++; } };
  for (const type of list(manifest.types, 4096)) {
    uint(type.id); if (types.has(type.id) || type.id !== String(types.size)) throw new Error('descriptor identity/order'); types.set(type.id, type); work++;
    if (['int', 'bool', 'text', 'unit'].includes(type.kind)) exact(type, ['id', 'kind'], 'primitive');
    else if (type.kind === 'list') { exact(type, ['id', 'kind', 'element'], 'list'); uint(type.element); }
    else if (['record', 'enum'].includes(type.kind)) {
      exact(type, ['id', 'kind', 'declaration', 'arguments', 'runtime_name', type.kind === 'record' ? 'fields' : 'variants'], 'nominal'); uint(type.declaration); text(type.runtime_name, 8192); if (!type.runtime_name) throw new Error('nominal runtime name'); list(type.arguments, 4096).forEach(uint);
      if (type.kind === 'record') fields(type.fields);
      else { const names = new Set(); for (const variant of list(type.variants, 4096)) { exact(variant, ['name', 'fields'], 'variant'); text(variant.name, 256); if (!variant.name || names.has(variant.name)) throw new Error('variant identity'); names.add(variant.name); fields(variant.fields); work++; } }
    } else throw new Error('nontransportable descriptor');
  }
  if (work > 65536 || !types.size) throw new Error('descriptor work capacity');
  const get = id => { uint(id); const result = types.get(id); if (!result) throw new Error('descriptor reference'); return result; };
  for (const type of types.values()) { if (type.kind === 'list') get(type.element); if (type.arguments) type.arguments.forEach(get); for (const field of type.fields ?? []) get(field.type_id); for (const variant of type.variants ?? []) for (const field of variant.fields) get(field.type_id); }
  for (const name of ['props', 'state', 'view']) if (get(manifest.models[name]).kind !== 'record') throw new Error('component record model');
  for (const name of ['event', 'error']) if (get(manifest.models[name]).kind !== 'enum') throw new Error('component enum model');
  const roles = new Map(), functions = new Set();
  for (const exported of list(manifest.exports, 3)) {
    exact(exported, ['role', 'function', 'symbol', 'path', 'span', 'parameters', 'result', 'transitive_effects'], 'export');
    if (!ROLES.includes(exported.role) || roles.has(exported.role) || functions.has(exported.function)) throw new Error('fixed role identity'); roles.set(exported.role, exported); functions.add(exported.function); uint(exported.function); text(exported.symbol, 8192); text(exported.path, 4096);
    exact(exported.span, ['start', 'end'], 'export span'); if (uint(exported.span.end) < uint(exported.span.start) || exported.path !== manifest.entry || uint(exported.span.end) > BigInt(encoder.encode(sources.get(exported.path).text).length)) throw new Error('export source span');
    list(exported.transitive_effects, 0); list(exported.parameters, 3).forEach(get); get(exported.result);
    const expected = [manifest.models.props, ...(exported.role === 'init' ? [] : [manifest.models.state]), ...(exported.role === 'update' ? [manifest.models.event] : [])];
    if (JSON.stringify(exported.parameters) !== JSON.stringify(expected)) throw new Error('fixed role signature');
    const result = get(exported.result), value = exported.role === 'view' ? manifest.models.view : manifest.models.state;
    if (result.kind !== 'enum' || result.runtime_name !== 'std:result#Result' || JSON.stringify(result.arguments) !== JSON.stringify([value, manifest.models.error]) || result.variants.length !== 2) throw new Error('canonical outer Result identity');
    for (const [name, field, id] of [['Ok', 'value', value], ['Err', 'error', manifest.models.error]]) { const variant = result.variants.find(item => item.name === name); if (!variant || variant.fields.length !== 1 || variant.fields[0].name !== field || variant.fields[0].type_id !== id) throw new Error('canonical Result variants'); }
  }
  if (roles.size !== 3) throw new Error('three fixed component roles required');
  return {manifest, types, roles};
}
export function validateData(compiled, id, data, counter = {nodes: 0}, depth = 0) {
  const type = compiled.types.get(id); if (!type || depth > 64 || ++counter.nodes > 262144 || depth >= 64 && ['list', 'record', 'enum'].includes(type.kind)) throw new Error('typed data depth/node capacity');
  let weight = 32;
  const fields = (schema, value) => { exact(value, schema.map(field => field.name), 'typed nominal data'); for (const field of schema) weight += encoder.encode(field.name).length + validateData(compiled, field.type_id, value[field.name], counter, depth + 1); };
  if (type.kind === 'int') sint(data);
  else if (type.kind === 'bool') { if (typeof data !== 'boolean') throw new Error('typed Bool'); }
  else if (type.kind === 'unit') { if (data !== null) throw new Error('typed Unit'); }
  else if (type.kind === 'text') { text(data); weight += encoder.encode(data).length; }
  else if (type.kind === 'list') for (const value of list(data, 65536)) weight += validateData(compiled, type.element, value, counter, depth + 1);
  else if (type.kind === 'record') { weight += encoder.encode(type.runtime_name).length; fields(type.fields, data); }
  else { exact(data, ['variant', 'fields'], 'typed enum'); const variant = type.variants.find(item => item.name === data.variant); if (!variant) throw new Error('typed enum variant'); weight += encoder.encode(type.runtime_name).length + encoder.encode(variant.name).length; fields(variant.fields, data.fields); }
  if (weight > 4194304) throw new Error('typed value logical weight capacity'); return weight;
}
export function validateRequest(compiled, request) {
  exact(request, ['schema_version', 'role', 'arguments'], 'component invocation');
  const exported = compiled.roles.get(request.role);
  if (request.schema_version !== 'origin.component-invoke/0.1' || !exported || !Array.isArray(request.arguments) || request.arguments.length !== exported.parameters.length) throw new Error('fixed role invocation');
  const count = {nodes: 0}; request.arguments.forEach((data, index) => validateData(compiled, exported.parameters[index], data, count));
  return request;
}
export function encodeRequest(compiled, role, arguments_) {
  const request = validateRequest(compiled, {schema_version: 'origin.component-invoke/0.1', role, arguments: arguments_});
  const bytes = encoder.encode(JSON.stringify(request)); if (bytes.length > REQUEST_BYTES) throw new Error('component request byte capacity'); return bytes;
}
export function canonicalStringify(value) {
  const canonical = data => Array.isArray(data) ? data.map(canonical) : data && typeof data === 'object' ? Object.fromEntries(Object.keys(data).sort().map(key => [key, canonical(data[key])])) : data;
  return JSON.stringify(canonical(value));
}
