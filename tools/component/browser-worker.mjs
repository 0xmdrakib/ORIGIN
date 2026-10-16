import {createComponentHost} from './host.mjs';
let accepted = false;
self.onmessage = async event => {
  if (accepted) return; accepted = true;
  const {generation, identity, manifest, wasm, request, role, clockMode} = event.data;
  let host, calls = 0;
  const send = value => self.postMessage({generation, identity, ...value});
  const clock = () => {
    calls++;
    if (clockMode === 'above_safe_integer') return (1n << 53n) + BigInt(calls);
    if (clockMode === 'above_signed_integer') return (1n << 63n) + BigInt(calls);
    if (clockMode === 'number') return 1;
    if (clockMode === 'overflow') return 1n << 64n;
    if (clockMode === 'backwards') return calls === 1 ? 100n : 99n;
    if (clockMode === 'reenter') host.run(request);
    if (clockMode !== 'real') throw new Error('unknown component clock fixture');
    const now = performance.now(), whole = Math.floor(now);
    if (!Number.isFinite(now) || now < 0 || !Number.isSafeInteger(whole)) throw new Error('browser clock range');
    // Preserve the browser's actual coarsening; do not invent timer precision.
    return BigInt(whole) * 1000000n + BigInt(Math.floor((now - whole) * 1000000));
  };
  try {
    send({kind: 'phase', phase: 'instantiate'});
    host = await createComponentHost({bytes: wasm, manifest, clock, generation, clockKind: clockMode === 'real' ? 'browser_performance_now_coarsened_bigint' : 'hostile_fixture_' + clockMode});
    send({kind: 'phase', phase: 'run'});
    const observation = host.run(request, role);
    self.postMessage({generation, identity, kind: 'result', observation}, observation.raw ? [observation.raw.buffer] : []);
  } catch (error) { send({kind: 'error', error: [...String(error?.message ?? error)].slice(0, 512).join('')}); }
  self.close();
};
