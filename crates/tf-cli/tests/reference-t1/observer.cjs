// Validation-only observer for the reference flows (docs/proposals/reference-flows.md, option O-D). Loaded into every
// Node process of a Playwright run with NODE_OPTIONS=--require <this file>; inert unless TF_OBSERVER_OUT is set.
// It writes nothing into the project and changes no page: when the runner closes a browser context (after the test
// body, before the page goes away), it reads each page with outcome.js and appends one line to TF_OBSERVER_OUT.
// Every line carries TF_OBSERVER_RUN. Its own failures are written as `error` records, for check.cjs to fail on, and
// never thrown, so the run's result stays the test's own.
// Relies on Playwright 1.65.1: the `context` fixture closes the context it got from `browser.newContext()`.
const out = process.env.TF_OBSERVER_OUT;
if (out) {
  const fs = require('fs');
  const run = process.env.TF_OBSERVER_RUN || null;
  const log = o => fs.appendFileSync(out, JSON.stringify({ run, at: Date.now(), pid: process.pid, ...o }) + '\n');
  const fail = (where, e) => log({ t: 'error', where, error: String(e).split('\n')[0] });
  let core = null;
  try { core = require('playwright-core'); } catch (e) { fail('require playwright-core', e); }
  if (core) {
    const outcome = require('./outcome.js');
    let version = null;
    try { version = require('playwright-core/package.json').version; } catch (e) { fail('playwright-core version', e); }
    const wrap = (obj, name, after) => {
      const orig = obj[name];
      obj[name] = async function (...args) { const r = await orig.apply(this, args); try { after(r); } catch (e) { fail(`after ${name}`, e); } return r; };
    };
    const watchContext = ctx => {
      const close = ctx.close;
      ctx.close = async function (...args) {
        for (const page of ctx.pages()) {
          try {
            const seen = await Promise.race([page.evaluate(outcome), new Promise((_, no) => setTimeout(() => no(new Error('probe timed out after 5 s')), 5000))]);
            log({ t: 'final', url: page.url(), outcome: seen });
          } catch (e) { fail(`probe of ${page.url()}`, e); }
        }
        log({ t: 'context_closing', pages: ctx.pages().length, reason: args[0] && args[0].reason });
        return close.apply(this, args);
      };
    };
    try {
      wrap(core.chromium, 'launch', browser => { log({ t: 'browser_launched' }); wrap(browser, 'newContext', ctx => { log({ t: 'context_created' }); watchContext(ctx); }); });
      log({ t: 'hooked', playwright_core: version, process: (process.argv[1] || '').split(/[\\/]/).slice(-2).join('/') });
    } catch (e) { fail('hook chromium.launch', e); }
  }
}
