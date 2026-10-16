// Independent hand-written browser domain baseline. The ORIGIN UI never calls
// these functions; conformance/benchmark clients compare their actual results.
const MAX = (1n << 63n) - 1n;
const ok = value => ({variant: 'Ok', fields: {value}});
const error = (field, message) => ({variant: 'Err', fields: {error: {variant: 'Invalid', fields: {field, message}}}});
const empty = variant => ({variant, fields: {}});
const copy = value => structuredClone(value);
const number = value => { if (typeof value !== 'string' || value.length > 20 || !/^(0|-?[1-9][0-9]*)(?![\s\S])/.test(value) || BigInt(value) < -(1n << 63n) || BigInt(value) > MAX) throw new TypeError('baseline typed Int'); return BigInt(value); };
const length = value => [...value].length;
function validProps(props) {
  if (!props.title || length(props.title) > 80 || length(props.currency) !== 3 || !props.items.length || props.items.length > 16) return false;
  const ids = new Set();
  for (const item of props.items) {
    if (number(item.id) <= 0n || ids.has(item.id) || !item.title || length(item.title) > 128 || number(item.price_cents) < 0n || number(item.price_cents) > 1000000000n || number(item.initial_stock) < 0n || number(item.initial_stock) > 1000000n || number(item.low_threshold) < 0n || number(item.low_threshold) > 1000000n) return false;
    ids.add(item.id);
  }
  return true;
}
function validState(props, state) {
  return number(state.revision) >= 0n && state.stocks.length === props.items.length && length(state.query) <= 64 && state.stocks.every(value => number(value) >= 0n && number(value) <= 1000000n) && [state.selected_id, state.changed_id].every(id => id === '0' || props.items.some(item => item.id === id));
}
export function init(props) {
  if (!validProps(props)) return error('props', 'Use 1–16 unique items with bounded prices and stock.');
  return ok({revision: '0', stocks: props.items.map(item => item.initial_stock), query: '', low_only: false, sort: empty('Sku'), theme: empty('System'), selected_id: '0', changed_id: '0'});
}
export function update(props, state, event) {
  if (!validProps(props)) return error('props', 'Inventory properties are invalid.');
  if (!validState(props, state)) return error('state', 'Inventory state is invalid.');
  if (number(state.revision) === MAX) return error('revision', 'The session revision is exhausted.');
  let next = copy(state); next.changed_id = '0'; const fields = event.fields;
  switch (event.variant) {
    case 'Adjust': {
      const delta = number(fields.delta); if (delta !== -1n && delta !== 1n) return error('delta', 'Change stock by exactly one unit.');
      const index = props.items.findIndex(item => item.id === fields.id); if (index === -1) return error('id', 'That item is not in this inventory.');
      const stock = number(next.stocks[index]) + delta; if (stock < 0n || stock > 1000000n) return error('stock', 'Stock must stay between zero and one million.');
      next.stocks[index] = stock.toString(); next.changed_id = fields.id; break;
    }
    case 'Filter': if (length(fields.query) > 64) return error('query', 'Search is limited to 64 characters.'); next.query = fields.query; break;
    case 'LowOnly': next.low_only = fields.enabled; break;
    case 'SortBy': next.sort = copy(fields.order); break;
    case 'Select': if (fields.id !== '0' && !props.items.some(item => item.id === fields.id)) return error('id', 'That item is not in this inventory.'); next.selected_id = fields.id; break;
    case 'SetTheme': next.theme = copy(fields.theme); break;
    case 'Reset': next = init(props).fields.value; break;
    default: throw new TypeError('baseline typed Event');
  }
  next.revision = (number(state.revision) + 1n).toString(); return ok(next);
}
const money = cents => (cents / 100n).toString() + '.' + (cents % 100n).toString().padStart(2, '0');
export function view(props, state) {
  if (!validProps(props)) return error('props', 'Inventory properties are invalid.');
  if (!validState(props, state)) return error('state', 'Inventory state is invalid.');
  let units = 0n, total = 0n, low = 0n;
  const items = props.items.map((item, index) => {
    const stock = number(state.stocks[index]), value = number(item.price_cents) * stock, isLow = stock <= number(item.low_threshold);
    units += stock; total += value; if (isLow) low++;
    return {item, index, stock, value, low: isLow, key: state.sort.variant === 'Sku' ? number(item.id) : state.sort.variant === 'Stock' ? stock : -value};
  });
  items.sort((a, b) => a.key < b.key ? -1 : a.key > b.key ? 1 : a.index - b.index);
  const rows = items.filter(row => row.item.title.includes(state.query) && (!state.low_only || row.low)).map(({item, stock, value, low}) => ({key: item.id, title: item.title, price_text: money(number(item.price_cents)), stock_text: stock.toString(), value_text: money(value), low, selected: item.id === state.selected_id, can_decrease: stock > 0n, can_increase: stock < 1000000n}));
  const shown = rows.length + ' of ' + props.items.length;
  return ok({title: props.title, currency: props.currency, revision: state.revision, query: state.query, low_only: state.low_only, sort: copy(state.sort), theme: copy(state.theme), rows, shown_text: shown, units_text: units.toString(), total_text: money(total), low_text: low.toString(), changed_key: state.changed_id === '0' ? '' : state.changed_id, summary: shown + ' items shown. ' + low + ' items at low stock.'});
}
