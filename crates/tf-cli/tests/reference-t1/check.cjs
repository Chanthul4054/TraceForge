// node check.cjs <expected-t1.json> <observer.ndjson> <run> <page-url>
// Validation of one T1 replay from the observer's records, whatever Playwright reported: no record of another run
// (stale), no observer error, exactly one outcome record of this run (none or two fail), of the expected page, and
// that page holding the frozen outcome. Exit 0 only if every check holds.
const fs = require('fs');
const [expectedFile, observed, run, page] = process.argv.slice(2);
if (!page) { console.error('usage: node check.cjs <expected-t1.json> <observer.ndjson> <run> <page-url>'); process.exit(2); }
const want = JSON.parse(fs.readFileSync(expectedFile, 'utf8')).final_outcome;
const records = fs.existsSync(observed) ? fs.readFileSync(observed, 'utf8').split('\n').filter(Boolean).map(l => { try { return JSON.parse(l); } catch { return { t: 'unparsable', line: l.slice(0, 80) }; } }) : [];
let bad = 0;
const check = (what, ok, got) => { if (!ok) bad++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok ? '' : ` (got ${JSON.stringify(got)})`}`); };

const mine = records.filter(r => r.run === run), others = records.filter(r => r.run !== run);
const finals = mine.filter(r => r.t === 'final'), errors = mine.filter(r => r.t === 'error' || r.t === 'unparsable');
const hooked = mine.find(r => r.t === 'hooked' && r.playwright_core);
console.log(`observer: ${records.length} record(s), ${mine.length} of run ${run}, ${finals.length} outcome record(s); playwright-core ${hooked ? hooked.playwright_core : 'not reported'}`);
check('no record of another run (stale)', others.length === 0, others.map(r => `${r.run}: ${r.t}`));
check('no observer error', errors.length === 0, errors.map(r => `${r.where}: ${r.error}`));
check('exactly one outcome record of this run', finals.length === 1, finals.length);
if (finals.length === 1) {
  const f = finals[0], o = f.outcome || {}, rows = o.rows || [];
  check(`the record is of the expected page ${page}`, f.url === page, f.url);
  check(`total row count is ${want.row_count}`, o.row_count === want.row_count, o.row_count);
  want.rows_in_order.forEach((w, i) => {
    const r = rows[i] || {};
    const done = w.state.startsWith('completed');
    check(`row ${i + 1} is "${w.name}"`, r.name === w.name, r.name);
    check(`"${w.name}" state: ${done ? 'completed' : 'not completed'} (class and icon)`, r.completed_state === done && r.icon === (done ? 'far fa-check-square' : 'far fa-square'), { completed_state: r.completed_state, icon: r.icon });
    check(`"${w.name}" toggle's next action: "${w.toggle_next_action}"`, r.toggle_next_action === w.toggle_next_action, r.toggle_next_action);
  });
  for (const gone of want.absent) check(`"${gone}" is absent`, !rows.some(r => r.name === gone), rows.map(r => r.name));
  check('New Item textbox is empty', o.new_item_value === want.new_item_textbox, o.new_item_value);
  check('submit button reads "Add Item" and is disabled', !!o.submit && o.submit.text === want.submit_button.text && o.submit.disabled === want.submit_button.disabled, o.submit);
  check('no empty-list message', o.empty_message === want.empty_message_shown, o.empty_message);
}
console.log(bad ? `${bad} check(s) failed` : 'all checks hold');
process.exit(bad ? 1 : 0);
