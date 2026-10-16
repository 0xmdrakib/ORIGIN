// Product renderer for the provisional typed View. No source text becomes HTML,
// JavaScript, URLs, selectors or CSS. Application decisions stay in ORIGIN.
const I64_MAX = (1n << 63n) - 1n;
const exact = (value, names, label) => { if (!value || typeof value !== 'object' || Array.isArray(value) || Object.keys(value).length !== names.length || names.some(name => !Object.hasOwn(value, name))) throw new TypeError(label + ' fields'); };
const text = (value, maximum, label) => { if (typeof value !== 'string' || [...value].length > maximum || !value.isWellFormed()) throw new TypeError(label + ' text'); };
const integer = (value, minimum, maximum, label) => { if (typeof value !== 'string' || !/^(0|[1-9][0-9]*)(?![\s\S])/.test(value) || value.length > 19 || BigInt(value) < minimum || BigInt(value) > maximum) throw new TypeError(label + ' integer'); };
const boolean = (value, label) => { if (typeof value !== 'boolean') throw new TypeError(label + ' boolean'); };
const emptyVariant = (value, choices, label) => { exact(value, ['variant', 'fields'], label); exact(value.fields, [], label); if (!choices.includes(value.variant)) throw new TypeError(label + ' variant'); };
const money = (value, label) => { if (typeof value !== 'string' || value.length > 23 || !/^(0|[1-9][0-9]*)\.[0-9]{2}(?![\s\S])/.test(value) || BigInt(value.replace('.', '')) > I64_MAX) throw new TypeError(label + ' money'); };
export function validateView(view) {
  exact(view, ['title', 'currency', 'revision', 'query', 'low_only', 'sort', 'theme', 'rows', 'shown_text', 'units_text', 'total_text', 'low_text', 'changed_key', 'summary'], 'View');
  text(view.title, 80, 'title'); text(view.currency, 3, 'currency'); if ([...view.currency].length !== 3) throw new TypeError('currency length');
  integer(view.revision, 0n, I64_MAX, 'revision'); text(view.query, 64, 'query'); boolean(view.low_only, 'low_only');
  emptyVariant(view.sort, ['Sku', 'Stock', 'Value'], 'sort'); emptyVariant(view.theme, ['System', 'Light', 'Dark'], 'theme');
  if (!Array.isArray(view.rows) || view.rows.length > 16) throw new TypeError('row capacity');
  const keys = new Set();
  for (const row of view.rows) {
    exact(row, ['key', 'title', 'price_text', 'stock_text', 'value_text', 'low', 'selected', 'can_decrease', 'can_increase'], 'RowView');
    integer(row.key, 1n, I64_MAX, 'row key'); if (keys.has(row.key)) throw new TypeError('duplicate row key'); keys.add(row.key);
    text(row.title, 128, 'row title'); money(row.price_text, 'price'); money(row.value_text, 'value'); integer(row.stock_text, 0n, 1000000n, 'stock');
    for (const name of ['low', 'selected', 'can_decrease', 'can_increase']) boolean(row[name], name);
    if (row.can_decrease !== (BigInt(row.stock_text) > 0n) || row.can_increase !== (BigInt(row.stock_text) < 1000000n)) throw new TypeError('stock control flags');
  }
  if (typeof view.shown_text !== 'string' || !/^(0|[1-9][0-9]*) of (0|[1-9][0-9]*)(?![\s\S])/.test(view.shown_text)) throw new TypeError('shown count');
  const [shown, total] = view.shown_text.split(' of ').map(BigInt);
  if (shown !== BigInt(view.rows.length) || total < shown || total > 16n) throw new TypeError('shown count bounds');
  integer(view.units_text, 0n, 16000000n, 'units'); integer(view.low_text, 0n, 16n, 'low count'); money(view.total_text, 'total');
  text(view.changed_key, 19, 'changed key'); if (view.changed_key !== '') integer(view.changed_key, 1n, I64_MAX, 'changed key'); text(view.summary, 256, 'summary');
  return view;
}

export function createRenderer(root, {onEvent, onCancel, motion = null, timers = globalThis, deferHighlights = false}) {
  if (typeof deferHighlights !== 'boolean') throw new TypeError('trusted highlight deferral must be Bool');
  const document = root.ownerDocument;
  const element = (tag, className, value = null) => { const node = document.createElement(tag); if (className) node.className = className; if (value !== null) node.textContent = value; return node; };
  const button = (label, className = 'button') => { const node = element('button', className, label); node.type = 'button'; return node; };
  root.replaceChildren(); root.className = 'inventory-app'; root.dataset.theme = 'System';
  const header = element('header', 'app-header'), eyebrow = element('p', 'eyebrow', 'ORIGIN INVENTORY'), title = element('h1', '', 'Inventory workbench');
  const subtitle = element('p', 'subtitle', 'Adjust stock, find items and review exact inventory values.');
  const heading = element('div', 'heading'); heading.append(eyebrow, title, subtitle);
  const themeLabel = element('label', 'field theme-field', 'Appearance'); const theme = element('select', 'select'); theme.id = 'appearance';
  for (const [value, label] of [['System', 'System'], ['Light', 'Light'], ['Dark', 'Dark']]) { const option = element('option', '', label); option.value = value; theme.append(option); }
  themeLabel.append(theme);
  const motionLabel = element('label', 'check-field'), motionOverride = element('input'); motionOverride.type = 'checkbox'; motionOverride.id = 'reduce-motion'; motionLabel.append(motionOverride, element('span', '', 'Reduce motion'));
  const preferences = element('div', 'display-preferences'); preferences.append(themeLabel, motionLabel); header.append(heading, preferences);
  const stats = element('section', 'stats'); stats.setAttribute('aria-label', 'Inventory totals');
  const metric = label => { const card = element('div', 'stat-card'), name = element('p', 'stat-label', label), value = element('p', 'stat-value', '—'); card.append(name, value); stats.append(card); return value; };
  const units = metric('Units in stock'), totalValue = metric('Total inventory value'), low = metric('At low stock');
  const toolbar = element('section', 'toolbar'); toolbar.setAttribute('aria-label', 'Inventory controls');
  const searchLabel = element('label', 'field search-field', 'Find an item'); const search = element('input', 'input'); search.id = 'inventory-search'; search.type = 'search'; search.maxLength = 128; search.autocomplete = 'off'; search.placeholder = 'Search names — case sensitive'; searchLabel.append(search);
  const lowLabel = element('label', 'check-field'); const lowOnly = element('input'); lowOnly.type = 'checkbox'; lowOnly.id = 'low-only'; lowLabel.append(lowOnly, element('span', '', 'Low stock only'));
  const sortLabel = element('label', 'field sort-field', 'Sort by'); const sort = element('select', 'select'); sort.id = 'inventory-sort';
  for (const [value, label] of [['Sku', 'SKU'], ['Stock', 'Stock: low first'], ['Value', 'Value: high first']]) { const option = element('option', '', label); option.value = value; sort.append(option); }
  sortLabel.append(sort); const reset = button('Reset inventory', 'button secondary'); reset.id = 'reset-inventory'; toolbar.append(searchLabel, lowLabel, sortLabel, reset);
  const feedback = element('p', 'feedback', 'Loading inventory…'); feedback.id = 'inventory-status'; feedback.setAttribute('role', 'status'); feedback.setAttribute('aria-live', 'polite'); feedback.setAttribute('aria-atomic', 'true');
  const cancel = button('Cancel update', 'button secondary'); cancel.id = 'cancel-update'; cancel.disabled = true;
  const feedbackRow = element('div', 'feedback-row'); feedbackRow.append(feedback, cancel);
  const tableWrap = element('div', 'table-wrap'); tableWrap.tabIndex = 0; tableWrap.setAttribute('role', 'region'); tableWrap.setAttribute('aria-label', 'Inventory table; scroll horizontally for all columns');
  const table = element('table', 'inventory-table'), caption = element('caption', 'table-caption', 'Stock and inventory value'), thead = element('thead'), headRow = element('tr'), tbody = element('tbody');
  const headers = new Map();
  for (const [name, label] of [['Sku', 'Item'], ['price', 'Unit price'], ['Stock', 'Stock'], ['Value', 'Value'], ['actions', 'Actions']]) { const th = element('th', '', label); th.scope = 'col'; headers.set(name, th); headRow.append(th); }
  thead.append(headRow); table.append(caption, thead, tbody); tableWrap.append(table);
  const empty = element('p', 'empty-state', 'No items match these filters.'); empty.hidden = true;
  const footer = element('p', 'app-footer', 'Changes stay in this page session. Values use exact integer cents.');
  root.append(header, stats, toolbar, feedbackRow, tableWrap, empty, footer);
  // These keys belong to the host, and never become source-derived selectors.
  const staticFocus = new Map([
    ['toolbar:search', search], ['toolbar:low-only', lowOnly], ['toolbar:sort', sort],
    ['display:theme', theme], ['display:reduce-motion', motionOverride],
    ['toolbar:reset', reset], ['action:cancel', cancel], ['region:table', tableWrap],
  ]);
  for (const [key, node] of staticFocus) node.dataset.focusKey = key;
  let focusVersion = 0n;
  const focusChanged = event => { if (event.target !== document.body && event.target !== document.documentElement) focusVersion++; };
  const pointerIntent = () => { if (pending || interactionLocked) focusVersion++; };
  document.addEventListener?.('focusin', focusChanged, true);
  document.addEventListener?.('pointerdown', pointerIntent, true);
  const rows = new Map(); let current = null, pending = true, composing = false, frozen = false, interactionLocked = false, filterTimer = null, filterDraft = null, lastSubmittedQuery = null, animation = null, deferredHighlight = null, destroyed = false, animationCount = 0, savedFocus = null;
  const captureFocus = () => { const node = document.activeElement; const key = root.contains(node) ? node?.dataset?.focusKey : null; return key ? {key, node, version: focusVersion} : null; };
  const focusTarget = key => staticFocus.get(key) ?? [...rows.values()].flatMap(row => [row.name, row.decrease, row.increase]).find(node => node.dataset.focusKey === key);
  const canFocus = node => {
    if (!node || destroyed || frozen || interactionLocked || node.disabled || !root.contains(node)) return false;
    if (typeof node.tabIndex === 'number' && node.tabIndex < 0) return false;
    for (let parent = node; parent; parent = parent.parentElement ?? parent.parentNode) {
      if (parent.hidden || parent.inert || parent.getAttribute?.('aria-hidden') === 'true') return false;
    }
    if (typeof node.getClientRects === 'function' && node.getClientRects().length === 0) return false;
    const style = document.defaultView?.getComputedStyle?.(node);
    return !style || !['hidden', 'collapse'].includes(style.visibility) && style.display !== 'none';
  };
  const restoreFocus = captured => {
    if (pending || frozen || interactionLocked || composing) return;
    const active = document.activeElement;
    const neutral = active === document.body || active === document.documentElement || active === null;
    // A newer focus or pointer intent invalidates recovery even if its element
    // has since disappeared and activeElement has returned to BODY.
    const owned = captured && captured.version === focusVersion && (neutral || active === captured.node) ? captured :
      savedFocus && savedFocus.version === focusVersion && (neutral || active === savedFocus.node) ? savedFocus : null;
    if (!owned) return;
    const target = focusTarget(owned.key);
    const rowSelect = /^(decrease|increase):/.test(owned.key) ? focusTarget('select:' + owned.key.slice(owned.key.indexOf(':') + 1)) : null;
    // A completed Cancel is disabled. Search is an intentional safe fallback;
    // this never overrides a newer editor/IME/external focus intent.
    const destination = [target, rowSelect, search, tableWrap].find(canFocus);
    if (destination && document.activeElement !== destination) destination.focus({preventScroll: true});
  };
  for (const control of [search, lowOnly, sort, theme, reset]) control.disabled = true;
  const reduced = motion ?? globalThis.matchMedia('(prefers-reduced-motion: reduce)');
  const cancelAnimation = () => { animation?.cancel(); animation = null; };
  const clearHighlight = () => { deferredHighlight = null; cancelAnimation(); };
  const reduceMotion = () => reduced.matches || motionOverride.checked;
  function flushDeferredHighlight() {
    if (destroyed || frozen || reduceMotion()) { clearHighlight(); return; }
    if (pending || interactionLocked || deferredHighlight === null) return;
    const highlight = deferredHighlight; deferredHighlight = null;
    if (highlight.revision !== current?.revision || highlight.key !== current?.changed_key) return;
    const target = rows.get(highlight.key)?.stock;
    if (target?.animate) { animation = target.animate([{opacity: 0.35}, {opacity: 1}], {duration: 160, easing: 'ease-out'}); animationCount++; }
  }
  const motionChange = () => { if (reduceMotion()) clearHighlight(); }; reduced.addEventListener?.('change', motionChange); motionOverride.addEventListener('change', motionChange);
  const emit = (variant, fields = {}) => { if (!destroyed && !frozen && !interactionLocked && (!pending || variant === 'Filter')) onEvent({variant, fields}); };
  const flushFilter = () => { timers.clearTimeout(filterTimer); filterTimer = null; if (composing) return; const query = filterDraft ?? search.value; const valid = [...query].length <= 64 && query.isWellFormed(); search.setCustomValidity(valid ? '' : 'Use at most 64 valid Unicode characters.'); if (valid) { filterDraft = query; if (query === lastSubmittedQuery || !pending && query === current?.query) return; lastSubmittedQuery = query; emit('Filter', {query}); } else feedback.textContent = 'Search is limited to 64 characters.'; };
  search.addEventListener('compositionstart', () => { if (frozen || interactionLocked) return; composing = true; filterDraft = search.value; timers.clearTimeout(filterTimer); });
  search.addEventListener('compositionupdate', () => { if (!frozen && !interactionLocked) filterDraft = search.value; });
  search.addEventListener('compositionend', () => { if (frozen || interactionLocked) return; composing = false; filterDraft = search.value; flushFilter(); });
  search.addEventListener('input', event => { if (frozen || interactionLocked) return; filterDraft = search.value; if (composing || event.isComposing) return; timers.clearTimeout(filterTimer); filterTimer = timers.setTimeout(flushFilter, 150); });
  search.addEventListener('keydown', event => { if (event.key === 'Enter' && !composing) { event.preventDefault(); flushFilter(); } });
  lowOnly.addEventListener('change', () => emit('LowOnly', {enabled: lowOnly.checked})); sort.addEventListener('change', () => emit('SortBy', {order: {variant: sort.value, fields: {}}}));
  theme.addEventListener('change', () => emit('SetTheme', {theme: {variant: theme.value, fields: {}}})); reset.addEventListener('click', () => { timers.clearTimeout(filterTimer); filterTimer = null; filterDraft = lastSubmittedQuery = null; emit('Reset'); }); cancel.addEventListener('click', () => { timers.clearTimeout(filterTimer); filterTimer = null; filterDraft = lastSubmittedQuery = null; onCancel(); });
  function rowNodes(key) {
    const tr = element('tr'), itemCell = element('th', 'item-cell'), name = button('', 'item-select'), sku = element('span', 'sku'); itemCell.scope = 'row'; name.dataset.focusKey = 'select:' + key;
    name.addEventListener('click', () => emit('Select', {id: current?.rows.find(row => row.key === key)?.selected ? '0' : key})); itemCell.append(name, sku);
    const price = element('td', 'numeric'), stockCell = element('td', 'numeric'), stock = element('span', 'stock-badge'), lowBadge = element('span', 'low-badge', 'Low'); stockCell.append(stock, lowBadge);
    const value = element('td', 'numeric'), actions = element('td', 'row-actions'), decrease = button('−', 'button step-button'), increase = button('+', 'button step-button');
    decrease.dataset.focusKey = 'decrease:' + key; increase.dataset.focusKey = 'increase:' + key;
    decrease.addEventListener('click', () => emit('Adjust', {id: key, delta: '-1'})); increase.addEventListener('click', () => emit('Adjust', {id: key, delta: '1'})); actions.append(decrease, increase);
    tr.append(itemCell, price, stockCell, value, actions); return {tr, name, sku, price, stock, lowBadge, value, decrease, increase};
  }
  function apply(view, {busy = false, error = null, notice = null, restoring = false} = {}) {
    validateView(view); if (destroyed) throw new Error('renderer disposed');
    if (restoring) deferredHighlight = null;
    const focused = captureFocus();
    if ((busy || interactionLocked) && focused) savedFocus = focused;
    const oldRevision = current?.revision; current = view; pending = busy; cancelAnimation();
    root.dataset.theme = view.theme.variant; root.setAttribute('aria-busy', String(busy)); title.textContent = view.title;
    units.textContent = view.units_text; totalValue.textContent = view.currency + ' ' + view.total_text; low.textContent = view.low_text;
    if (!composing && (filterDraft === null || filterDraft === view.query)) { if (search.value !== view.query) search.value = view.query; filterDraft = null; lastSubmittedQuery = null; }
    lowOnly.checked = view.low_only; sort.value = view.sort.variant; theme.value = view.theme.variant;
    search.disabled = frozen || interactionLocked; for (const control of [lowOnly, sort, theme, reset]) control.disabled = busy || frozen || interactionLocked; cancel.disabled = !busy || frozen || interactionLocked; motionOverride.disabled = frozen || interactionLocked;
    feedback.textContent = error ?? notice ?? (busy ? 'Updating inventory…' : view.summary); feedback.classList.toggle('is-error', error !== null);
    const keep = new Set(view.rows.map(row => row.key));
    for (const [key, nodes] of rows) if (!keep.has(key)) { nodes.tr.remove(); rows.delete(key); }
    for (let index = 0; index < view.rows.length; index++) {
      const row = view.rows[index]; let nodes = rows.get(row.key); if (!nodes) { nodes = rowNodes(row.key); rows.set(row.key, nodes); }
      nodes.name.textContent = row.title; nodes.name.setAttribute('aria-pressed', String(row.selected)); nodes.name.setAttribute('aria-label', 'Select ' + row.title);
      nodes.sku.textContent = 'SKU ' + row.key; nodes.price.textContent = view.currency + ' ' + row.price_text; nodes.stock.textContent = row.stock_text; nodes.value.textContent = view.currency + ' ' + row.value_text;
      nodes.lowBadge.hidden = !row.low; nodes.tr.classList.toggle('is-selected', row.selected); nodes.tr.classList.toggle('is-low', row.low);
      nodes.decrease.disabled = busy || frozen || interactionLocked || !row.can_decrease; nodes.increase.disabled = busy || frozen || interactionLocked || !row.can_increase; nodes.name.disabled = busy || frozen || interactionLocked;
      nodes.decrease.setAttribute('aria-label', 'Decrease stock for ' + row.title); nodes.increase.setAttribute('aria-label', 'Increase stock for ' + row.title);
      if (tbody.children[index] !== nodes.tr) tbody.insertBefore(nodes.tr, tbody.children[index] ?? null);
    }
    for (const [name, th] of headers) { th.removeAttribute('aria-sort'); if (name === view.sort.variant) th.setAttribute('aria-sort', name === 'Value' ? 'descending' : 'ascending'); }
    empty.hidden = view.rows.length !== 0; tableWrap.hidden = view.rows.length === 0;
    restoreFocus(focused);
    if (!busy && !interactionLocked) savedFocus = null;
    if (restoring || frozen || reduceMotion()) deferredHighlight = null;
    else if (oldRevision !== undefined && oldRevision !== view.revision) deferredHighlight = view.changed_key === '' ? null : {revision: view.revision, key: view.changed_key};
    // A composed parent explicitly flushes only after both pane mutations and
    // flag changes succeed. Standalone callers retain immediate idle effects.
    if (!deferHighlights) flushDeferredHighlight();
  }
  const freezeInputs = () => { frozen = true; savedFocus = null; clearHighlight(); for (const control of [search, lowOnly, sort, theme, reset, cancel, motionOverride]) control.disabled = true; for (const row of rows.values()) for (const control of [row.name, row.decrease, row.increase]) control.disabled = true; };
  return {apply, flushDeferredHighlight, discardDeferredHighlight: clearHighlight, setPending(busy) { if (current) { if (pending !== busy) apply(current, {busy}); } else { pending = busy; cancel.disabled = !busy || frozen; } }, announce(message) { text(message, 512, 'announcement'); feedback.textContent = message; }, clearDraft() { timers.clearTimeout(filterTimer); filterTimer = null; filterDraft = lastSubmittedQuery = null; if (current && !composing) search.value = current.query; }, freezeInputs,
    setInteractionLocked(value) { interactionLocked = Boolean(value); if (destroyed) return; cancelAnimation(); if (current) apply(current, {busy: pending}); else for (const control of [search, lowOnly, sort, theme, reset, cancel, motionOverride]) control.disabled = true; },
    takeOwnedFilter() { timers.clearTimeout(filterTimer); filterTimer = null; if (composing) throw new Error('Finish composing search text before saving.'); const query = filterDraft; if (query === null || (!pending && query === current?.query)) return null; if ([...query].length > 64 || !query.isWellFormed()) throw new Error('Correct the search text before saving.'); lastSubmittedQuery = query; return {variant: 'Filter', fields: {query}}; },
    dispose() { destroyed = true; freezeInputs(); timers.clearTimeout(filterTimer); cancelAnimation(); reduced.removeEventListener?.('change', motionChange); document.removeEventListener?.('focusin', focusChanged, true); document.removeEventListener?.('pointerdown', pointerIntent, true); },
    observations() { return {view_revision: current?.revision ?? null, pending, composing, frozen, filter_draft: filterDraft, rendered_rows: String(rows.size), animation_starts: String(animationCount), system_reduced_motion: Boolean(reduced.matches), override_reduced_motion: motionOverride.checked, reduced_motion: Boolean(reduceMotion()), preview_uses_text_content: true}; }};
}
