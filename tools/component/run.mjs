// Parent-owned Worker lifetime. Unknown observations remain null on hard exit.
import {Worker} from 'node:worker_threads';
import {writeFile, open} from 'node:fs/promises';
import {constants} from 'node:fs';
import {createHash, randomUUID} from 'node:crypto';
import {resolve} from 'node:path';
import {WASM_BYTES} from './binary.mjs';
import {REQUEST_BYTES, parseComponentJson} from './codec.mjs';
const options = new Map();
for (let index = 2; index < process.argv.length; index += 2) {
  const key = process.argv[index], value = process.argv[index + 1];
  if (!['--wasm', '--manifest', '--request', '--out', '--observation', '--role', '--clock-mode', '--action', '--timeout-ms'].includes(key) || value === undefined || options.has(key)) throw new Error('invalid component supervisor arguments');
  options.set(key, value);
}
for (const key of ['--wasm', '--manifest', '--request', '--out', '--observation']) if (!options.has(key)) throw new Error('missing ' + key);
const role = options.get('--role') ?? null, clockMode = options.get('--clock-mode') ?? 'real', action = options.get('--action') ?? 'run';
const timeout = Number(options.get('--timeout-ms') ?? '15000');
if (role !== null && !['init', 'update', 'view'].includes(role) || !['real', 'above_safe_integer', 'above_signed_integer', 'number', 'negative', 'overflow', 'throw', 'backwards', 'reenter'].includes(clockMode) || !['run', 'lifecycle', 'cancel_before_start'].includes(action) || !Number.isSafeInteger(timeout) || timeout < 1 || timeout > 120000) throw new Error('invalid component host mode');
const read = async (path, cap) => {
  path = resolve(path); const handle = await open(path, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0));
  try {
    const before = await handle.stat({bigint: true}); if (!before.isFile() || before.size > BigInt(cap)) throw new Error('component input capacity/type');
    const buffer = new Uint8Array(Number(before.size) + 1); let length = 0;
    while (length < buffer.length) { const {bytesRead} = await handle.read(buffer, length, buffer.length - length, null); if (!bytesRead) break; length += bytesRead; }
    const after = await handle.stat({bigint: true});
    if (length !== Number(before.size) || before.size !== after.size || before.mtimeNs !== after.mtimeNs || before.ino !== after.ino || before.dev !== after.dev) throw new Error('component input changed during bounded read');
    return {path, bytes: buffer.slice(0, length)};
  } finally { await handle.close(); }
};
const wasm = await read(options.get('--wasm'), WASM_BYTES), sidecar = await read(options.get('--manifest'), 33554432), request = await read(options.get('--request'), REQUEST_BYTES + 1);
const manifest = parseComponentJson(sidecar.bytes);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const file = value => ({path: value.path, sha256: hash(value.bytes), bytes: String(value.bytes.length)});
const identity = randomUUID(), generation = '1';
let worker, result = null, terminal = 'unavailable', reason = null, termination = 'normal', exit = null, stdout = 0, stderr = 0, finalized = false, probes = [];
try { worker = new Worker(new URL('./worker.mjs', import.meta.url), {workerData: {bytes: wasm.bytes, request: request.bytes, manifest, generation, identity, clockMode, action, role}, stdout: true, stderr: true}); }
catch (error) { finalized = true; reason = String(error.message).slice(0, 1024); termination = 'worker_constructor'; }
if (worker) {
  const terminate = cause => { if (!finalized) { finalized = true; terminal = 'unavailable'; reason = cause; termination = cause; } else if (result) termination = 'shutdown_' + cause; worker.terminate(); };
  for (const [stream, add] of [[worker.stdout, count => stdout += count], [worker.stderr, count => stderr += count]]) stream.on('data', chunk => { add(chunk.length); if (stdout + stderr > 65536) terminate('output_capacity'); });
  const timer = setTimeout(() => terminate('timeout'), timeout);
  worker.on('message', message => {
    if (message?.identity !== identity || message.generation !== generation || finalized) return;
    if (message.type === 'probes') probes.push(message);
    else if (message.type === 'result') { finalized = true; result = message.observation; terminal = result.terminal; reason = result.reason; worker.terminate(); }
    else if (message.type === 'error') { finalized = true; reason = message.error; termination = 'worker_error'; worker.terminate(); }
  });
  worker.on('error', error => { if (!finalized) { finalized = true; reason = String(error.message).slice(0, 1024); termination = 'worker_error'; } });
  if (action === 'cancel_before_start') terminate('cancelled');
  exit = await new Promise(resolveExit => worker.on('exit', resolveExit)); clearTimeout(timer);
  if (!finalized) { reason = 'worker_exit_without_terminal'; termination = 'worker_error'; }
}
let raw = null;
if (result?.raw instanceof Uint8Array) { const path = resolve(options.get('--out')); await writeFile(path, result.raw); raw = {path, sha256: hash(result.raw), bytes: String(result.raw.length)}; }
const observation = {report_version: 'origin.component-host-observation/1', generation, worker_identity: identity,
  terminal, reason, phase: result?.phase ?? 'instantiate', guest_status: result?.guest_status ?? null,
  final_observation: terminal === 'completed' ? result.final_observation : 'unavailable',
  raw_result: raw, memory: result?.memory ?? null, clock: result?.clock ?? {kind: clockMode === 'real' ? 'node_hrtime_bigint' : 'hostile_fixture_' + clockMode, calls: null, first_ns: null, last_ns: null},
  process: {timeout_ms: String(timeout), stdout_bytes: String(stdout), stderr_bytes: String(stderr), termination, worker_exit_code: exit === null ? null : String(exit)},
  wasm: file(wasm), manifest: file(sidecar), request: file(request), probes};
await writeFile(resolve(options.get('--observation')), JSON.stringify(observation, null, 2) + '\n');
console.log(JSON.stringify({terminal, guest_status: observation.guest_status, final_observation: observation.final_observation}));
