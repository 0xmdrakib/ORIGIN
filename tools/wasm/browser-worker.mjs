import {createOneShotHost} from './host.mjs';

let accepted = false;
self.onmessage = async event => {
  if (accepted) return;
  accepted = true;
  const {generation, specification, wasm, request} = event.data;
  const phase = (name, extra = {}) => self.postMessage({kind: 'phase', generation, phase: name, ...extra});
  let calls = 0n;
  const clock = () => {
    calls++;
    switch (specification.clock_mode ?? 'monotonic') {
      case 'above-safe-integer': return (1n << 53n) + calls;
      case 'above-signed-integer': return (1n << 63n) + calls;
      case 'wrong-number': return 123;
      case 'overflow': return 1n << 64n;
      case 'backwards': return 1000000n - calls;
      case 'monotonic': {
        // Convert the small relative clock, never a Number epoch timestamp.
        const milliseconds = performance.now();
        const whole = Math.floor(milliseconds);
        return BigInt(whole) * 1000000n + BigInt(Math.floor((milliseconds - whole) * 1000000));
      }
      default: throw new TypeError('unsupported clock mode');
    }
  };
  try {
    phase('compiling');
    const host = await createOneShotHost({bytes: wasm, generation, clock,
      clockKind: specification.clock_mode ?? 'performance_now_relative_bigint',
      expectedClass: specification.test_hooks ? 'instrumented' : 'production',
      testCheckpoint: specification.test_hooks ? () => {
        phase('checkpoint');
        if (specification.action === 'throw-at-checkpoint') throw new Error('test-only checkpoint failure');
        if (['terminate-at-checkpoint', 'wait-at-checkpoint'].includes(specification.action)) {
          // Remain in an actual imported call until the parent terminates this Worker.
          for (;;) { /* explicit instrumented fixture only */ }
        }
      } : null});
    phase('running');
    const observation = await host.run(request);
    const transfer = observation.raw instanceof Uint8Array ? [observation.raw.buffer] : [];
    self.postMessage({kind: 'result', generation, observation}, transfer);
  } catch (error) {
    self.postMessage({kind: 'result', generation, observation: {generation: String(generation), terminal: 'host_failure',
      reason: `${error.name}: ${error.message}`.slice(0, 512), phase: 'host', raw: null, memory: null,
      guest_status: null, clock: null, checkpoint: null}});
  }
};
