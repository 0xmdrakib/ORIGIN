// Parent owns identity, deadline and disposal. A late Worker never commits state.
import {uint, RESPONSE_BYTES, parseComponentJson, validateManifest} from './codec.mjs';
import {validateComponentResult} from './host.mjs';
export function createCaptureBarrier() {
  let state = 'open';
  return {isOpen: () => state === 'open', state: () => state, begin() { if (state !== 'open') return false; state = 'finalizing'; return true; }, complete() { if (state !== 'finalizing') throw new Error('capture lifecycle'); state = 'captured'; }, fail() { state = 'failed'; }};
}
export async function captureSession({barrier, freeze, drain, observe, retain}) {
  if (!barrier.begin()) throw new Error('session capture is already terminal');
  try { freeze(); await drain(); const observation = observe(); await retain(observation); barrier.complete(); return observation; }
  catch (error) { barrier.fail(); throw error; }
}
export function startAttempt({generation, identity, manifest, wasm, request, role, timeoutMs = 15000, clockMode = 'real', onPhase = () => {}, workerFactory = () => new Worker(new URL('./browser-worker.mjs', import.meta.url), {type: 'module'})}) {
  if (uint(generation) === 0n || typeof identity !== 'string' || !identity || !Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > 60000 || !['init', 'update', 'view'].includes(role)) throw new Error('component attempt configuration');
  let worker, settled = false, phase = 'starting', timer, finish;
  const base = {generation, worker_identity: identity, guest_status: null, clock: null, memory: null, raw: null, final_observation: 'unavailable'};
  const result = new Promise(resolve => {
    finish = observation => {
      if (settled) return false;
      settled = true; clearTimeout(timer);
      if (worker) { worker.onmessage = worker.onerror = worker.onmessageerror = null; try { worker.terminate(); } catch {} }
      resolve({...base, phase, ...observation}); return true;
    };
    try { worker = workerFactory(); }
    catch (error) { finish({terminal: 'host_failure', reason: String(error.message).slice(0, 512)}); return; }
    worker.onmessage = event => {
      const message = event.data;
      if (settled || message?.generation !== generation || message.identity !== identity) return;
      if (message.kind === 'phase' && ['instantiate', 'run'].includes(message.phase)) { phase = message.phase; try { onPhase(phase); } catch (error) { finish({terminal: 'host_failure', reason: String(error.message).slice(0, 512)}); } }
      else if (message.kind === 'result') {
        const value = message.observation, status = value?.guest_status, terminal = value?.terminal;
        const raw = value?.raw;
        if (!value || value.generation !== generation || !['completed', 'unavailable', 'rejected'].includes(terminal) || status !== null && !['0', '1', '2', '3'].includes(status) || raw !== null && (!(raw instanceof Uint8Array) || raw.length > RESPONSE_BYTES) || terminal === 'completed' && (!['0', '1', '2', '3'].includes(status) || !(raw instanceof Uint8Array)) || terminal === 'rejected' && (status !== null || raw !== null)) {
          finish({terminal: 'host_failure', reason: 'invalid component Worker result'}); return;
        }
        let finalObservation = 'unavailable';
        if (terminal === 'completed') {
          try { const decoded = validateComponentResult(validateManifest(manifest), parseComponentJson(raw), Number(status), role); finalObservation = decoded.metrics === null ? 'not_started' : 'available'; }
          catch { finish({terminal: 'host_failure', reason: 'invalid component Worker DTO'}); return; }
        }
        finish({...value, worker_identity: identity, final_observation: finalObservation});
      } else if (message.kind === 'error') finish({terminal: 'host_failure', reason: String(message.error).slice(0, 512)});
    };
    worker.onerror = event => { event.preventDefault?.(); finish({terminal: 'host_failure', reason: String(event.message).slice(0, 512)}); };
    worker.onmessageerror = () => finish({terminal: 'host_failure', reason: 'component Worker message decoding failed'});
    timer = setTimeout(() => finish({terminal: 'timeout', reason: 'component parent deadline exceeded'}), timeoutMs);
    try { worker.postMessage({generation, identity, manifest, wasm, request, role, clockMode}, [wasm.buffer, request.buffer]); }
    catch (error) { finish({terminal: 'host_failure', reason: String(error.message).slice(0, 512)}); }
  });
  return {result, cancel: () => finish({terminal: 'cancelled', reason: 'cancelled by parent'}), isSettled: () => settled};
}
