import {readFile, writeFile} from 'node:fs/promises';
import {validateComponentGuest} from './binary.mjs';
if (process.argv.length !== 4) throw new Error('usage: inventory.mjs WASM OUTPUT');
const bytes = new Uint8Array(await readFile(process.argv[2]));
const inventory = validateComponentGuest(bytes);
const module = await WebAssembly.compile(bytes);
const actual = WebAssembly.Module.imports(module).map(({module, name, kind}) => ({module, name, kind}));
if (JSON.stringify(actual) !== JSON.stringify(inventory.imports.map(({module, name, kind}) => ({module, name, kind})))) throw new Error('component engine/import disagreement');
await writeFile(process.argv[3], JSON.stringify(inventory, null, 2) + '\n');
