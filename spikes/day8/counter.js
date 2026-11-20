// Day 8, P2 experiments (research, not product code; see docs/DAY8.md section 4). Real Chrome through Playwright 1.65.1 (the replay's version). Run: node spikes/day8/counter.js
// A. Counterexamples to "a change confined to the pressed element's descendants, adding no text, cannot change
//    what a locator matches": each page makes exactly such a change and counts the locator's matches before/after.
// B. When Playwright's click resolves its locator relative to the press, and whether pointerup and click share a task.
const { chromium } = require(require('path').join(__dirname, '../replay/node_modules/playwright'));
(async () => {
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  const page = await browser.newPage();
  const out = {};
  const count = () => page.getByRole('button', { name: 'Pay', exact: true }).count();

  const A = {
    'A1 class on a textless descendant reveals a twin (CSS :has)': [
      `<style>.twin{display:none} .bar:has(.ripple-visible) .twin{display:inline-block}</style>
       <div class="bar"><button id="t">Pay<span class="ripple"></span></button><button class="twin">Pay</button></div>`,
      () => document.querySelector('.ripple').classList.add('ripple-visible')],
    'A2 class on a textless descendant hides the label (sibling combinator inside the target)': [
      `<style>.ripple-visible ~ .label{display:none}</style><button id="t"><span class="ripple"></span><span class="label">Pay</span></button>`,
      () => document.querySelector('.ripple').classList.add('ripple-visible')],
    'A3 textless descendant inserted into another control gives it the same name (img alt)': [
      `<button id="t">Pay</button><button id="o"></button>`,
      () => { const i = document.createElement('img'); i.alt = 'Pay'; document.querySelector('#o').append(i); }],
    'A4 textless descendant inserted with aria-label into another control': [
      `<button id="t">Pay</button><button id="o"></button>`,
      () => { const s = document.createElement('span'); s.setAttribute('aria-label', 'Pay'); s.setAttribute('role', 'img'); document.querySelector('#o').append(s); }],
    'A5 control: the same textless class change with no rule depending on it': [
      `<button id="t">Pay<span class="ripple"></span></button><button>Other</button>`,
      () => document.querySelector('.ripple').classList.add('ripple-visible')],
  };
  for (const [name, [html, change]] of Object.entries(A)) {
    await page.setContent(html);
    const before = await count();
    await page.evaluate(change);
    out[name] = { before, after: await count() };
  }

  // B1. Pressing reveals a twin. If Playwright resolved after pressing, strict mode would fail; it resolves before.
  await page.setContent(`<style>.twin{display:none} .bar:has(#t:active) .twin, .bar.pressed .twin{display:inline-block}</style>
    <div class="bar"><button id="t" onclick="window.clicked=this.id">Pay</button><button class="twin" onclick="window.clicked='twin'">Pay</button></div>
    <script>document.querySelector('#t').addEventListener('pointerdown', () => document.querySelector('.bar').classList.add('pressed'))</script>`);
  let err = null;
  try { await page.getByRole('button', { name: 'Pay', exact: true }).click({ timeout: 3000 }); } catch (e) { err = e.message.split('\n')[0]; }
  out['B1 press reveals a twin: Playwright click'] = { error: err, clicked: await page.evaluate(() => window.clicked || null), matches_after: await count() };
  // B1 control: the twin is there before the press.
  await page.setContent(`<div><button onclick="window.clicked=1">Pay</button><button>Pay</button></div>`);
  err = null;
  try { await page.getByRole('button', { name: 'Pay', exact: true }).click({ timeout: 2000 }); } catch (e) { err = e.message.split('\n')[0]; }
  out['B1 control: twin before the press'] = { error: err };

  // B2. Order of events and tasks for a mouse click (Playwright's mouse is CDP Input.dispatchMouseEvent, as in the
  // recorder's tests), for a keyboard click and for a tap; and whether the click is in the task of the pointerup.
  const probe = `<button id="t">Pay</button><script>
    window.log = []; let task = 0;
    for (const t of ['pointerdown','mousedown','pointerup','mouseup','click','keydown','keyup','touchstart','touchend'])
      addEventListener(t, () => { log.push(t + '@' + task); if (t === 'pointerdown' || t === 'pointerup' || t === 'keydown' || t === 'touchend') { const c = new MessageChannel(); c.port1.onmessage = () => { task++; log.push('next task'); }; c.port2.postMessage(0); } }, true);
  </script>`;
  await page.setContent(probe);
  await page.click('#t');
  out['B2 mouse click'] = await page.evaluate(() => log.join(' '));
  const kb = await browser.newPage(); await kb.setContent(probe);
  await kb.focus('#t'); await kb.keyboard.press('Enter');
  out['B2 Enter on a button'] = await kb.evaluate(() => log.join(' '));
  const touch = await browser.newPage({ hasTouch: true });
  await touch.setContent(probe);
  await touch.tap('#t');
  await touch.waitForTimeout(300);
  out['B2 tap'] = await touch.evaluate(() => log.join(' '));

  console.log(JSON.stringify(out, null, 2));
  await browser.close();
})().catch(e => { console.error(e); process.exit(1); });
