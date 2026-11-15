// Injected into every document before page scripts run, in an isolated world the page cannot reach.
// Reports through the __tf binding, which exists only in that world.
// shortcut: plain JS embedded as a string; move to a bundled TypeScript package when it grows past one file.
(() => {
  if (window.__tfRec) return; window.__tfRec = 1;
  const SENS = /passw|pwd|secret|token|api[-_]?key|ssn|card|cvv|otp/i;
  const top = window === window.top;
  const send = o => { try { o.t = Date.now(); o.url = location.href; o.top = top; window.__tf(JSON.stringify(o)); } catch (e) {} };

  // Document start: lets the analyser tell which document an action or request belongs to.
  send({ type: 'doc' });
  window.addEventListener('pageshow', e => { if (e.persisted) send({ type: 'doc' }); }); // restored from the back/forward cache

  // Locators come from Playwright's own selector engine, the code a generated test will run. It is large, so it
  // is not part of this script: after the page has loaded (or at the first sign of input) the recorder process
  // is asked for it and evaluates it into this world. An action before it arrives gets no locator and is flagged.
  let pw = null, asked = 0;
  globalThis.__tfEngine = make => { try { pw = make(); } catch (e) {} globalThis.__tfEngine.ready = !!pw; };
  const want = () => { if (!asked) { asked = 1; send({ type: 'engine' }); } };
  if (document.readyState === 'complete') setTimeout(want, 0); else window.addEventListener('load', () => setTimeout(want, 0));
  for (const t of ['pointerdown', 'keydown', 'focusin']) window.addEventListener(t, want, true);

  // The same elements Playwright retargets a click to.
  const INTERACTIVE = 'button,select,input,[role=button],[role=checkbox],[role=radio],a,[role=link]';
  // Each candidate is generated AND resolved by the engine: `matches` is its count, never an estimate.
  const locators = el => {
    const list = [];
    if (!pw) return list;
    let structural = false;
    for (const [kind, o] of [['preferred', {}], ['css', { omitInternalEngines: true, noText: true }]]) {
      if (structural) break;
      try {
        const r = pw.generateSelector(el, { testIdAttributeName: 'data-testid', ...o });
        if (list.some(l => l.selector === r.selector)) continue;
        // Already structure-only: the fallback would repeat the same search (it is the expensive one on large pages).
        structural = !r.selector.includes('internal:');
        const hit = r.elements[0];
        list.push({ kind, selector: r.selector, code: pw.utils.asLocator('javascript', r.selector), matches: r.elements.length,
                    hits_target: r.elements.length === 1 && (hit === el || (hit.matches(INTERACTIVE) && hit.contains(el))) });
      } catch (e) {}
    }
    return list;
  };
  const timed = (o, el) => { const t0 = performance.now(); o.locators = locators(el); o.gen_ms = performance.now() - t0; return o; };
  const isText = el => el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' && !/^(button|submit|checkbox|radio|reset|file|image)$/i.test(el.type));

  // An action is reported when its event starts dispatching (capture on window: before any page handler)
  // and closed when dispatch has finished (bubble on window: after every page handler, plus one microtask).
  // A request that starts between those two moments was issued by that action; nothing else can run in between.
  let seq = 0, open = 0;
  const begin = o => { o.id = open = ++seq; send(o); };
  const end = () => { const id = open; open = 0; if (id) queueMicrotask(() => send({ type: 'end', id })); };

  window.addEventListener('click', e => {
    const at = (e.composedPath && e.composedPath()[0]) || e.target; // the real element inside an open shadow root
    const el = at && at.closest && (at.closest('button,a,[role],input,select,textarea,[data-testid]') || at);
    if (!el || !el.tagName || isText(el)) return;
    begin(timed({ type: 'click' }, el));
  }, true);
  window.addEventListener('change', e => {
    const el = (e.composedPath && e.composedPath()[0]) || e.target; if (!el || !el.tagName || !isText(el)) return;
    // Secret fields: the value never leaves the page.
    const secret = el.type === 'password' || SENS.test(`${el.name} ${el.id} ${el.autocomplete || ''}`);
    begin(timed({ type: 'fill', secret, value: secret ? null : el.value, name: el.name || el.id || '' }, el));
  }, true);
  window.addEventListener('click', end, false);
  window.addEventListener('change', end, false);
})();
