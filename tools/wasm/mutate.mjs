// Explicit adversarial Engine probes; these are never compiler-built guests.
import {readFile, writeFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {resolve} from 'node:path';
import {validateGuest} from './binary.mjs';
const [input, output, recipe] = process.argv.slice(2);
if (!input || !output || !['run_unreachable_v1', 'run_memory_ceiling_then_unreachable_v1', 'foreign_clock_import_v1'].includes(recipe)) throw new Error('mutation arguments');
const original = new Uint8Array(await readFile(input)); let mutated = original.slice();
const inventory = validateGuest(original);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
let offset = 8;
const u32 = () => { let value = 0, shift = 0; for (;;) { const byte = mutated[offset++]; value += (byte & 127) * 2 ** shift; if (!(byte & 128)) return value; shift += 7; if (shift > 28) throw new Error('mutation LEB'); } };
const signed = input => { let value = BigInt(input), result = []; for (;;) { let byte = Number(value & 127n); value >>= 7n; const done = value === 0n && !(byte & 64) || value === -1n && Boolean(byte & 64); result.push(byte | (done ? 0 : 128)); if (done) return result; } };
let changed = false;
const encoded = input => { let value = input, result = []; do { const byte = value % 128; value = Math.floor(value / 128); result.push(byte | (value ? 128 : 0)); } while (value); return new Uint8Array(result); };
const concatenate = parts => { const result = new Uint8Array(parts.reduce((total, part) => total + part.length, 0)); let offset = 0; for (const part of parts) { result.set(part, offset); offset += part.length; } return result; };
const sections = [original.subarray(0, 8)];
while (offset < mutated.length) {
 const sectionStart = offset, id = mutated[offset++], length = u32(), end = offset + length;
 let replacement = null;
 if (id === 2 && recipe === 'foreign_clock_import_v1') {
   const count = u32(); if (count !== 1) throw new Error('mutation import count'); const size = u32();
   if (new TextDecoder().decode(mutated.subarray(offset, offset + size)) !== 'origin_host') throw new Error('mutation clock module');
   mutated.set(new TextEncoder().encode('denied_host'), offset); changed = true;
 }
 if (id === 10 && recipe !== 'foreign_clock_import_v1') {
   const count = u32(), exported = inventory.exports.find(item => item.name === 'origin_wasm_run');
   const bodies = [encoded(count)];
   const imported = inventory.imports.filter(item => item.kind === 'function').length;
   const target = Number(exported.index) - imported;
   for (let index = 0; index < count; index++) {
     const bodyStart = offset, size = u32(), body = offset; offset += size;
     if (index !== target) { bodies.push(original.subarray(bodyStart, offset)); continue; }
     let code = [0x00]; // zero locals
     if (recipe === 'run_memory_ceiling_then_unreachable_v1') code.push(
       0x41, ...signed(8192), 0x3f, 0, 0x6b, 0x40, 0, 0x1a,
       0x3f, 0, 0x41, ...signed(8192), 0x47, 0x04, 0x40, 0x00, 0x0b,
       0x41, 1, 0x40, 0, 0x41, 0x7f, 0x47, 0x04, 0x40, 0x00, 0x0b,
       0x10, 0, 0x1a);
     code.push(0x00);
     const finalSize = Math.max(code.length + 1, size), replacementBody = new Uint8Array(finalSize).fill(0x01);
     replacementBody.set(code); replacementBody[finalSize - 1] = 0x0b;
     bodies.push(encoded(finalSize), replacementBody); changed = true;
   }
   const payload = concatenate(bodies); replacement = concatenate([new Uint8Array([10]), encoded(payload.length), payload]);
 }
 sections.push(replacement ?? mutated.subarray(sectionStart, end));
 offset = end;
}
if (!changed) throw new Error('mutation target missing');
mutated = concatenate(sections);
await WebAssembly.compile(mutated);
if (recipe !== 'foreign_clock_import_v1') validateGuest(mutated);
else { let rejected = false; try { validateGuest(mutated); } catch { rejected = true; } if (!rejected) throw new Error('foreign import accepted'); }
await writeFile(output, mutated);
await writeFile(output + '.mutation.json', JSON.stringify({report_version: 'origin.wasm-adversarial-mutation/1', classification: 'adversarial_binary_probe', recipe, parent: {path: resolve(input), sha256: hash(original)}, mutant: {path: resolve(output), sha256: hash(mutated), bytes: String(mutated.length)}}, null, 2) + '\n');
