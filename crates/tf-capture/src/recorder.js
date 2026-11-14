// Injected into every document before page scripts run. Reports through the __tf binding.
// shortcut: plain JS embedded as a string; move to a bundled TypeScript package when it grows past one file.
(() => {
  if (window.__tfRec) return; window.__tfRec = 1;
  const SENS = /passw|pwd|secret|token|api[-_]?key|ssn|card|cvv|otp/i;
  const top = window === window.top;
  const send = o => { try { o.t = Date.now(); o.url = location.href; o.top = top; window.__tf(JSON.stringify(o)); } catch (e) {} };

  // Document start: lets the analyser tell which document an action or request belongs to.
  send({ type: 'doc' });
  window.addEventListener('pageshow', e => { if (e.persisted) send({ type: 'doc' }); }); // restored from the back/forward cache

  const uniq = sel => { try { return document.querySelectorAll(sel).length === 1; } catch (e) { return false; } };
  const text = el => (el.innerText || el.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 80);
  const locators = el => {
    const out = [], tag = el.tagName.toLowerCase(), tid = el.getAttribute('data-testid');
    if (tid) out.push({ by: 'test_id', value: tid, unique: uniq(`[data-testid="${CSS.escape(tid)}"]`) });
    const role = el.getAttribute('role') || (tag === 'button' ? 'button' : tag === 'a' && el.hasAttribute('href') ? 'link' : null);
    const n = text(el);
    if (role && n) out.push({ by: 'role', role, name: n, unique: [...document.querySelectorAll(tag)].filter(e => text(e) === n).length === 1 });
    if (el.labels && el.labels.length) { const l = text(el.labels[0]); out.push({ by: 'label', name: l, unique: [...document.querySelectorAll('label')].filter(x => text(x) === l).length === 1 }); }
    if (el.id) out.push({ by: 'css', value: '#' + CSS.escape(el.id), unique: uniq('#' + CSS.escape(el.id)) });
    return out;
  };
  const isText = el => el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' && !/^(button|submit|checkbox|radio|reset|file|image)$/i.test(el.type));

  // An action is reported when its event starts dispatching (capture on window: before any page handler)
  // and closed when dispatch has finished (bubble on window: after every page handler, plus one microtask).
  // A request that starts between those two moments was issued by that action; nothing else can run in between.
  let seq = 0, open = 0;
  const begin = o => { o.id = open = ++seq; send(o); };
  const end = () => { const id = open; open = 0; if (id) queueMicrotask(() => send({ type: 'end', id })); };

  window.addEventListener('click', e => {
    const el = e.target && e.target.closest && (e.target.closest('button,a,[role],input,select,textarea,[data-testid]') || e.target);
    if (!el || !el.tagName || isText(el)) return;
    begin({ type: 'click', locators: locators(el) });
  }, true);
  window.addEventListener('change', e => {
    const el = e.target; if (!el || !el.tagName || !isText(el)) return;
    // Secret fields: the value never leaves the page.
    const secret = el.type === 'password' || SENS.test(`${el.name} ${el.id} ${el.autocomplete || ''}`);
    begin({ type: 'fill', locators: locators(el), secret, value: secret ? null : el.value, name: el.name || el.id || '' });
  }, true);
  window.addEventListener('click', end, false);
  window.addEventListener('change', end, false);
})();
