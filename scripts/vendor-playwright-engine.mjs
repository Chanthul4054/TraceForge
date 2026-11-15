// Copies Playwright's own in-page selector engine (the script Playwright injects to resolve locators and
// that its codegen uses to generate them) into crates/tf-capture/vendor/, so the recorder checks locators
// with the same code the generated test will run. Re-run after changing the Playwright version:
//   node scripts/vendor-playwright-engine.mjs spikes/replay/node_modules/playwright-core
// shortcut: reads the engine out of Playwright's bundle by its variable name, which is not a public API;
// the checks below fail loudly if a new version moves it. Upgrade path: ask upstream for an export.
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';

const pkgDir = path.resolve(process.argv[2] ?? 'spikes/replay/node_modules/playwright-core');
const version = JSON.parse(fs.readFileSync(path.join(pkgDir, 'package.json'), 'utf8')).version;
const bundle = fs.readFileSync(path.join(pkgDir, 'lib/coreBundle.js'), 'utf8');

const marker = '// packages/playwright-core/src/generated/injectedScriptSource.ts';
const at = bundle.indexOf(marker);
if (at < 0) throw new Error('injectedScriptSource not found in this Playwright version');
const open = bundle.indexOf("= '", at) + 2;
let end = open + 1;
while (bundle[end] !== "'") end += bundle[end] === '\\' ? 2 : 1; // closing quote of the string literal
const source = vm.runInNewContext(bundle.slice(open, end + 1));    // a pure string literal: evaluates to the engine source

for (const need of ['InjectedScript', 'generateSelector', 'parseSelector', 'querySelectorAll', 'elementText'])
  if (!source.includes(need)) throw new Error(`extracted engine lacks ${need}`);
new vm.Script(`(() => { const module = {}; ${source} })`); // must parse

const out = path.resolve('crates/tf-capture/vendor');
fs.mkdirSync(out, { recursive: true });
fs.writeFileSync(path.join(out, 'playwright-injected.js'), source);
fs.writeFileSync(path.join(out, 'playwright-injected.version'), version + '\n');
fs.copyFileSync(path.join(pkgDir, 'LICENSE'), path.join(out, 'PLAYWRIGHT-LICENSE'));
fs.copyFileSync(path.join(pkgDir, 'NOTICE'), path.join(out, 'PLAYWRIGHT-NOTICE'));
console.log(`vendored Playwright ${version} selector engine: ${source.length} bytes`);
