// Runs the GENERATED route helper against its GENERATED fixtures with a stand-in for Playwright's page, so the
// matching and ordering rules are tested as shipped, without a browser. Usage: node drive-routes.mjs <dir> <origin>
// Reads <dir>/requests.json: [{ method, url, body?, type? }]. Prints what each request got.
import { pathToFileURL } from 'url';
import { readFileSync, existsSync } from 'fs';
import { join } from 'path';

const [dir, origin] = process.argv.slice(2);
const { install } = await import(pathToFileURL(join(dir, 'traceforge-routes.ts')).href);
const fixtures = JSON.parse(readFileSync(join(dir, 'flow.fixtures.json'), 'utf8'));
let handler;
process.env.TF_REPLAY_LOG = join(dir, 'log.ndjson');
const tf = await install({ route: async (_pattern, h) => { handler = h; }, on: () => {} }, fixtures, origin);
const got = [], began = performance.now();
for (const r of JSON.parse(readFileSync(join(dir, 'requests.json'), 'utf8'))) {
  let result;
  await handler({
    request: () => ({ url: () => r.url, method: () => r.method, resourceType: () => r.type ?? 'fetch', postData: () => r.body ?? null, headers: () => r.headers ?? {} }),
    fulfill: async o => { result = { status: o.status, body: o.body, headers: o.headers }; },
    abort: async code => { result = { abort: code }; },
    continue: async () => { result = { continue: true }; },
  });
  got.push(result);
}
const ms = performance.now() - began, problems = [...tf.problems], served = [];
const log = existsSync(process.env.TF_REPLAY_LOG) ? readFileSync(process.env.TF_REPLAY_LOG, 'utf8').trim().split(/\n/).map(l => JSON.parse(l)) : [];
await Promise.all(fixtures.map(f => tf.served(f.id, 1).then(() => served.push(f.id), () => {}))); // probing: not part of what is reported
served.sort((a, b) => a - b);
console.log(JSON.stringify({ got, problems, served, log, ms }));
