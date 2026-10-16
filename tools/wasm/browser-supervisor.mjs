// The parent owns terminal state. A discarded Worker cannot publish a later result.
export function startAttempt({generation, specification, wasm, request, onPhase = () => {}}) {
  if (!Number.isSafeInteger(generation) || generation < 1) throw new TypeError('invalid generation');
  let worker;
  try {
    worker = new Worker(new URL('./browser-worker.mjs', import.meta.url), {type: 'module'});
  } catch (error) {
    return {result: Promise.resolve({generation: String(generation), phase: 'starting', terminal: 'host_failure',
      reason: String(error.message).slice(0, 1024), raw: null, guest_status: null, clock: null, checkpoint: null,
      final_observation: 'unavailable', memory: null}), cancel: () => false, isSettled: () => true};
  }
  let settled = false;
  let phase = 'starting';
  let timer;
  let finish;
  const result = new Promise(resolve => {
    finish = observation => {
      if (settled) return false;
      settled = true;
      clearTimeout(timer);
      worker.onmessage = worker.onerror = worker.onmessageerror = null;
      try { worker.terminate(); } catch { /* disposal failure cannot publish a second result */ }
      resolve({generation: String(generation), phase, guest_status: null, clock: null, checkpoint: null, ...observation});
      return true;
    };
    worker.onmessage = event => {
      const message = event.data;
      if (settled || !message || message.generation !== generation) return;
      if (message.kind === 'phase' && typeof message.phase === 'string') {
        phase = message.phase;
        onPhase(phase);
        if (phase === 'checkpoint' && specification.action === 'terminate-at-checkpoint') {
          finish({terminal: 'terminated', reason: 'parent terminated at observed checkpoint', raw: null,
            final_observation: 'unavailable', checkpoint_observed: true, memory: message.memory ?? null});
        }
      } else if (message.kind === 'result') {
        const observation = message.observation;
        const guestStatus = observation?.guest_status;
        const terminal = observation?.terminal;
        const validStatus = guestStatus === null || ['0', '1', '2', '3'].includes(guestStatus);
        const validTerminal = ['completed', 'unavailable', 'rejected', 'host_failure'].includes(terminal);
        const validRaw = observation?.raw === null ||
          (observation?.raw instanceof Uint8Array && observation.raw.length <= 64 * 1048576);
        const coherent = terminal === 'completed' ?
          ['0', '1', '2'].includes(guestStatus) && observation?.raw instanceof Uint8Array :
          terminal === 'rejected' || terminal === 'host_failure' ? guestStatus === null && observation?.raw === null : true;
        if (!observation || observation.generation !== String(generation) ||
            !validStatus || !validTerminal || !validRaw || !coherent) {
          finish({terminal: 'host_failure', reason: 'invalid Worker result envelope', raw: null,
            final_observation: 'unavailable', memory: null});
          return;
        }
        const finalObservation = observation.terminal === 'completed' ?
          (['0', '1'].includes(guestStatus) ? 'available' : 'not_started') : 'unavailable';
        finish({...observation, final_observation: finalObservation});
      }
    };
    worker.onerror = event => {
      event.preventDefault();
      finish({terminal: 'host_failure', reason: String(event.message).slice(0, 512), raw: null,
        final_observation: 'unavailable', memory: null});
    };
    worker.onmessageerror = () => finish({terminal: 'host_failure', reason: 'Worker message could not be decoded',
      raw: null, final_observation: 'unavailable', memory: null});
    timer = setTimeout(() => finish({terminal: 'timeout', reason: 'parent deadline exceeded', raw: null,
      final_observation: 'unavailable', memory: null}), specification.timeout_ms ?? 15000);
    try {
      worker.postMessage({generation, specification, wasm, request}, [wasm.buffer, request.buffer]);
    } catch (error) {
      finish({terminal: 'host_failure', reason: String(error.message).slice(0, 1024), raw: null,
        final_observation: 'unavailable', memory: null});
    }
  });
  return {result, cancel: () => finish({terminal: 'cancelled', reason: 'cancelled by parent', raw: null,
    final_observation: 'unavailable', checkpoint_observed: phase === 'checkpoint', memory: null}), isSettled: () => settled};
}
