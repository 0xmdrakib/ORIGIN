import test from 'node:test';
import assert from 'node:assert/strict';
import {startAttempt, createCaptureBarrier, captureSession} from './browser-supervisor.mjs';
import {encoder} from './codec.mjs';
import {manifestFixture, resultFixture} from './test-fixtures.mjs';
class WorkerFixture {
  constructor() { this.terminated = 0; }
  postMessage(value) { this.sent = value; }
  terminate() { this.terminated++; }
  send(value) { this.onmessage?.({data: {generation: '1', identity: 'worker-one', ...value}}); }
}
const options = workerFactory => ({generation: '1', identity: 'worker-one', manifest: manifestFixture(), wasm: new Uint8Array(), request: new Uint8Array(), role: 'init', workerFactory, timeoutMs: 100});
test('constructor and transfer failures have no fabricated final observation', async () => {
  const constructor = startAttempt(options(() => { throw new Error('constructor'); }));
  assert.equal((await constructor.result).terminal, 'host_failure'); assert.equal(constructor.cancel(), false);
  const worker = new WorkerFixture(); worker.postMessage = () => { throw new Error('transfer'); };
  const transfer = startAttempt(options(() => worker)), result = await transfer.result;
  assert.equal(result.raw, null); assert.equal(result.clock, null); assert.equal(result.final_observation, 'unavailable'); assert.equal(worker.terminated, 1);
});
test('wrong identity and stale generation are ignored; cancel is once terminal', async () => {
  const worker = new WorkerFixture(), attempt = startAttempt(options(() => worker));
  worker.send({identity: 'wrong', kind: 'result', observation: {}}); worker.send({generation: '2', kind: 'result', observation: {}});
  assert.equal(attempt.isSettled(), false); assert.equal(attempt.cancel(), true); assert.equal(attempt.cancel(), false);
  const result = await attempt.result; assert.equal(result.terminal, 'cancelled'); assert.equal(result.raw, null); assert.equal(worker.terminated, 1);
  worker.send({kind: 'result', observation: {terminal: 'completed'}}); assert.equal((await attempt.result).terminal, 'cancelled');
});
test('malformed completed Worker envelope is rejected and disposed', async () => {
  const worker = new WorkerFixture(), attempt = startAttempt(options(() => worker));
  worker.send({kind: 'result', observation: {generation: '1', terminal: 'completed', guest_status: '3', raw: new Uint8Array([123])}});
  assert.equal((await attempt.result).terminal, 'host_failure'); assert.equal(worker.terminated, 1);
});
test('parent deadline disposes a silent worker', async () => {
  const worker = new WorkerFixture(), attempt = startAttempt({...options(() => worker), timeoutMs: 1});
  const result = await attempt.result; assert.equal(result.terminal, 'timeout'); assert.equal(result.final_observation, 'unavailable'); assert.equal(worker.terminated, 1);
});
test('invalid partial backend response remains unavailable', async () => {
  const worker = new WorkerFixture(), attempt = startAttempt(options(() => worker));
  worker.send({kind: 'result', observation: {generation: '1', terminal: 'unavailable', guest_status: '3', raw: new Uint8Array([123]), reason: 'backend', clock: {calls: '2'}, memory: null}});
  const result = await attempt.result; assert.equal(result.guest_status, '3'); assert.equal(result.final_observation, 'unavailable'); assert.equal(worker.terminated, 1);
});
test('capture freezes producers synchronously and drains an owned draft before snapshot', async () => {
  const barrier = createCaptureBarrier(); let commits = 0, attempts = 0, frozen = false, captured = null, release;
  const retained = new Promise(resolve => release = resolve);
  const externalEvent = () => { if (barrier.isOpen()) { attempts++; commits++; } };
  const capturing = captureSession({barrier,
    freeze() { frozen = true; },
    async drain() { attempts += 2; await Promise.resolve(); commits++; },
    observe() { return {commits, attempts}; },
    async retain(value) { captured = value; externalEvent(); await retained; },
  });
  assert.equal(frozen, true); assert.equal(barrier.isOpen(), false); externalEvent();
  for (let n = 0; n < 6; n++) await Promise.resolve();
  assert.deepEqual(captured, {commits: 1, attempts: 2}); externalEvent(); release(); await capturing;
  assert.equal(commits, 1); assert.equal(attempts, 2); assert.equal(barrier.state(), 'captured'); assert.equal(barrier.begin(), false);
});
test('validated backend DTO preserves actual Core observations and is never success', async () => {
  const worker = new WorkerFixture(), attempt = startAttempt(options(() => worker));
  const request = {role: 'init', arguments: [{}]}, dto = resultFixture(manifestFixture(), request, {revision: '0'});
  Object.assign(dto, {status: 'backend_error', stage: 'invocation', value: null, error: {kind: 'backend_invariant', message: 'failed'}}); dto.bridge.encoded_nodes = '0';
  worker.send({kind: 'result', observation: {generation: '1', terminal: 'completed', guest_status: '3', raw: encoder.encode(JSON.stringify(dto)), reason: null, clock: {calls: '2'}, memory: null}});
  const result = await attempt.result; assert.equal(result.terminal, 'completed'); assert.equal(result.guest_status, '3'); assert.equal(result.final_observation, 'available');
});
test('validated admission backend DTO reports not_started', async () => {
  const worker = new WorkerFixture(), attempt = startAttempt(options(() => worker));
  const dto = resultFixture(manifestFixture(), {role: 'init', arguments: [{}]}, {revision: '0'});
  Object.assign(dto, {status: 'backend_error', stage: 'admission', role: null, value: null, metrics: null, frames: null, io: null, error: {kind: 'runtime_stack', message: 'failed'}, bridge: Object.fromEntries(Object.keys(dto.bridge).map(key => [key, '0']))});
  worker.send({kind: 'result', observation: {generation: '1', terminal: 'completed', guest_status: '3', raw: encoder.encode(JSON.stringify(dto)), reason: null, clock: {calls: '0'}, memory: null}});
  assert.equal((await attempt.result).final_observation, 'not_started');
});
