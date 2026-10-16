<script>
  // Comparison fixture only: the ORIGIN product never calls this reducer.
  import {init, update, view} from 'origin-inventory-baseline';
  export let props;
  let state = init(props).fields.value;
  let forced = null, error = '', composing = false;
  $: current = forced ?? view(props, state).fields.value;
  export function dispatch(event) {
    forced = null;
    const result = update(props, state, event);
    if (result.variant === 'Ok') { state = result.fields.value; error = ''; }
    else error = result.fields.error.fields.message;
  }
  export function showView(next) { forced = next; }
  export function getView() { return current; }
  const emit = (variant, fields = {}) => dispatch({variant, fields});
  const filter = event => { if (!composing) emit('Filter', {query: event.currentTarget.value}); };
</script>

<div class="inventory-app" data-theme={current.theme.variant}>
  <header class="app-header">
    <div class="heading"><p class="eyebrow">SVELTE COMPARISON FIXTURE</p><h1>{current.title}</h1><p class="subtitle">Same exact inventory data and bounded adjustment event.</p></div>
    <label class="field theme-field">Appearance
      <select class="select" value={current.theme.variant} on:change={event => emit('SetTheme', {theme: {variant: event.currentTarget.value, fields: {}}})}>
        <option>System</option><option>Light</option><option>Dark</option>
      </select>
    </label>
  </header>
  <section class="stats" aria-label="Inventory totals">
    <div class="stat-card"><p class="stat-label">Units in stock</p><p class="stat-value">{current.units_text}</p></div>
    <div class="stat-card"><p class="stat-label">Total inventory value</p><p class="stat-value">{current.currency} {current.total_text}</p></div>
    <div class="stat-card"><p class="stat-label">At low stock</p><p class="stat-value">{current.low_text}</p></div>
  </section>
  <section class="toolbar" aria-label="Inventory controls">
    <label class="field search-field">Find an item
      <input class="input" type="search" value={current.query} maxlength="128" placeholder="Search names — case sensitive" on:compositionstart={() => composing = true} on:compositionend={event => { composing = false; filter(event); }} on:input={filter}>
    </label>
    <label class="check-field"><input type="checkbox" checked={current.low_only} on:change={event => emit('LowOnly', {enabled: event.currentTarget.checked})}>Low stock only</label>
    <label class="field sort-field">Sort by
      <select class="select" value={current.sort.variant} on:change={event => emit('SortBy', {order: {variant: event.currentTarget.value, fields: {}}})}>
        <option value="Sku">SKU</option><option value="Stock">Stock: low first</option><option value="Value">Value: high first</option>
      </select>
    </label>
    <button class="button secondary" type="button" on:click={() => emit('Reset')}>Reset inventory</button>
  </section>
  <p class="feedback" role="status" aria-live="polite">{error || current.summary}</p>
  {#if current.rows.length}
    <!-- A focusable horizontal scroll region preserves keyboard scrolling; W3C ACT rule 0ssw9k passed example 1: https://www.w3.org/WAI/standards-guidelines/act/rules/0ssw9k/ -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="table-wrap" role="region" aria-label="Inventory table; scroll horizontally for all columns" tabindex="0">
      <table class="inventory-table">
        <caption class="table-caption">Stock and inventory value</caption>
        <thead><tr><th scope="col" aria-sort={current.sort.variant === 'Sku' ? 'ascending' : undefined}>Item</th><th scope="col">Unit price</th><th scope="col" aria-sort={current.sort.variant === 'Stock' ? 'ascending' : undefined}>Stock</th><th scope="col" aria-sort={current.sort.variant === 'Value' ? 'descending' : undefined}>Value</th><th scope="col">Actions</th></tr></thead>
        <tbody>
          {#each current.rows as row (row.key)}
            <tr class:is-selected={row.selected} class:is-low={row.low}>
              <th class="item-cell" scope="row"><button type="button" class="item-select" aria-pressed={row.selected} aria-label={'Select ' + row.title} on:click={() => emit('Select', {id: row.selected ? '0' : row.key})}>{row.title}</button><span class="sku">SKU {row.key}</span></th>
              <td class="numeric">{current.currency} {row.price_text}</td>
              <td class="numeric"><span class="stock-badge">{row.stock_text}</span>{#if row.low}<span class="low-badge">Low</span>{/if}</td>
              <td class="numeric">{current.currency} {row.value_text}</td>
              <td class="row-actions"><button class="button step-button" type="button" disabled={!row.can_decrease} aria-label={'Decrease stock for ' + row.title} on:click={() => emit('Adjust', {id: row.key, delta: '-1'})}>−</button><button class="button step-button" type="button" disabled={!row.can_increase} aria-label={'Increase stock for ' + row.title} on:click={() => emit('Adjust', {id: row.key, delta: '1'})}>+</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else}<p class="empty-state">No items match these filters.</p>{/if}
  <p class="app-footer">Comparison fixture uses exact BigInt cents. This is not a framework adoption decision.</p>
</div>
