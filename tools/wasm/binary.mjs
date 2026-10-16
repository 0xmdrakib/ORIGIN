// Browser-safe structural inventory. WebAssembly.compile independently validates
// code/sections; this parser additionally closes the target's host surface.
const decoder = new TextDecoder('utf-8', {fatal: true});
const VALUES = new Map([[0x7f, 'i32'], [0x7e, 'i64'], [0x7d, 'f32'], [0x7c, 'f64'], [0x7b, 'v128'], [0x70, 'funcref'], [0x6f, 'externref']]);
const KINDS = ['function', 'table', 'memory', 'global'];
const NAMES = ['custom', 'type', 'import', 'function', 'table', 'memory', 'global', 'export', 'start', 'element', 'code', 'data', 'data_count'];
export const WASM_BYTES = 128 * 1048576;
export const STACK_BYTES = 16777216;
export const MAX_MEMORY_BYTES = 536870912;

class Reader {
  constructor(bytes) { this.bytes = bytes; this.offset = 0; }
  byte() { if (this.offset >= this.bytes.length) throw new Error('truncated Wasm'); return this.bytes[this.offset++]; }
  take(count) { if (!Number.isSafeInteger(count) || count < 0 || count > this.bytes.length - this.offset) throw new Error('Wasm range'); const value = this.bytes.subarray(this.offset, this.offset + count); this.offset += count; return value; }
  u32() { let value = 0; for (let index = 0; index < 5; index++) { const byte = this.byte(); if (index === 4 && (byte & 0xf0)) throw new Error('Wasm u32 overflow'); value += (byte & 0x7f) * 2 ** (index * 7); if (!(byte & 0x80)) return value; } throw new Error('Wasm u32 continuation'); }
  signed(bits) { let value = 0n, shift = 0n, last = 0; for (let index = 0; index < Math.ceil(bits / 7); index++) { last = this.byte(); value |= BigInt(last & 0x7f) << shift; shift += 7n; if (!(last & 0x80)) { if (last & 0x40) value -= 1n << shift; const narrowed = BigInt.asIntN(bits, value); if (narrowed !== value) throw new Error('Wasm signed overflow'); return value.toString(); } } throw new Error('Wasm signed continuation'); }
  text() { const length = this.u32(); if (length > 4096) throw new Error('Wasm name capacity'); return decoder.decode(this.take(length)); }
  vector(read, maximum = 1048576) { const count = this.u32(); if (count > maximum) throw new Error('Wasm vector capacity'); return Array.from({length: count}, () => read(this)); }
  done() { if (this.offset !== this.bytes.length) throw new Error('Wasm section trailing bytes'); }
}
function value(reader) { const name = VALUES.get(reader.byte()); if (!name) throw new Error('unsupported Wasm value type'); return name; }
function limits(reader, memory = false) { const flags = reader.u32(); if (flags > 1) throw new Error('shared/memory64/extended limits unsupported'); return {minimum: String(reader.u32()), maximum: flags ? String(reader.u32()) : null, ...(memory ? {shared: false, memory64: false} : {})}; }
function table(reader) { return {element_type: value(reader), ...limits(reader)}; }
function global(reader) { const value_type = value(reader), mutability = reader.byte(); if (mutability > 1) throw new Error('Wasm global mutability'); const opcode = reader.byte(); let initial; if (opcode === 0x41 && value_type === 'i32') initial = reader.signed(32); else if (opcode === 0x42 && value_type === 'i64') initial = reader.signed(64); else throw new Error('unsupported Wasm global initializer'); if (reader.byte() !== 0x0b) throw new Error('Wasm global initializer end'); return {value_type, mutable: Boolean(mutability), initial}; }

export function inspectWasm(bytes) {
  if (!(bytes instanceof Uint8Array) || bytes.length > WASM_BYTES) throw new Error('Wasm binary capacity/type');
  const reader = new Reader(bytes);
  if ([...reader.take(8)].join(',') !== '0,97,115,109,1,0,0,0') throw new Error('Wasm magic/version');
  const types = [], imports = [], functionTypes = [], tables = [], memories = [], globals = [], exports = [], sections = [], data_segments = [];
  const seen = new Set(); let start = null, codeCount = null;
  while (reader.offset < bytes.length) {
    if (sections.length >= 64) throw new Error('Wasm section capacity');
    const id = reader.byte(), length = reader.u32(), section = new Reader(reader.take(length));
    if (id >= NAMES.length || (id && seen.has(id))) throw new Error('Wasm section identity');
    if (id) seen.add(id);
    const description = {id: String(id), name: NAMES[id], bytes: String(length)};
    switch (id) {
      case 0: description.custom_name = section.text(); section.offset = section.bytes.length; break;
      case 1: types.push(...section.vector(r => { if (r.byte() !== 0x60) throw new Error('Wasm function type'); return {parameters: r.vector(value, 64), results: r.vector(value, 16)}; }, 65536)); break;
      case 2: imports.push(...section.vector(r => { const module = r.text(), name = r.text(), kind = KINDS[r.byte()]; if (!kind) throw new Error('Wasm import kind'); if (kind === 'function') return {module, name, kind, type_index: String(r.u32())}; if (kind === 'table') return {module, name, kind, table: table(r)}; if (kind === 'memory') return {module, name, kind, memory: limits(r, true)}; const value_type = value(r), mutable = r.byte(); if (mutable > 1) throw new Error('Wasm import global mutability'); return {module, name, kind, value_type, mutable: Boolean(mutable)}; }, 16)); break;
      case 3: for (const type of section.vector(r => String(r.u32()))) functionTypes.push(type); break;
      case 4: tables.push(...section.vector(table, 16)); break;
      case 5: memories.push(...section.vector(r => limits(r, true), 4)); break;
      case 6: globals.push(...section.vector(global, 64)); break;
      case 7: exports.push(...section.vector(r => { const name = r.text(), kind = KINDS[r.byte()]; if (!kind) throw new Error('Wasm export kind'); return {name, kind, index: String(r.u32())}; }, 32)); break;
      case 8: start = String(section.u32()); break;
      case 10: codeCount = section.u32(); if (codeCount > 1048576) throw new Error('Wasm code count'); section.offset = section.bytes.length; break;
      case 11: for (const segment of section.vector(r => { const flag = r.u32(); if (flag > 2) throw new Error('unsupported Wasm data segment'); let memory = null, offset = null; if (flag !== 1) { memory = flag === 2 ? String(r.u32()) : '0'; if (r.byte() !== 0x41) throw new Error('Wasm data offset'); offset = r.signed(32); if (r.byte() !== 0x0b) throw new Error('Wasm data offset end'); } const length = r.u32(); r.take(length); return {memory, offset, bytes: String(length)}; }, 65536)) data_segments.push(segment); break;
      default: section.offset = section.bytes.length;
    }
    section.done(); sections.push(description);
  }
  if (codeCount !== functionTypes.length) throw new Error('Wasm function/code correspondence');
  const importedFunctions = imports.filter(item => item.kind === 'function').map(item => item.type_index);
  const allFunctions = [...importedFunctions, ...functionTypes];
  const signature = index => { const signature = types[Number(index)]; if (!signature) throw new Error('Wasm type index'); return signature; };
  for (const item of imports) if (item.kind === 'function') Object.assign(item, signature(item.type_index));
  for (const item of exports) {
    if (item.kind === 'function') { const index = allFunctions[Number(item.index)]; if (index === undefined) throw new Error('Wasm function export index'); Object.assign(item, signature(index)); }
    if (item.kind === 'global') { const record = globals[Number(item.index)]; if (!record) throw new Error('Wasm global export index'); Object.assign(item, record); }
  }
  return {format: 'wasm32', byte_length: String(bytes.length), types, imports, exports, memories, tables, globals, start, sections, data_segments, defined_functions: String(functionTypes.length)};
}

export function validateGuest(bytes, instrumented = false) {
  const inventory = inspectWasm(bytes);
  const imports = [{module: 'origin_host', name: 'monotonic_ns', parameters: [], results: ['i64']}];
  if (instrumented) imports.push({module: 'origin_test', name: 'checkpoint', parameters: [], results: []});
  if (inventory.imports.length !== imports.length || imports.some(expected => !inventory.imports.some(actual => actual.kind === 'function' && actual.module === expected.module && actual.name === expected.name && JSON.stringify(actual.parameters) === JSON.stringify(expected.parameters) && JSON.stringify(actual.results) === JSON.stringify(expected.results)))) throw new Error('unexpected Wasm host import/type');
  const functions = new Map(['abi', 'request_begin', 'request_ptr', 'run', 'response_ptr', 'response_len'].map(name => ['origin_wasm_' + name, {parameters: name === 'request_begin' ? ['i32'] : [], results: ['i32']}]));
  if (inventory.exports.length !== 9 || new Set(inventory.exports.map(item => item.name)).size !== 9) throw new Error('unexpected Wasm export inventory');
  for (const [name, expected] of functions) { const actual = inventory.exports.find(item => item.name === name); if (!actual || actual.kind !== 'function' || JSON.stringify(actual.parameters) !== JSON.stringify(expected.parameters) || JSON.stringify(actual.results) !== JSON.stringify(expected.results)) throw new Error('unexpected Wasm export/type: ' + name); }
  const memoryExport = inventory.exports.find(item => item.name === 'memory');
  if (!memoryExport || memoryExport.kind !== 'memory' || memoryExport.index !== '0' || inventory.memories.length !== 1 || inventory.memories[0].maximum !== String(MAX_MEMORY_BYTES / 65536) || inventory.memories[0].shared || inventory.memories[0].memory64 || inventory.start !== null) throw new Error('Wasm memory/start boundary');
  const mutable = inventory.globals.filter(item => item.mutable), stack = mutable[0];
  if (mutable.length !== 1 || stack.value_type !== 'i32' || stack.initial !== String(STACK_BYTES)) throw new Error('Wasm linked stack ceiling');
  let dataEnd = 0;
  for (const name of ['__data_end', '__heap_base']) { const item = inventory.exports.find(item => item.name === name); if (!item || item.kind !== 'global' || item.value_type !== 'i32' || item.mutable || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(item.initial) || Number(item.initial) < STACK_BYTES) throw new Error('Wasm static memory global'); if (name === '__data_end') dataEnd = Number(item.initial); else if (Number(item.initial) < dataEnd || Number(item.initial) > Number(inventory.memories[0].minimum) * 65536) throw new Error('Wasm heap/static range'); }
  for (const segment of inventory.data_segments) if (segment.memory !== '0' || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(segment.offset) || Number(segment.offset) < STACK_BYTES || Number(segment.offset) + Number(segment.bytes) > dataEnd) throw new Error('Wasm stack-first data range');
  if (inventory.tables.some(item => item.element_type !== 'funcref')) throw new Error('Wasm internal function table');
  return inventory;
}
