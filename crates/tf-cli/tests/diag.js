// Diagnosis only (TF_DIAG=1 on the reference application run). Runs in the page's own world, apart from the
// recorder, and writes down what happens to an action's target around the action: which node it is, whether that
// node is still in the page afterwards, whether another node took its place, and every page change in between,
// placed relative to the target. Marks: hover, press, focus, event (capture), handlers done, next task (where the
// recorder's own resolver task would run), +300 ms.
(() => {
  if (window.__diag) return;
  const log = window.__diag = [];
  const ids = new WeakMap(); let n = 0;
  const id = el => { if (!ids.has(el)) ids.set(el, ++n); return ids.get(el); };
  const key = el => el.getAttribute('data-test') ? `[data-test="${el.getAttribute('data-test')}"]` : el.id ? '#' + CSS.escape(el.id) : null;
  const name = el => !el || el.nodeType !== 1 ? (el ? el.nodeName : '-') : `<${el.tagName.toLowerCase()}${el.id ? '#' + el.id : ''}${el.getAttribute('data-test') ? ' data-test=' + el.getAttribute('data-test') : ''}>@${id(el)}`;
  const where = (t, el) => t === el ? 'THE TARGET' : el.contains(t) ? 'inside the target' : t.contains(el) ? 'an ancestor of the target' : !t.isConnected ? 'a node no longer in the page' : 'elsewhere';
  // Day 8: what an added node could change for a role locator: text (a name), a role or focus (a match).
  const kind = x => x.nodeType !== 1 ? (x.nodeType === 3 && x.data.trim() ? ' (text)' : '') : ` (${x.textContent.trim() ? 'text' : 'no text'}${x.matches('button,a,[role],input,select,textarea,[tabindex]') || x.querySelector('button,a,[role],input,select,textarea,[tabindex]') ? ', role or focus' : ''}${x.closest('[aria-hidden=true]') ? ', aria-hidden' : ''})`;
  const sheets = () => { let n = 0, r = 0; for (const s of document.styleSheets) { n++; try { r += s.cssRules.length; } catch (e) {} } return `${n} sheets, ${r} rules`; };
  let sheetSig = sheets();
  const buffer = [];
  const mo = new MutationObserver(r => buffer.push(...r));
  mo.observe(document, { subtree: true, childList: true, attributes: true, characterData: true, attributeOldValue: true });
  const t0 = performance.now();
  const mark = (label, el, k) => {
    buffer.push(...mo.takeRecords());
    const seen = {};
    for (const r of buffer.splice(0)) {
      const what = r.type === 'attributes' ? `attribute ${r.attributeName} ${JSON.stringify(String(r.oldValue).slice(0, 60))} -> ${JSON.stringify(String(r.target.getAttribute(r.attributeName)).slice(0, 60))}`
        : r.type === 'childList' ? `children +${r.addedNodes.length} -${r.removedNodes.length}${[...r.addedNodes].slice(0, 2).map(x => ' +' + name(x) + kind(x)).join('')}${[...r.removedNodes].slice(0, 2).map(x => ' -' + name(x) + (x.contains && x.contains(el) ? ' (CONTAINS THE TARGET)' : '')).join('')}` : 'text';
      const line = `${what} on ${name(r.target.nodeType === 1 ? r.target : r.target.parentElement)} (${where(r.target, el)})`;
      seen[line] = (seen[line] || 0) + 1;
    }
    const sig = sheets();
    if (sig !== sheetSig) { seen[`style sheets: ${sheetSig} -> ${sig}`] = 1; sheetSig = sig; }
    const now = k ? [...document.querySelectorAll(k)] : [];
    log.push({ ms: Math.round((performance.now() - t0) * 10) / 10, label, target: name(el), connected: el.isConnected,
      by_key: k ? `${k}: ${now.length} match(es)${now.length ? ', ' + (now.includes(el) ? 'the same node' : 'ANOTHER node ' + name(now[0])) : ''}` : 'no data-test or id',
      changes: Object.entries(seen).slice(0, 14).map(([l, c]) => (c > 1 ? c + 'x ' : '') + l), more_changes: Math.max(0, Object.keys(seen).length - 14) });
  };
  const target = e => { const at = e.composedPath()[0]; return at && at.closest && (at.closest('button,a,[role],input,select,textarea,[data-testid]') || at); };
  let hovered = null;
  window.addEventListener('pointerover', e => { const el = target(e); if (el && el !== hovered) { hovered = el; mark('hover', el, key(el)); } }, true);
  window.addEventListener('pointerdown', e => { const el = target(e); if (el) mark('press', el, key(el)); }, true);
  window.addEventListener('pointerup', e => { const el = target(e); if (el) mark('release', el, key(el)); }, true);
  window.addEventListener('focusin', e => { const el = target(e); if (el) mark('focus', el, key(el)); }, true);
  const around = type => {
    window.addEventListener(type, e => {
      const el = target(e); if (!el) return;
      const k = key(el); // read now: the key is what identified the node when the action happened
      mark(`${type}: event`, el, k);
      const ch = new MessageChannel(); ch.port1.onmessage = () => { mark(`${type}: next task`, el, k); setTimeout(() => mark(`${type}: +300 ms`, el, k), 300); };
      ch.port2.postMessage(0);
      // Registered at capture on window, this bubble listener was added first of all bubble listeners on window
      // only if no page code got there before; React listens on its root, below window, so its handlers are done.
      window.addEventListener(type, () => mark(`${type}: handlers done`, el, k), { once: true });
    }, true);
  };
  around('click'); around('change');
  // Requests: which event of the user's came last before each one, how long before, and whether that event's
  // handlers had already returned and a later task had run (then the request was not issued by the dispatch).
  let ev = null;
  // Day 8: typing. Each input event, with the field's value then (never a password's), and each request with the
  // focused field's value when it was issued.
  const valueOf = f => !f || !('value' in f) ? '-' : f.type === 'password' ? '(password)' : JSON.stringify(String(f.value).slice(0, 40));
  window.addEventListener('input', e => { const f = e.composedPath()[0]; mark(`input ${valueOf(f)}`, f, key(f)); }, true);
  for (const type of ['click', 'change', 'submit', 'keydown', 'input']) {
    window.addEventListener(type, e => {
      const mine = ev = { what: `${type} on ${name(target(e))}`, at: performance.now(), returned: false, task: false };
      // The recorder's own rule for the end of a dispatch: the event reached window again, plus one microtask.
      window.addEventListener(type, () => queueMicrotask(() => { mine.returned = true; }), { once: true });
      const ch = new MessageChannel(); ch.port1.onmessage = () => { mine.task = true; }; ch.port2.postMessage(0);
    }, true);
  }
  // Does the page stop the submit event before it gets back to window (where the recorder waits for the end of a dispatch)?
  let back = false;
  window.addEventListener('submit', () => { back = true; }, false);
  window.addEventListener('submit', e => { back = false; setTimeout(() => log.push({ ms: Math.round((performance.now() - t0) * 10) / 10, label: 'submit event', target: name(e.target), connected: true, more_changes: 0, changes: [],
    by_key: `propagation stopped by the page: ${e.cancelBubble}; default prevented: ${e.defaultPrevented}; reached window again: ${back}` }), 0); }, true);
  const open = XMLHttpRequest.prototype.open, sendx = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (m, u) { this.__d = `${m} ${String(u).slice(0, 120)}`; return open.apply(this, arguments); };
  XMLHttpRequest.prototype.send = function () {
    log.push({ ms: Math.round((performance.now() - t0) * 10) / 10, label: 'request', target: this.__d, connected: true, more_changes: 0, changes: [], focused_value: valueOf(document.activeElement),
      by_key: ev ? `last event: ${ev.what}, ${Math.round((performance.now() - ev.at) * 10) / 10} ms earlier; its dispatch had ${ev.returned ? 'ended' : 'NOT ended'}; a later task had ${ev.task ? 'run' : 'not run'}; stack: ${(new Error().stack || '').split('\n').slice(2, 9).map(s => s.trim().replace(/\(?https?:\/\/[^)]*\/([^/)]+)\)?/, '$1')).join(' < ')}` : 'no event yet' });
    return sendx.apply(this, arguments);
  };
})();
