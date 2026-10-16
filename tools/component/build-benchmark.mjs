// Compile the genuine Svelte template from the separately pinned local install.
import {readFile, writeFile, mkdir, readdir, realpath} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {createHash} from 'node:crypto';
import {resolve, dirname, relative, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {performance} from 'node:perf_hooks';
const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
if (process.argv.length !== 5) throw new Error('usage: build-benchmark.mjs DEPENDENCIES OUTPUT SOURCE_DIGEST');
const dependencies = await realpath(resolve(process.argv[2])), output = resolve(process.argv[3]), sourceDigest = process.argv[4];
const inside = path => { const name = relative(root, path); return name && !name.startsWith('..') && !name.includes(':'); };
if (!inside(dependencies) || !inside(output) || !/^[0-9a-f]{64}(?![\s\S])/.test(sourceDigest)) throw new Error('benchmark workspace/digest');
await mkdir(output, {recursive: false});
const hash = data => createHash('sha256').update(data).digest('hex');
const record = async path => { path = await realpath(path); const bytes = await readFile(path); return {path, sha256: hash(bytes), bytes: String(bytes.length)}; };
async function inventory(folder) { const result = []; for (const item of (await readdir(folder, {withFileTypes: true})).sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0)) { if (item.name === '.bin') continue; const path = join(folder, item.name); if (item.isSymbolicLink()) throw new Error('dependency symlink unsupported outside unused .bin shims'); if (item.isDirectory()) result.push(...await inventory(path)); else if (item.isFile()) result.push(await record(path)); } return result; }
const files = await inventory(join(dependencies, 'node_modules'));
const preparation = JSON.parse(await readFile(join(dependencies, 'preparation.json'), 'utf8'));
const prepared = new Map((preparation.installed_files ?? []).map(item => [item.path, item.sha256]));
if (preparation.report_version !== 'origin.component-dependency-preparation/1' || preparation.status !== 'passed' || prepared.size !== files.length || files.some(item => prepared.get(item.path) !== item.sha256)) throw new Error('complete pinned dependency preparation is required before comparison build');
for (const name of ['package.json', 'package-lock.json']) if (!Buffer.from(await readFile(join(root, 'tools/component/dependencies', name))).equals(await readFile(join(dependencies, name)))) throw new Error('comparison configuration differs from source pins');
const require = createRequire(join(dependencies, 'package.json'));
const {compile} = require('svelte/compiler'), esbuild = require('esbuild');
const versions = {svelte: require('svelte/package.json').version, esbuild: require('esbuild/package.json').version};
if (versions.svelte !== '5.57.2' || versions.esbuild !== '0.28.2') throw new Error('unexpected pinned comparison versions');
const source = join(root, 'experiments/component/Inventory.svelte'), baseline = join(root, 'tools/component/baseline.mjs');
const sources = await Promise.all([source, baseline, fileURLToPath(import.meta.url), join(root, 'tools/component/benchmark-main.mjs'), join(root, 'tools/component/benchmark.html'), join(root, 'tools/component/renderer.mjs'), join(root, 'tools/component/inventory.css')].map(record));
const started = performance.now();
const compiled = compile(await readFile(source, 'utf8'), {filename: source, generate: 'client', dev: false, css: 'external'});
if (compiled.warnings.length) { await writeFile(join(output, 'warnings.json'), JSON.stringify(compiled.warnings, null, 2)); throw new Error('Svelte compiler warnings; retained warnings.json'); }
const generated = join(output, 'Inventory.compiled.mjs'); await writeFile(generated, compiled.js.code);
const wrapper = join(output, 'entry.mjs');
await writeFile(wrapper, `import {mount,tick,unmount} from 'svelte';\nimport Inventory from './Inventory.compiled.mjs';\nexport async function createSvelte(root,props){const component=mount(Inventory,{target:root,props:{props}});await tick();return{dispatch:async event=>{component.dispatch(event);await tick();},showView:async view=>{component.showView(view);await tick();},getView:()=>component.getView(),dispose:()=>unmount(component)};}\n`);
const target = join(output, 'svelte.mjs');
const built = await esbuild.build({entryPoints: [wrapper], outfile: target, absWorkingDir: root, bundle: true, format: 'esm', platform: 'browser', target: 'es2022', minify: true, sourcemap: false, metafile: true, logLevel: 'silent', nodePaths: [join(dependencies, 'node_modules')], plugins: [{name: 'closed-inventory-baseline', setup(build) { build.onResolve({filter: /^origin-inventory-baseline$/}, () => ({path: baseline})); }}]});
const wall = performance.now() - started;
const metadata = join(output, 'metafile.json'); await writeFile(metadata, JSON.stringify(built.metafile, null, 2) + '\n');
const after = await inventory(join(dependencies, 'node_modules'));
if (JSON.stringify(files) !== JSON.stringify(after) || JSON.stringify(sources) !== JSON.stringify(await Promise.all(sources.map(item => record(item.path))))) throw new Error('benchmark input changed during build');
const receipt = {receipt_version: 'origin.component-benchmark-build/1', source_manifest_sha256: sourceDigest,
  scope: 'Pinned Svelte client compiler and esbuild bundler comparison fixture; same exact inventory reducer; no adoption or universal ranking.',
  versions, node: {...await record(process.execPath), version: process.version}, sources,
  dependencies: {package: await record(join(dependencies, 'package.json')), lock: await record(join(dependencies, 'package-lock.json')), preparation: await record(join(dependencies, 'preparation.json')), files, inventory_scope: 'All installed regular package files; unused node_modules/.bin CLI shims excluded.'},
  compiler_options: {generate: 'client', dev: false, css: 'external'}, bundler_options: {bundle: true, format: 'esm', platform: 'browser', target: 'es2022', minify: true, sourcemap: false},
  generated: {compiled: await record(generated), entry: await record(wrapper), metafile: await record(metadata)},
  assets: {'svelte.mjs': await record(target)}, build_wall_ms: wall,
  bundler_execution: 'esbuild JavaScript API; installed platform binary retained in dependency inventory; no separate child-process memory claim'};
await writeFile(join(output, 'receipt.json'), JSON.stringify(receipt, null, 2) + '\n');
console.log(JSON.stringify({receipt: join(output, 'receipt.json'), versions, bytes: receipt.assets['svelte.mjs'].bytes}));
