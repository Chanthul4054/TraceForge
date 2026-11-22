// Day 8, P4 experiment (research, not product code; see docs/DAY8.md section 6): does Chrome itself say which input event caused a debounced search request? Run: node spikes/day8/asyncstack.js
// A page with a 200 ms debounced search on input (as the reference application's contact search), typed in two
// parts. For each request: the initiator CDP reports, with and without async call stacks, and the cost of turning
// them on for a page load. Real Chrome through Playwright 1.65.1.
const { chromium } = require(require('path').join(__dirname, '../replay/node_modules/playwright'));
const http = require('http');
const PAGE = `<!doctype html><input id="q"><ul id="r"></ul><script>
function debounce(f, ms) { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => f(...a), ms); }; }
const search = debounce(q => fetch('/search?q=' + encodeURIComponent(q)), 200);
function onSearchInput(e) { search(e.target.value); }
document.getElementById('q').addEventListener('input', onSearchInput);
setInterval(function poll() { fetch('/poll'); }, 700);
</script>`;
const server = http.createServer((req, res) => { res.writeHead(200, { 'content-type': req.url === '/' ? 'text/html' : 'text/plain' }); res.end(req.url === '/' ? PAGE : 'ok'); });
const frames = st => { const out = []; for (let s = st, d = 0; s && d < 6; s = s.parent, d++) out.push(`${s.description || 'sync'}: ${(s.callFrames || []).slice(0, 4).map(f => f.functionName || '(anonymous)').join(' < ')}`); return out; };
(async () => {
  await new Promise(r => server.listen(4699, r));
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  const out = {};
  for (const asyncDepth of [0, 32]) {
    const page = await browser.newPage();
    const cdp = await page.context().newCDPSession(page);
    const reqs = [];
    cdp.on('Network.requestWillBeSent', e => { if (!e.request.url.endsWith('/')) reqs.push({ url: e.request.url.replace('http://localhost:4699', ''), initiator: e.initiator.type, stack: frames(e.initiator.stack) }); });
    await cdp.send('Network.enable');
    if (asyncDepth) { await cdp.send('Debugger.enable'); await cdp.send('Runtime.setAsyncCallStackDepth', { maxDepth: asyncDepth }); }
    // Page-load cost with this setting: 10 loads, median.
    const loads = [];
    for (let i = 0; i < 10; i++) { const t = Date.now(); await page.goto('http://localhost:4699/'); loads.push(Date.now() - t); }
    loads.sort((a, b) => a - b);
    reqs.length = 0;
    await page.click('#q');
    await page.keyboard.insertText('Da');
    await page.waitForTimeout(400);
    await page.keyboard.insertText('rrel');
    await page.waitForTimeout(400);
    out[`async call stacks ${asyncDepth ? 'on (depth ' + asyncDepth + ')' : 'off'}`] = { page_load_median_ms: loads[5], requests: reqs.filter(r => r.url.startsWith('/search') || r.url === '/poll').slice(0, 4) };
    await page.close();
  }
  console.log(JSON.stringify(out, null, 2));
  await browser.close(); server.close();
})().catch(e => { console.error(e); process.exit(1); });
