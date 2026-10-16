// One host checkpoint for two independently implemented, synchronous panes.
// Admission is pure; callbacks/panes are trusted host code, not a JS sandbox.
export function createAtomicRenderer({tableRenderer, detailsRenderer, admitView, onFatal = () => {}}) {
  for (const pane of [tableRenderer, detailsRenderer]) for (const method of ['apply', 'setPending', 'setInteractionLocked', 'freezeInputs', 'dispose']) {
    if (typeof pane?.[method] !== 'function') throw new TypeError('composed pane API: ' + method);
  }
  if (typeof admitView !== 'function' || typeof onFatal !== 'function') throw new TypeError('trusted composed callbacks required');
  const panes = [tableRenderer, detailsRenderer];
  let current = null, pending = false, locked = false, frozen = false, disposed = false, transaction = false, uncertain = false, applications = 0, restorations = 0;
  const available = () => { if (disposed || uncertain) throw new Error('composed renderer is disposed or visibly uncertain'); if (transaction) throw new Error('reentrant composed renderer mutation'); };
  const collect = operation => {
    const failures = [];
    for (let index = 0; index < panes.length; index++) { try { operation(panes[index], index); } catch (error) { failures.push(error); } }
    return failures;
  };
  const fatal = (cause, failures) => {
    uncertain = true; frozen = true;
    const freezing = collect(pane => pane.freezeInputs());
    if (freezing.length) collect(pane => pane.dispose());
    const error = new Error('Composed view restoration failed; visible state is uncertain. Open a fresh session.', {cause});
    error.restoration_errors = failures; error.freeze_errors = freezing;
    try { onFatal(error); } catch (callback) { error.fatal_callback_error = callback; }
    return error;
  };
  const admit = view => {
    const prepared = admitView(view);
    if (!prepared || typeof prepared !== 'object' || typeof prepared.then === 'function' || !Object.hasOwn(prepared, 'table') || !Object.hasOwn(prepared, 'details')) throw new TypeError('synchronous complete composed View admission required');
    return prepared;
  };
  function apply(view) {
    available();
    // Both pane profiles are checked before either pane can create/update DOM.
    const previous = current; let mutated = false;
    transaction = true;
    try {
      const prepared = admit(view); mutated = true;
      tableRenderer.apply(prepared.table, {busy: pending});
      detailsRenderer.apply(prepared.details, {busy: pending});
      tableRenderer.flushDeferredHighlight?.();
      current = prepared; applications++;
    } catch (error) {
      if (!mutated) throw error;
      if (previous === null) throw fatal(error, [new Error('no prior composed checkpoint')]);
      const failures = collect((pane, index) => pane.apply(index === 0 ? previous.table : previous.details, {busy: pending, restoring: index === 0}));
      if (failures.length) throw fatal(error, failures);
      restorations++;
      throw error;
    } finally { transaction = false; }
  }
  function flags(method, value, before, publish) {
    available(); if (typeof value !== 'boolean') throw new TypeError('composed flags must be Bool'); if (value === before) return;
    transaction = true;
    try {
      for (const pane of panes) pane[method](value);
      if (!value) tableRenderer.flushDeferredHighlight?.();
      publish(value);
    }
    catch (error) {
      const failures = collect(pane => pane[method](before));
      try { tableRenderer.discardDeferredHighlight?.(); } catch (discard) { failures.push(discard); }
      if (failures.length) throw fatal(error, failures);
      throw error;
    } finally { transaction = false; }
  }
  return {
    apply,
    // The parent controller may call this after an onCommit exception. Both
    // panes are restored again from the parent's last immutable checkpoint.
    restore(view) { available(); transaction = true;
      try {
        const prepared = admit(view);
        const failures = collect((pane, index) => pane.apply(index === 0 ? prepared.table : prepared.details, {busy: pending, restoring: index === 0}));
        if (failures.length) throw fatal(failures[0], failures);
        current = prepared; restorations++;
      } finally { transaction = false; }
    },
    setPending(value) { flags('setPending', value, pending, next => { pending = next; }); },
    setInteractionLocked(value) { flags('setInteractionLocked', value, locked, next => { locked = next; }); },
    freezeInputs() { available(); frozen = true; transaction = true;
      try { const failures = collect(pane => pane.freezeInputs()); if (failures.length) throw fatal(failures[0], failures); }
      finally { transaction = false; }
    },
    dispose() { if (disposed) return; if (transaction) throw new Error('reentrant composed renderer disposal'); disposed = true; frozen = true; pending = false; if (collect(pane => pane.dispose()).length) uncertain = true; },
    canDispatch: () => !disposed && !uncertain && !transaction && !locked && !frozen,
    snapshot: () => current,
    observations: () => ({applications: String(applications), restorations: String(restorations), has_checkpoint: current !== null, pending, locked, frozen, disposed, fatal_visible_state: uncertain}),
  };
}
