// Staged host configuration. Guest Events supply data, never queue authority.
const identifier = value => typeof value === 'string' && value.length <= 64 && /^[A-Za-z_][A-Za-z0-9_]*(?![\s\S])/.test(value);
const record = (value, keys) => {
  if (!value || typeof value !== 'object' || Array.isArray(value) || ![Object.prototype, null].includes(Object.getPrototypeOf(value))) throw new TypeError('plain host queue configuration required');
  const actual = Reflect.ownKeys(value);
  if (actual.length !== keys.length || keys.some(key => !actual.includes(key))) throw new TypeError('host queue configuration fields');
  return Object.fromEntries(keys.map(key => {
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    if (!descriptor?.enumerable || !Object.hasOwn(descriptor, 'value')) throw new TypeError('host queue configuration accessor');
    return [key, descriptor.value];
  }));
};
export function createLatestEventPolicy(configuration = {wrappers: [], variant: 'Filter'}) {
  const config = record(configuration, ['wrappers', 'variant']);
  if (!identifier(config.variant) || !Array.isArray(config.wrappers) || Object.getPrototypeOf(config.wrappers) !== Array.prototype || config.wrappers.length > 8) throw new TypeError('host queue policy bounds');
  if (Reflect.ownKeys(config.wrappers).length !== config.wrappers.length + 1) throw new TypeError('dense host wrapper configuration required');
  const wrappers = [];
  for (let index = 0; index < config.wrappers.length; index++) {
    const slot = Object.getOwnPropertyDescriptor(config.wrappers, String(index));
    if (!slot?.enumerable || !Object.hasOwn(slot, 'value')) throw new TypeError('host wrapper accessor or hole');
    const wrapper = record(slot.value, ['variant', 'field']);
    if (!identifier(wrapper.variant) || !identifier(wrapper.field)) throw new TypeError('host queue wrapper identity');
    wrappers.push(Object.freeze(wrapper));
  }
  Object.freeze(wrappers);
  const leaf = config.variant;
  return Object.freeze(function latestEvent(ownedEvent) {
    let event = ownedEvent;
    for (const wrapper of wrappers) {
      if (event?.variant !== wrapper.variant) return false;
      event = event.fields?.[wrapper.field];
    }
    return event?.variant === leaf;
  });
}
export const defaultPendingEventPolicy = createLatestEventPolicy();
export const tableFilterPendingEventPolicy = createLatestEventPolicy({wrappers: [{variant: 'Table', field: 'event'}], variant: 'Filter'});
