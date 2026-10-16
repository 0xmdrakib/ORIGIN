// Actual supervisor, controlled Worker transport; no DOM, network or Wasm run.
import assert from 'node:assert/strict';
import {startAttempt} from './browser-supervisor.mjs';

const originalWorker = globalThis.Worker;
const attempts = [];
class WorkerStub {
  static instances = [];
  static constructorError = null;
  static postError = null;
  constructor(url, options) {
    if (WorkerStub.constructorError) throw WorkerStub.constructorError;
    assert.equal(options.type, 'module');
    assert.ok(String(url).endsWith('/browser-worker.mjs'));
    this.terminations = 0;
    WorkerStub.instances.push(this);
  }
  postMessage(message, transfers) {
    this.message = message;
    this.transfers = transfers;
    if (WorkerStub.postError) throw WorkerStub.postError;
  }
  terminate() { this.terminations++; }
  receive(data) { this.onmessage?.({data}); }
}
globalThis.Worker = WorkerStub;

function start(generation = 1, overrides = {}) {
  const attempt = startAttempt({generation, specification: {timeout_ms: 1000, action: 'run'},
    wasm: new Uint8Array([0, 97, 115, 109]), request: new Uint8Array([123, 125]), ...overrides});
  attempts.push(attempt);
  return {attempt, worker: WorkerStub.instances.at(-1)};
}
function result(generation, overrides = {}) {
  return {generation: String(generation), terminal: 'completed', reason: null, phase: 'done',
    guest_status: '0', raw: new Uint8Array([123, 125]), memory: null, ...overrides};
}
function send(worker, generation, observation) { worker.receive({kind: 'result', generation, observation}); }
function disposed(worker) {
  assert.equal(worker.terminations, 1);
  assert.equal(worker.onmessage, null);
  assert.equal(worker.onerror, null);
  assert.equal(worker.onmessageerror, null);
}
const tests = [];
const check = (name, work) => tests.push([name, work]);

check('closed completed status envelope rejects null, unknown, and numeric status', async () => {
  for (const guest_status of [null, 'bad', 0]) {
    const {attempt, worker} = start();
    send(worker, 1, result(1, {guest_status}));
    const observed = await attempt.result;
    assert.equal(observed.terminal, 'host_failure');
    assert.equal(observed.final_observation, 'unavailable');
    assert.equal(observed.raw, null);
    assert.equal(attempt.isSettled(), true);
    disposed(worker);
  }
});

check('actual completed statuses distinguish execution from rejected configuration', async () => {
  for (const [guest_status, expected] of [['0', 'available'], ['1', 'available'], ['2', 'not_started']]) {
    const {attempt, worker} = start();
    const observation = result(1, {guest_status});
    send(worker, 1, observation);
    const observed = await attempt.result;
    assert.equal(observed.terminal, 'completed');
    assert.equal(observed.final_observation, expected);
    assert.strictEqual(observed.raw, observation.raw);
    disposed(worker);
  }
});

check('transport error keeps forensic bytes without claiming final execution', async () => {
  const {attempt, worker} = start();
  const observation = result(1, {terminal: 'unavailable', guest_status: '3', reason: 'guest_transport_error'});
  send(worker, 1, observation);
  const observed = await attempt.result;
  assert.equal(observed.final_observation, 'unavailable');
  assert.equal(observed.guest_status, '3');
  assert.strictEqual(observed.raw, observation.raw);
  disposed(worker);
});

check('cancelled and previous-generation callbacks cannot publish into a later attempt', async () => {
  const phases = [];
  const old = start(41, {onPhase: phase => phases.push(phase)});
  const delayed = old.worker.onmessage;
  old.worker.receive({kind: 'phase', generation: 41, phase: 'running'});
  assert.equal(old.attempt.cancel(), true);
  const cancelled = await old.attempt.result;
  assert.equal(cancelled.terminal, 'cancelled');
  assert.equal(cancelled.final_observation, 'unavailable');
  disposed(old.worker);
  const fresh = start(42);
  delayed({data: {kind: 'result', generation: 41, observation: result(41)}});
  delayed({data: {kind: 'phase', generation: 41, phase: 'checkpoint'}});
  delayed({data: {kind: 'result', generation: 42, observation: result(42)}});
  fresh.worker.receive({kind: 'result', generation: 41, observation: result(41)});
  assert.equal(fresh.attempt.isSettled(), false);
  send(fresh.worker, 42, result(42));
  assert.equal((await fresh.attempt.result).final_observation, 'available');
  assert.strictEqual(await old.attempt.result, cancelled);
  assert.equal(old.attempt.cancel(), false);
  assert.deepEqual(phases, ['running']);
  disposed(fresh.worker);
});

check('parent deadline terminates a silent Worker and ignores an already queued result', async () => {
  const {attempt, worker} = start(1, {specification: {timeout_ms: 50, action: 'run'}});
  const delayed = worker.onmessage;
  const observed = await attempt.result;
  assert.equal(observed.terminal, 'timeout');
  assert.equal(observed.final_observation, 'unavailable');
  assert.equal(observed.raw, null);
  assert.equal(attempt.isSettled(), true);
  disposed(worker);
  delayed({data: {kind: 'result', generation: 1, observation: result(1)}});
  assert.strictEqual(await attempt.result, observed);
  assert.equal(worker.terminations, 1);
});

check('malformed raw type and mismatched nested generation reject', async () => {
  for (const override of [{raw: []}, {raw: new ArrayBuffer(2)}, {generation: '2'}]) {
    const {attempt, worker} = start();
    send(worker, 1, result(1, override));
    const observed = await attempt.result;
    assert.equal(observed.terminal, 'host_failure');
    assert.equal(observed.final_observation, 'unavailable');
    assert.equal(observed.raw, null);
    disposed(worker);
  }
});

check('checkpoint termination is owned by the parent and has no fabricated response', async () => {
  const {attempt, worker} = start(1, {specification: {timeout_ms: 1000, action: 'terminate-at-checkpoint'}});
  worker.receive({kind: 'phase', generation: 1, phase: 'checkpoint'});
  const observed = await attempt.result;
  assert.equal(observed.terminal, 'terminated');
  assert.equal(observed.checkpoint_observed, true);
  assert.equal(observed.raw, null);
  assert.equal(observed.final_observation, 'unavailable');
  disposed(worker);
});

check('synchronous transfer failure resolves unavailable and disposes immediately', async () => {
  WorkerStub.postError = new DOMException('invalid transfer list', 'DataCloneError');
  try {
    const {attempt, worker} = start();
    const observed = await attempt.result;
    assert.equal(observed.terminal, 'host_failure');
    assert.equal(observed.final_observation, 'unavailable');
    assert.equal(observed.raw, null);
    assert.equal(attempt.isSettled(), true);
    disposed(worker);
  } finally { WorkerStub.postError = null; }
});

check('constructor failure resolves unavailable without starting a Worker', async () => {
  WorkerStub.constructorError = new Error('Worker startup denied');
  const before = WorkerStub.instances.length;
  try {
    const {attempt} = start();
    const observed = await attempt.result;
    assert.equal(observed.terminal, 'host_failure');
    assert.equal(observed.final_observation, 'unavailable');
    assert.equal(attempt.isSettled(), true);
    assert.equal(WorkerStub.instances.length, before);
  } finally { WorkerStub.constructorError = null; }
});

check('real Worker catch preserves the actual compilation failure through the supervisor', async () => {
  const originalSelf = globalThis.self;
  const messages = [];
  globalThis.self = {postMessage: message => messages.push(message)};
  const {attempt, worker} = start(73);
  try {
    // The real worker/host modules inspect an invalid header before compiling
    // or executing a guest. Only the browser message surface is replaced.
    await import('./browser-worker.mjs?supervisor-catch-regression');
    await globalThis.self.onmessage({data: {generation: 73,
      specification: {test_hooks: false, clock_mode: 'monotonic', action: 'run'},
      wasm: new Uint8Array([0]), request: new Uint8Array([123, 125])}});
    const caught = messages.find(message => message.kind === 'result');
    assert.ok(caught, 'real Worker did not publish its caught failure');
    assert.equal(caught.observation.terminal, 'host_failure');
    assert.equal(caught.observation.guest_status, null);
    assert.equal(caught.observation.raw, null);
    assert.equal(typeof caught.observation.reason, 'string');
    assert.ok(caught.observation.reason.length > 0);
    worker.receive(caught);
    const observed = await attempt.result;
    assert.equal(observed.terminal, 'host_failure');
    assert.equal(observed.final_observation, 'unavailable');
    assert.equal(observed.reason, caught.observation.reason);
    assert.notEqual(observed.reason, 'invalid Worker result envelope');
    disposed(worker);
  } finally {
    if (originalSelf === undefined) delete globalThis.self;
    else globalThis.self = originalSelf;
  }
});

try {
  for (const [name, work] of tests) {
    await work();
    console.log('PASS ' + name);
  }
  console.log(`browser supervisor: ${tests.length} lifecycle tests passed`);
} finally {
  for (const attempt of attempts) attempt.cancel();
  if (originalWorker === undefined) delete globalThis.Worker;
  else globalThis.Worker = originalWorker;
}
