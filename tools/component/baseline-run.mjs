import {readFile, writeFile} from 'node:fs/promises';
import {init, update, view} from './baseline.mjs';
if (process.argv.length !== 4) throw new Error('usage: baseline-run.mjs REQUESTS OUTPUT');
const cases = JSON.parse(await readFile(process.argv[2], 'utf8'));
const outcomes = [];
for (const case_ of cases) {
  const packet = case_.request;
  const result = ({init, update, view})[packet.role](...packet.arguments);
  outcomes.push({name: case_.name, status: result.variant === 'Ok' ? 'ok' : 'component_error', value: result.variant === 'Ok' ? result.fields.value : null, user_error: result.variant === 'Err' ? result.fields.error : null});
}
await writeFile(process.argv[3], JSON.stringify(outcomes, null, 2) + '\n');
