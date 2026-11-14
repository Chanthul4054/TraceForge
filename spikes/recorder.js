// Injected into every document before page scripts run. Reports user actions through the __tf binding.
(() => {
  if (window.__tfRec) return; window.__tfRec = 1;
  const SENS = /passw|pwd|secret|token|api[-_]?key|ssn|card|cvv|otp/i;
  const send = o => { try { o.t = Date.now(); o.url = location.href; o.top = window === window.top; window.__tf(JSON.stringify(o)); } catch (e) {} };
  const uniq = sel => { try { return document.querySelectorAll(sel).length === 1; } catch (e) { return false; } };
  const text = el => (el.innerText || el.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 80);
  const locators = el => {
    const out = [], tag = el.tagName.toLowerCase(), tid = el.getAttribute('data-testid');
    if (tid) out.push({ kind: 'testid', value: tid, unique: uniq(`[data-testid="${CSS.escape(tid)}"]`) });
    const role = el.getAttribute('role') || (tag === 'button' ? 'button' : tag === 'a' && el.hasAttribute('href') ? 'link' : null);
    const n = text(el);
    if (role && n) out.push({ kind: 'role', role, name: n, unique: [...document.querySelectorAll(tag)].filter(e => text(e) === n).length === 1 });
    if (el.labels && el.labels.length) { const l = text(el.labels[0]); out.push({ kind: 'label', name: l, unique: [...document.querySelectorAll('label')].filter(x => text(x) === l).length === 1 }); }
    if (el.id) out.push({ kind: 'css', value: '#' + CSS.escape(el.id), unique: uniq('#' + CSS.escape(el.id)) });
    return out;
  };
  const isText = el => el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' && !/^(button|submit|checkbox|radio|reset|file|image)$/i.test(el.type));
  document.addEventListener('click', e => {
    const el = e.target && e.target.closest && (e.target.closest('button,a,[role],input,select,textarea,[data-testid]') || e.target);
    if (!el || isText(el)) return;
    send({ type: 'click', locators: locators(el), tag: el.tagName.toLowerCase() });
  }, true);
  document.addEventListener('change', e => {
    const el = e.target; if (!el || !el.tagName || !isText(el)) return;
    // Secret fields: the value never leaves the page.
    const secret = el.type === 'password' || SENS.test(`${el.name} ${el.id} ${el.autocomplete || ''}`);
    send({ type: 'fill', locators: locators(el), secret, value: secret ? null : el.value, name: el.name || el.id || '' });
  }, true);
})();
