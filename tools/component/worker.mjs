import {parentPort, workerData} from 'node:worker_threads';
import {createComponentHost} from './host.mjs';
const {bytes, request, manifest, generation, identity, clockMode, action, role} = workerData;
let host, calls = 0;
const clock = () => {
  calls++;
  if (clockMode === 'above_safe_integer') return (1n << 53n) + BigInt(calls);
  if (clockMode === 'above_signed_integer') return (1n << 63n) + BigInt(calls);
  if (clockMode === 'number') return 1;
  if (clockMode === 'negative') return -1n;
  if (clockMode === 'overflow') return 1n << 64n;
  if (clockMode === 'throw') throw new Error('component hostile clock exception');
  if (clockMode === 'backwards') return calls === 1 ? 100n : 99n;
  if (clockMode === 'reenter') host.run(request);
  return process.hrtime.bigint();
};
const send = value => parentPort.postMessage({identity, generation, ...value});
try {
  host = await createComponentHost({bytes, manifest, clock, generation, clockKind: clockMode === 'real' ? 'node_hrtime_bigint' : 'hostile_fixture_' + clockMode, enableProbes: action === 'lifecycle'});
  const probe = sequence => sequence.map(([name, args]) => ({name, arguments: args.map(String), result: String(host.probe(name, ...args))}));
  if (action === 'lifecycle') send({type: 'probes', phase: 'before', values: probe([['abi', []], ['request_ptr', []], ['response_ptr', []], ['response_len', []], ['run', []], ['request_begin', [18874369]], ['request_ptr', []]])});
  const observation = host.run(request, role);
  if (action === 'lifecycle') {
    let second;
    try { host.run(request, role); second = 'accepted'; } catch (error) { second = String(error.message); }
    send({type: 'probes', phase: 'after', values: probe([['request_begin', [0]], ['run', []], ['request_ptr', []]]), second_run: second});
  }
  send({type: 'result', observation});
} catch (error) { send({type: 'error', error: [...String(error?.message ?? error)].slice(0, 512).join('')}); }
parentPort.close();
