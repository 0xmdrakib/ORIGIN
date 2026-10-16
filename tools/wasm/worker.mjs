import {parentPort, workerData} from 'node:worker_threads';
import {createOneShotHost} from './host.mjs';

const {bytes, request, generation, identity, classification, clockMode, action} = workerData;
let controller, clockCalls = 0;
const clock = () => {
  clockCalls++;
  if (clockMode === 'above_safe_integer') return (1n << 53n) + BigInt(clockCalls);
  if (clockMode === 'above_signed_integer') return (1n << 63n) + BigInt(clockCalls);
  if (clockMode === 'number') return 1;
  if (clockMode === 'negative') return -1n;
  if (clockMode === 'overflow') return 1n << 64n;
  if (clockMode === 'throw') throw new Error('host clock fixture exception');
  if (clockMode === 'backwards') return clockCalls === 1 ? 100n : 99n;
  if (clockMode === 'reenter') controller.run(request);
  return process.hrtime.bigint();
};
const send = value => parentPort.postMessage({identity, generation: String(generation), ...value});
try {
  controller = await createOneShotHost({bytes, clock, generation, expectedClass: classification,
    clockKind: clockMode === 'real' ? 'node_hrtime_bigint' : 'hostile_fixture_' + clockMode,
    testCheckpoint: classification === 'instrumented' ? () => {
      send({type: 'checkpoint'});
      if (action === 'terminate_at_checkpoint') Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0);
      if (action === 'throw_at_checkpoint') throw new Error('host checkpoint fixture exception');
    } : null,
    enableProbes: action === 'lifecycle'});
  if (action === 'lifecycle') {
    const values = [];
    for (const [name, args] of [['abi', []], ['request_ptr', []], ['response_ptr', []], ['response_len', []], ['run', []], ['request_begin', [18874369]], ['request_ptr', []]]) values.push({name, args: args.map(String), result: String(controller.probe(name, ...args))});
    send({type: 'probes', values});
  }
  const observation = controller.run(request);
  if (action === 'lifecycle') {
    const values = [];
    for (const [name, args] of [['request_begin', [0]], ['run', []], ['request_ptr', []]]) values.push({name, args: args.map(String), result: String(controller.probe(name, ...args))});
    let second;
    try { controller.run(request); second = 'accepted'; } catch (error) { second = String(error.message); }
    send({type: 'probes', values, second_run: second});
  }
  send({type: 'result', observation});
} catch (error) {
  send({type: 'error', error: String(error?.message ?? error).slice(0, 1024)});
}
parentPort.close();
