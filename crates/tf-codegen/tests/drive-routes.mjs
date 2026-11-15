// Runs the GENERATED route helper against its GENERATED fixtures with a stand-in for Playwright's page, so the
// matching and ordering rules are tested as shipped, without a browser. Usage: node drive-routes.mjs <dir> <origin>
// Reads <dir>/requests.json: [{ method, url, body?, type? }]. Prints what each request got.
import { pathToFileURL } from 'url';
import { readFileSync } from 'fs';
import { join } from 'path';

const [dir, origin] = process.argv.slice(2);
const { install } = await import(pathToFileURL(join(dir, 'traceforge-routes.ts')).href);
const fixtures = JSON.parse(readFileSync(join(dir, 'flow.fixtures.json'), 'utf8'));
let handler;
const tf = await install({ route: async (_pattern, h) => { handler = h; } }, fixtures, origin);
const got = [];
for (const r of JSON.parse(readFileSync(join(dir, 'requests.json'), 'utf8'))) {
  let result;
  await handler({
    request: () => ({ url: () => r.url, method: () => r.method, resourceType: () => r.type ?? 'fetch', postData: () => r.body ?? null }),
    fulfill: async o => { result = { status: o.status, body: o.body, headers: o.headers }; },
    abort: async code => { result = { abort: code }; },
    continue: async () => { result = { continue: true }; },
  });
  got.push(result);
}
const served = [];
for (const f of fixtures) tf.served(f.id).then(() => served.push(f.id));
await new Promise(r => setTimeout(r, 0));
console.log(JSON.stringify({ got, problems: tf.problems, served: served.sort((a, b) => a - b) }));
