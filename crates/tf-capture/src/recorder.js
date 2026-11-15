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

  const origin = e => (e.composedPath && e.composedPath()[0]) || e.target; // the real element inside an open shadow root
  const isText = el => el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' && !/^(button|submit|checkbox|radio|reset|file|image)$/i.test(el.type));
  const isToggle = el => el.tagName === 'INPUT' && /^(checkbox|radio)$/i.test(el.type);
  const isSubmit = el => (el.tagName === 'BUTTON' && el.type === 'submit') || (el.tagName === 'INPUT' && /^(submit|image)$/i.test(el.type));
  const secretField = el => el.type === 'password' || SENS.test(`${el.name} ${el.id} ${el.autocomplete || ''}`);
  const toggled = el => (el.type === 'radio' || el.checked ? 'check' : 'uncheck');

  // An action is reported when its event starts dispatching (capture on window: before any page handler)
  // and closed when dispatch has finished (bubble on window: after every page handler, plus one microtask).
  // A request that starts between those two moments was issued by that action; nothing else can run in between.
  //
  // Some events are the browser's own continuation of an action: the `change` after a click on a checkbox, the
  // `submit` after a click on a submit button or after Enter. They are recognised by what they are (same element,
  // `submitter`, Enter still held), never by time, and re-open the window of the action that caused them.
  let seq = 0, open = 0;
  let last = null;   // { id, el } of the action dispatched in this task. Dropped at the next task: a later event is not its continuation.
  let enter = null;  // { id, form }: Enter is down in a text field of this form. Dropped on keyup.
  const dirty = new WeakSet(); // text fields edited since their value was last reported
  const begin = (o, el) => {
    o.id = open = ++seq;
    const t0 = performance.now(); o.locators = locators(el); o.gen_ms = performance.now() - t0;
    send(o);
    const mine = last = { id: o.id, el };
    setTimeout(() => { if (last === mine) last = null; }, 0);
  };
  const resume = id => { open = id; send({ type: 'resume', id }); };
  const end = () => { const id = open; open = 0; if (id) queueMicrotask(() => send({ type: 'end', id })); };
  const fill = el => {
    dirty.delete(el);
    const secret = secretField(el); // secret fields: the value never leaves the page
    begin({ type: 'fill', secret, value: secret ? null : el.value, name: el.name || el.id || '' }, el);
  };

  window.addEventListener('input', e => { const el = origin(e); if (el && el.tagName && isText(el)) dirty.add(el); }, true);

  window.addEventListener('click', e => {
    const at = origin(e);
    const el = at && at.closest && (at.closest('button,a,[role],input,select,textarea,[data-testid]') || at);
    if (!el || !el.tagName || isText(el) || el.tagName === 'SELECT' || el.tagName === 'OPTION') return; // fields and selects report on change
    // Enter in a form clicks its default button for the user: part of the key press, not a second action.
    if (enter && e.detail === 0 && isSubmit(el) && el.form === enter.form) return resume(enter.id);
    // A click on a label is passed on to its control, whose own event is the one to record.
    const label = at.closest('label');
    if (label && label.control && label.control !== el) return;
    begin({ type: isToggle(el) ? toggled(el) : 'click' }, el);
  }, true);

  window.addEventListener('change', e => {
    const el = origin(e); if (!el || !el.tagName) return;
    if (isToggle(el)) return last && last.el === el ? resume(last.id) : begin({ type: toggled(el) }, el);
    if (el.tagName === 'SELECT') {
      if (el.multiple) return send({ type: 'unsupported', name: 'multi-select' });
      const secret = secretField(el);
      return begin({ type: 'select', secret, value: secret ? null : el.value, name: el.name || el.id || '' }, el);
    }
    if (el.tagName === 'INPUT' && el.type === 'file') return send({ type: 'unsupported', name: 'file upload' });
    // After Enter the value was already reported (see keydown); the browser's change for it is not a second fill.
    if (isText(el) && (dirty.has(el) || !e.isTrusted)) fill(el);
  }, true);

  window.addEventListener('keydown', e => {
    const el = origin(e);
    if (e.key !== 'Enter' || e.isComposing || !el || el.tagName !== 'INPUT' || !isText(el)) return;
    // The browser reports the field's change only after this key. Replay must type before it presses Enter.
    if (dirty.has(el)) { fill(el); end(); }
    begin({ type: 'press', key: 'Enter' }, el);
    enter = { id: seq, form: el.form };
  }, true);
  window.addEventListener('keyup', () => { enter = null; }, true);
  window.addEventListener('pointerdown', () => { enter = null; }, true);

  window.addEventListener('submit', e => {
    if (enter && enter.form && enter.form === e.target) resume(enter.id);
    else if (last && e.submitter && e.submitter === last.el) resume(last.id);
  }, true);

  for (const t of ['click', 'change', 'keydown', 'submit']) window.addEventListener(t, end, false);
})();
