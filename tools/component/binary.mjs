// Component profile inventory; the script guest profile stays independent.
import {inspectWasm, MAX_MEMORY_BYTES, STACK_BYTES} from '../wasm/binary.mjs';
export {MAX_MEMORY_BYTES, STACK_BYTES, WASM_BYTES} from '../wasm/binary.mjs';
export function validateComponentGuest(bytes) {
  const inventory = inspectWasm(bytes);
  const clock = inventory.imports[0];
  if (inventory.imports.length !== 1 || clock.kind !== 'function' || clock.module !== 'origin_host' || clock.name !== 'monotonic_ns' || clock.parameters.length || JSON.stringify(clock.results) !== '["i64"]') throw new Error('component clock-only imports');
  const names = ['abi', 'request_begin', 'request_ptr', 'run', 'response_ptr', 'response_len'];
  if (inventory.exports.length !== 9 || new Set(inventory.exports.map(item => item.name)).size !== 9) throw new Error('component export inventory');
  for (const name of names) {
    const item = inventory.exports.find(item => item.name === 'origin_component_' + name);
    if (!item || item.kind !== 'function' || JSON.stringify(item.parameters) !== JSON.stringify(name === 'request_begin' ? ['i32'] : []) || JSON.stringify(item.results) !== '["i32"]') throw new Error('component export signature');
  }
  const memory = inventory.exports.find(item => item.name === 'memory');
  if (!memory || memory.kind !== 'memory' || memory.index !== '0' || inventory.memories.length !== 1 || inventory.memories[0].maximum !== String(MAX_MEMORY_BYTES / 65536) || inventory.memories[0].shared || inventory.memories[0].memory64 || inventory.start !== null) throw new Error('component memory/start boundary');
  const mutable = inventory.globals.filter(item => item.mutable);
  if (mutable.length !== 1 || mutable[0].value_type !== 'i32' || mutable[0].initial !== String(STACK_BYTES)) throw new Error('component stack ceiling');
  let dataEnd = 0;
  for (const name of ['__data_end', '__heap_base']) {
    const item = inventory.exports.find(item => item.name === name);
    if (!item || item.kind !== 'global' || item.value_type !== 'i32' || item.mutable || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(item.initial) || Number(item.initial) < STACK_BYTES) throw new Error('component static memory global');
    if (name === '__data_end') dataEnd = Number(item.initial);
    else if (Number(item.initial) < dataEnd || Number(item.initial) > Number(inventory.memories[0].minimum) * 65536) throw new Error('component static heap range');
  }
  for (const segment of inventory.data_segments) if (segment.memory !== '0' || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(segment.offset) || Number(segment.offset) < STACK_BYTES || Number(segment.offset) + Number(segment.bytes) > dataEnd) throw new Error('component stack-first data range');
  if (inventory.tables.some(item => item.element_type !== 'funcref')) throw new Error('component function table');
  return inventory;
}
