// Cross-check for tests/locators.rs: rebuilds each fixture in a browser driven by the real Playwright library
// and resolves every recorded locator there. Run from a directory where `playwright-core` is installed:
//   node check-locators.mjs cases.json      (TF_CHROME = path to chrome.exe)
import fs from 'node:fs';
import { createRequire } from 'node:module';

const { chromium } = createRequire(process.cwd() + '/')('playwright-core');
const cases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const browser = await chromium.launch(process.env.TF_CHROME ? { executablePath: process.env.TF_CHROME } : { channel: 'chrome' });
const page = await browser.newPage();
let bad = 0;
for (const c of cases) {
  await page.setContent('<body></body>');
  await page.evaluate(c.install);
  for (const l of c.locators) {
    const byCode = new Function('page', `return page.${l.code}`)(page); // the code a generated test would contain
    const n = await byCode.count();
    const hit = n === 1 && await byCode.evaluate(el => el === window.__target || el.contains(window.__target));
    const bySelector = await page.locator(l.selector).count();
    const ok = n === 1 && hit && bySelector === 1;
    if (!ok) bad++;
    console.log(`${ok ? 'ok  ' : 'FAIL'} ${c.name}: page.${l.code} -> ${n} element(s), is the target: ${hit}; selector -> ${bySelector}`);
  }
  // Locators that must NOT find the target, alone, on this page (boundary.rs: what a check made too late would give).
  for (const code of c.wrong || []) {
    const byCode = new Function('page', `return page.${code}`)(page);
    const n = await byCode.count();
    const hit = n === 1 && await byCode.evaluate(el => el === window.__target || el.contains(window.__target));
    if (hit) bad++;
    console.log(`${hit ? 'FAIL' : 'ok  '} ${c.name}: page.${code} -> ${n} element(s); must not be the target alone: ${!hit}`);
  }
}
await browser.close();
process.exit(bad ? 1 : 0);
