// Parent-owned deadline, bounded stdio and once-terminal Worker identity.
import {Worker} from 'node:worker_threads';
import {writeFile, open} from 'node:fs/promises';
import {constants} from 'node:fs';
import {createHash, randomUUID} from 'node:crypto';
import {resolve} from 'node:path';
import {WASM_BYTES} from './binary.mjs';
import {REQUEST_BYTES} from './host.mjs';

const options = new Map();
for (let index = 2; index < process.argv.length; index += 2) {
  const key = process.argv[index], value = process.argv[index + 1];
  if (!['--wasm', '--request', '--out', '--observation', '--classification', '--clock-mode', '--action', '--timeout-ms'].includes(key) || value === undefined || options.has(key)) throw new Error('invalid supervisor arguments');
  options.set(key, value);
}
for (const key of ['--wasm', '--request', '--out', '--observation']) if (!options.has(key)) throw new Error('missing ' + key);
const classification = options.get('--classification') ?? 'production';
const clockMode = options.get('--clock-mode') ?? 'real', action = options.get('--action') ?? 'run';
const timeout = Number(options.get('--timeout-ms') ?? '15000');
if (!['production', 'instrumented'].includes(classification) || !['real', 'above_safe_integer', 'above_signed_integer', 'number', 'negative', 'overflow', 'throw', 'backwards', 'reenter'].includes(clockMode) || !['run', 'lifecycle', 'terminate_at_checkpoint', 'throw_at_checkpoint'].includes(action) || !Number.isSafeInteger(timeout) || timeout < 1 || timeout > 120000 || action.endsWith('checkpoint') && classification !== 'instrumented') throw new Error('invalid host mode');
const read = async (path, cap) => { path = resolve(path); const handle = await open(path, constants.O_RDONLY | (constants.O_NONBLOCK ?? 0)); try { const info = await handle.stat(); if (!info.isFile() || info.size > cap) throw new Error('host input capacity/type'); const buffer = new Uint8Array(cap + 1); let length = 0; while (length < buffer.length) { const {bytesRead} = await handle.read(buffer, length, buffer.length - length, null); if (!bytesRead) break; length += bytesRead; } if (length > cap) throw new Error('host input grew beyond capacity'); return {path, bytes: buffer.slice(0, length)}; } finally { await handle.close(); } };
const wasm = await read(options.get('--wasm'), WASM_BYTES), request = await read(options.get('--request'), REQUEST_BYTES + 1);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const file = value => ({path: value.path, sha256: hash(value.bytes), bytes: String(value.bytes.length)});
const identity = randomUUID(), generation = 1;
let stdout = 0, stderr = 0, terminal = null, reason = null, result = null, termination = 'normal', checkpoint = 0, probes = [], timedOut = false, finalized = false;
let worker, exit = null;
try { worker = new Worker(new URL('./worker.mjs', import.meta.url), {workerData: {bytes: wasm.bytes, request: request.bytes, generation, identity, classification, clockMode, action}, stdout: true, stderr: true}); }
catch (error) { finalized = true; terminal = 'unavailable'; reason = String(error.message).slice(0, 1024); termination = 'worker_error'; }
if (worker) {
const terminate = cause => { if (!finalized) { finalized = true; termination = cause; terminal = 'unavailable'; reason = cause; } else if (result) termination = 'shutdown_' + cause; worker.terminate(); };
for (const [stream, add] of [[worker.stdout, count => stdout += count], [worker.stderr, count => stderr += count]]) stream.on('data', chunk => { add(chunk.length); if (stdout + stderr > 65536) terminate('output_capacity'); });
const timer = setTimeout(() => { timedOut = true; terminate('timeout'); }, timeout);
worker.on('message', message => {
  if (message.identity !== identity || message.generation !== String(generation) || finalized) return;
  if (message.type === 'checkpoint') { checkpoint++; if (action === 'terminate_at_checkpoint') terminate('checkpoint'); }
  else if (message.type === 'probes') probes.push(message);
  else if (message.type === 'result') { finalized = true; result = message.observation; terminal = result.terminal; reason = result.reason; }
  else if (message.type === 'error') { finalized = true; terminal = 'unavailable'; reason = message.error; termination = 'worker_error'; }
});
worker.on('error', error => { if (!finalized) { finalized = true; terminal = 'unavailable'; reason = String(error.message).slice(0, 1024); termination = 'worker_error'; } });
exit = await new Promise(resolveExit => worker.on('exit', resolveExit)); clearTimeout(timer);
if (!finalized) { terminal = 'unavailable'; reason = 'worker_exit_without_terminal'; termination = 'worker_error'; }
}
let raw = null;
if (result?.raw) { const path = resolve(options.get('--out')); await writeFile(path, result.raw); raw = {path, sha256: hash(result.raw), bytes: String(result.raw.length)}; }
const observation = {report_version: 'origin.wasm-host-observation/1', generation: String(generation), worker_identity: identity, classification,
  terminal, reason, phase: result?.phase ?? (checkpoint ? 'run' : 'instantiate'), guest_status: result?.guest_status ?? null,
  raw_result: raw, memory: result?.memory ?? null,
  clock: result?.clock ?? {kind: clockMode === 'real' ? 'node_hrtime_bigint' : 'hostile_fixture_' + clockMode, calls: null, first_ns: null, last_ns: null},
  checkpoint: result?.checkpoint ?? {observed: checkpoint > 0, calls: String(checkpoint)},
  process: {timeout_ms: String(timeout), stdout_bytes: String(stdout), stderr_bytes: String(stderr), termination, worker_exit_code: exit === null ? null : String(exit)},
  wasm: file(wasm), request: file(request), probes};
await writeFile(resolve(options.get('--observation')), JSON.stringify(observation, null, 2) + '\n');
console.log(JSON.stringify({terminal, guest_status: observation.guest_status, termination, timed_out: timedOut}));
