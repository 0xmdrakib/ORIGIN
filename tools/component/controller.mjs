// Candidate adoption is transactional: update and separately validated view
// must both complete before this parent publishes a new State checkpoint.
import {parseComponentJson, validateManifest, validateData, encodeRequest} from './codec.mjs';
import {validateComponentResult} from './host.mjs';
import {defaultPendingEventPolicy} from './pending-event-policy.mjs';
const freeze = value => { if (value && typeof value === 'object') { for (const child of Object.values(value)) freeze(child); Object.freeze(value); } return value; };
const copy = value => freeze(structuredClone(value));
export function createController({manifest, props, invoke, validateView = () => {}, onCommit = () => {}, onRestore = null, onBusy = () => {}, onError = () => {}, onNotice = () => {}, pendingEventPolicy = defaultPendingEventPolicy}) {
  if (typeof pendingEventPolicy !== 'function') throw new TypeError('pending event policy must be a trusted synchronous host function');
  const compiled = validateManifest(copy(manifest)), fixedProps = copy(props);
  validateData(compiled, compiled.manifest.models.props, fixedProps);
  let state = null, view = null, epoch = 0n, pending = false, disposed = false, active = null, queuedFilter = null, attempts = 0, commits = 0, stale = 0, fatalVisibleState = false, policyRunning = false;
  const mutatingAllowed = () => { if (policyRunning) throw new TypeError('pending event policy must not reenter controller mutations'); };
  const waiters = new Set();
  const notifyIdle = () => { if (!pending && queuedFilter === null || disposed) { for (const resolve of waiters) resolve(); waiters.clear(); } };
  const notifyError = error => { try { onError([...String(error?.message ?? error)].slice(0, 512).join('')); } catch { disposed = true; fatalVisibleState = true; } };
  const fatal = error => { fatalVisibleState = true; disposed = true; active?.cancel(); active = null; queuedFilter = null; notifyError('The visible inventory could not be restored. Open a fresh page session. ' + String(error?.message ?? error)); };
  const fail = result => {
    if (result.status === 'component_error') return result.user_error?.fields?.message ?? 'The inventory rejected this change.';
    if (result.status === 'program_error') return result.diagnostics[0].message;
    return result.error?.message ?? 'The inventory could not complete this change.';
  };
  async function role(name, arguments_, token) {
    if (disposed || token !== epoch) return null;
    if (++attempts > 256) throw new Error('This session has reached its operation limit. Open a fresh session.');
    const request = encodeRequest(compiled, name, arguments_);
    active = invoke({role: name, request, generation: String(attempts)});
    if (!active || typeof active.cancel !== 'function' || !active.result?.then) throw new Error('invalid component attempt API');
    const attempt = active, observation = await attempt.result;
    if (disposed || token !== epoch) { stale++; return null; }
    if (active === attempt) active = null;
    if (observation.terminal !== 'completed' || !(observation.raw instanceof Uint8Array) || !['0', '1', '2', '3'].includes(observation.guest_status)) throw new Error(observation.reason ?? 'The inventory worker ended without a final result.');
    const result = validateComponentResult(compiled, parseComponentJson(observation.raw), Number(observation.guest_status), name);
    if (result.status !== 'ok') throw new Error(fail(result));
    return copy(result.value);
  }
  async function transition(event = null) {
    if (disposed || pending || event !== null && state === null) return false;
    pending = true; const token = ++epoch; let renderAttempted = false, busyCompleted = false, failure = null;
    try {
      onBusy(true); busyCompleted = true;
      const candidate = await role(event === null ? 'init' : 'update', event === null ? [fixedProps] : [fixedProps, state, event], token);
      if (candidate === null) return false;
      const nextView = await role('view', [fixedProps, candidate], token);
      if (nextView === null || disposed || token !== epoch) return false;
      validateView(nextView);
      renderAttempted = true;
      onCommit(nextView, candidate);
      state = candidate; view = nextView; commits++; return true;
    } catch (error) {
      if (!disposed && token === epoch) {
        failure = error;
        if (renderAttempted || !busyCompleted) {
          if (view !== null && typeof onRestore === 'function') { try { onRestore(view, state); } catch (restoration) { fatal(restoration); } }
          else fatal(error);
        }
      }
      return false;
    } finally {
      if (token === epoch) {
        active = null; pending = false;
        if (!disposed) try { onBusy(false); } catch (error) { fatal(error); }
        if (failure !== null && !disposed) notifyError(failure);
        const queued = queuedFilter; queuedFilter = null;
        if (!disposed && queued !== null) void transition(queued);
        notifyIdle();
      }
    }
  }
  return {
    mount() { mutatingAllowed(); return transition(); },
    dispatch(event) {
      mutatingAllowed();
      if (disposed || state === null) return false;
      const owned = copy(event);
      validateData(compiled, compiled.manifest.models.event, owned);
      if (pending) {
        let accepted;
        policyRunning = true;
        try {
          accepted = pendingEventPolicy(owned);
          if (typeof accepted !== 'boolean') throw new TypeError('pending event policy must return a synchronous Bool');
        } finally { policyRunning = false; }
        // A failed policy cannot publish or replace the existing pending value.
        if (accepted) { queuedFilter = owned; return true; }
        return false;
      }
      void transition(owned); return true;
    },
    cancel() {
      mutatingAllowed();
      if (disposed || !pending) return false;
      epoch++; active?.cancel(); active = null; queuedFilter = null; pending = false;
      try { onBusy(false); onNotice('Update cancelled. The previous inventory is unchanged.'); } catch (error) { fatal(error); }
      notifyIdle(); return true;
    },
    dispose() { mutatingAllowed(); if (!disposed) { epoch++; disposed = true; active?.cancel(); active = null; queuedFilter = null; pending = false; } notifyIdle(); },
    whenIdle() { return !pending && queuedFilter === null || disposed ? Promise.resolve() : new Promise(resolve => waiters.add(resolve)); },
    snapshot: () => ({state, view}),
    observations: () => ({epoch: epoch.toString(), pending, disposed, attempts: String(attempts), commits: String(commits), stale_results_ignored: String(stale), has_checkpoint: state !== null, fatal_visible_state: fatalVisibleState}),
  };
}
