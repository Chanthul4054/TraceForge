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

  const origin = e => (e.composedPath && e.composedPath()[0]) || e.target; // the real element inside an open shadow root
  const isText = el => el.tagName === 'TEXTAREA' || (el.tagName === 'INPUT' && !/^(button|submit|checkbox|radio|reset|file|image)$/i.test(el.type));
  const isToggle = el => el.tagName === 'INPUT' && /^(checkbox|radio)$/i.test(el.type);
  const isSubmit = el => (el.tagName === 'BUTTON' && el.type === 'submit') || (el.tagName === 'INPUT' && /^(submit|image)$/i.test(el.type));
  const secretField = el => el.type === 'password' || SENS.test(`${el.name} ${el.id} ${el.autocomplete || ''}`);
  const toggled = el => (el.type === 'radio' || el.checked ? 'check' : 'uncheck');
  const ACTIONABLE = 'button,a,[role],input,select,textarea,[data-testid]';

  // ───────────────────────────── Locator resolution ─────────────────────────────
  // Locators come from Playwright's own selector engine, the code a generated test will run. Generating and
  // checking one is expensive (milliseconds on a small page, hundreds on a large one), so it NEVER happens in an
  // event handler. It happens in a task of its own:
  //   * before the action, when the pointer rests on, or is pressed on, an element, or focus enters one; or
  //   * after the action, from a queue, one job per task so that input gets a turn in between.
  // A result counts only if the page did not change between the check and the action: a MutationObserver is the
  // witness. If the page changed, navigated, or the target is gone, the action is reported unresolved. Nothing
  // is ever checked against another element and nothing is guessed.
  let pw = null, asked = 0;
  const want = () => { if (!asked) { asked = 1; send({ type: 'engine' }); } };
  if (document.readyState === 'complete') setTimeout(want, 0); else window.addEventListener('load', () => setTimeout(want, 0));

  // The same elements Playwright retargets a click to.
  const INTERACTIVE = 'button,select,input,[role=button],[role=checkbox],[role=radio],a,[role=link]';
  // The one rule for a check: exactly one match, and it is the target (or the interactive element holding it).
  const hits = (els, el) => els.length === 1 && (els[0] === el || (els[0].matches(INTERACTIVE) && els[0].contains(el)));
  // Each candidate is generated AND resolved by the engine: `matches` is its count, never an estimate.
  const locators = el => {
    const list = [];
    let structural = false;
    for (const [kind, o] of [['preferred', {}], ['css', { omitInternalEngines: true, noText: true }]]) {
      if (structural) break;
      try {
        const r = pw.generateSelector(el, { testIdAttributeName: 'data-testid', ...o });
        if (list.some(l => l.selector === r.selector)) continue;
        // Already structure-only: the fallback would repeat the same search (it is the expensive one on large pages).
        structural = !r.selector.includes('internal:');
        list.push({ kind, selector: r.selector, code: pw.utils.asLocator('javascript', r.selector), matches: r.elements.length, hits_target: hits(r.elements, el) });
      } catch (e) {}
    }
    return list;
  };

  const CONFIG = globalThis.__tfConfig || {};
  const SPECULATE = CONFIG.speculate !== false; // check elements ahead of the action (see `intent`)
  const OBSERVE = { subtree: true, childList: true, attributes: true, characterData: true };
  const MAX_JOBS = 64;  // actions waiting for a locator; beyond this an action is reported unresolved at once
  const MAX_CACHE = 256; // checked elements remembered on a page that does not change; the oldest is forgotten first
  const RETRIES = 4;    // re-checks of a hovered or focused element on a page that keeps changing
  const REST_MS = CONFIG.rest_ms === undefined ? 40 : CONFIG.rest_ms; // the pointer must rest this long before its element is checked ahead of a click
  const QUIET_MS = 30;  // the page must be quiet this long before a changed page is checked again
  const cache = new Map();                   // element -> { list, ms }, true for the page as it is right now
  const jobs = [];                           // { id, el, at, changed }, oldest first
  const keep = (el, entry) => {
    if (cache.size >= MAX_CACHE) { const [old, c] = cache.entries().next().value; if (c.ahead && !c.used) spec.unused++; cache.delete(old); }
    cache.set(el, entry); checkedOnce.add(el);
  };
  const hot = { pointer: null, focus: null }; // where the next action is likely to land
  let watching = false, scheduled = false, retries = 0, rest = 0, quiet = 0;
  // Accounting of work done ahead of actions: checks made, their cost, and how many were thrown away unused.
  const spec = { runs: 0, ms: 0, unused: 0 };
  const checkedOnce = new WeakSet(); // elements that had a result at some point
  let lastChange = '';               // what last changed the page, for the record of why a result was lost

  // What a locator check depends on that no mutation record reports.
  // 1. State of the target held in properties. Read inside event handlers, so property reads only: asking
  //    whether the element is visible (`checkVisibility`) makes the browser recalculate style on the spot, and
  //    was measured at 10.6 ms in a handler on a 300-row page. Visibility is covered by 2 and by mutation records.
  const stateOf = el => ({ disabled: el.disabled === true, checked: el.checked === true, value: typeof el.value === 'string' ? el.value : null }); // `value` is compared here and never sent
  const differs = (a, b, skip) => ['disabled', 'checked', 'value'].find(k => k !== skip && a[k] !== b[k]);
  // 2. Style sheets added, removed, switched or given a different number of rules (which can show or hide other
  //    elements and so change what a locator matches). An edit inside an existing rule is NOT seen: see DAY2.md.
  const sheets = () => {
    let n = 0;
    for (const list of [document.styleSheets, document.adoptedStyleSheets || []]) for (const s of list) { n += 1000003 + (s.disabled ? 7 : 0); try { n += s.cssRules.length; } catch (e) {} }
    return n;
  };
  let sig = 0;
  // 3. Open shadow roots anywhere on the page: Playwright's locators look inside them, the document's observer
  //    does not. Returns false if it finds one that was not being watched until now. Walks the page, so it is
  //    only ever called from the resolver's own task. A root attached after this walk is NOT seen: see DAY2.md.
  const roots = new Set();
  // `tops`: only these subtrees (the nodes a change added), not the whole page.
  const watchShadows = (tops = [document]) => {
    let all = true;
    const host = el => { const r = el.shadowRoot; if (!r) return; if (!roots.has(r)) { all = false; roots.add(r); observer.observe(r, OBSERVE); } walk(r); };
    const walk = root => { for (const el of root.querySelectorAll('*')) host(el); };
    for (const t of tops) { if (t.nodeType === 1) host(t); walk(t); }
    return all;
  };

  // Re-confirm on change (DAY5.md, stage 1). When the observer reports a change, the checks ahead of the
  // elements under the pointer and in focus are run again at once with the selectors already generated: same
  // engine, same rule. An entry that still holds was checked against the page as it is after the change, so it
  // stays; every other entry is dropped as before. Runs in the observer's callback, never in an event handler.
  // Modes: 'off'; 'structural' (only entries whose selectors are all structure-only, the cheap kind);
  // 'measure' (re-check every kind, keep nothing: the cost is recorded and no outcome changes).
  // shortcut: the mode is a switch tests set in this world; stage 2 decides the default (budget in DAY5.md).
  const RECONFIRM = 'off';
  const structural = l => !l.selector.includes('internal:');
  const relog = globalThis.__tfReconfirmLog = []; // per batch, for tests: { ms, checks, held, structural, added }
  const reconfirm = recs => {
    const mode = globalThis.__tfReconfirm || RECONFIRM;
    if (mode === 'off' || !pw) return null;
    const els = [...new Set([hot.pointer, hot.focus])].filter(el => el && el.isConnected && cache.has(el));
    if (!els.length) return null;
    const t0 = performance.now(), hold = new Map();
    const added = [];
    for (const r of recs) for (const n of r.addedNodes) if (n.nodeType === 1) added.push(n);
    watchShadows(added); // the rest of the page's shadow roots were watched when the entry was made
    let checks = 0, all = true;
    for (const el of els) {
      const c = cache.get(el);
      if (!c.list.every(structural)) { all = false; if (mode !== 'measure') continue; }
      checks++;
      const list = c.list.map(l => {
        try { const found = pw.querySelectorAll(pw.parseSelector(l.selector), document); return { ...l, matches: found.length, hits_target: hits(found, el) }; }
        catch (e) { return { ...l, matches: 0, hits_target: false }; }
      });
      if (mode !== 'measure' && list.some(l => l.hits_target)) hold.set(el, { ...c, list, state: stateOf(el) });
    }
    if (hold.size) sig = sheets(); // the re-check saw the style sheets as they are now
    if (relog.length < 2000) relog.push({ ms: performance.now() - t0, checks, held: hold.size, structural: all, added: added.length });
    return hold;
  };

  // `live`: called by the observer itself, so outside every event handler of the recorder's (re-confirm may run).
  const changed = (recs, live) => {
    const r = recs && recs[0];
    if (r) lastChange = `${r.type} on <${(r.target.nodeName || '').toLowerCase()}${r.target.id ? '#' + r.target.id : ''}>${r.attributeName ? ' [' + r.attributeName + ']' : ''}`;
    const hold = live && reconfirm(recs);
    for (const [el, c] of cache) if (c.ahead && !c.used && !(hold && hold.has(el))) spec.unused++;
    cache.clear();
    if (hold) for (const [el, c] of hold) cache.set(el, c);
    for (const j of jobs) j.changed = true;
    if (retries < RETRIES && (hot.pointer || hot.focus) && !quiet) quiet = setTimeout(() => { quiet = 0; retries++; schedule(); }, QUIET_MS);
  };
  const observer = new MutationObserver(recs => changed(recs, true));
  // Changes the observer has seen but not yet reported count too.
  const flush = () => {
    if (!watching) return;
    const recs = observer.takeRecords();
    if (recs.length) changed(recs);
    const now = sheets();
    if (now !== sig) { sig = now; changed([{ type: 'style sheets', target: { nodeName: 'style' } }]); }
  };
  const watch = el => {
    if (!watching) { observer.observe(document, OBSERVE); watching = true; sig = sheets(); }
    // A document observer does not see inside shadow roots: watch the ones the element lives in (cheap; the rest
    // of the page's shadow roots are found by `watchShadows`).
    for (let r = el.getRootNode(); r instanceof ShadowRoot; r = r.host.getRootNode()) if (!roots.has(r)) { roots.add(r); observer.observe(r, OBSERVE); }
  };

  const channel = new MessageChannel();
  // Posting this as a `user-blocking` task was tried and measured: it does not win the race against a click
  // that follows pointer-down within a millisecond any more often than an ordinary task (DAY2.md).
  const schedule = () => { if (!scheduled) { scheduled = true; channel.port2.postMessage(0); } };
  const run = () => {
    scheduled = false;
    if (!pw) return; // goes on when the engine arrives
    flush();
    const job = jobs.shift();
    if (job) {
      const queued_ms = performance.now() - job.at;
      const fail = reason => send({ type: 'locators', id: job.id, status: 'unresolved', reason, queued_ms });
      const watched = watchShadows(); flush();
      const d = job.el.isConnected && differs(job.state, stateOf(job.el));
      if (!job.el.isConnected) fail('the target was removed before it could be verified');
      else if (job.changed) fail('the page changed before the target could be verified');
      else if (d) fail(`the target changed before it could be verified (${d})`);
      else if (!watched) fail('a shadow root on the page was not being watched when the action happened');
      else {
        const t0 = performance.now(), list = locators(job.el), resolve_ms = performance.now() - t0;
        keep(job.el, { list, ms: resolve_ms, state: stateOf(job.el) });
        send({ type: 'locators', id: job.id, status: 'verified', locators: list, resolve_ms, queued_ms });
      }
    } else {
      const el = [hot.pointer, hot.focus].find(el => el && el.isConnected && !cache.has(el));
      if (el) {
        watch(el); watchShadows(); flush();
        const t0 = performance.now(), list = locators(el), ms = performance.now() - t0;
        keep(el, { list, ms, ahead: true, used: 0, state: stateOf(el) });
        spec.runs++; spec.ms += ms;
      }
    }
    if (jobs.length || [hot.pointer, hot.focus].some(el => el && el.isConnected && !cache.has(el) && retries < RETRIES)) schedule();
    else {
      if (!cache.size) { observer.disconnect(); watching = false; roots.clear(); } // nothing to protect: stop watching the page
      if (spec.runs || spec.unused) { send({ type: 'spec', runs: spec.runs, ms: spec.ms, unused: spec.unused }); spec.runs = spec.ms = spec.unused = 0; }
    }
  };
  channel.port1.onmessage = run;
  globalThis.__tfEngine = make => { try { pw = make(); } catch (e) {} globalThis.__tfEngine.ready = !!pw; schedule(); };
  // For tests: nothing is waiting or running.
  globalThis.__tfSizes = () => ({ cache: cache.size, jobs: jobs.length, roots: roots.size });
  globalThis.__tfIdle = () => !!pw && !scheduled && !rest && !quiet && !jobs.length;

  // Intent. These handlers only note an element and post a task; `intent_ms` is the slowest one since last reported.
  let intent_ms = 0;
  const intent = (slot, e, now) => {
    const t0 = performance.now();
    want();
    const at = origin(e);
    let el = at && at.closest && at.closest(ACTIONABLE);
    const label = at && at.closest && at.closest('label');
    if (label && label.control) el = label.control; // a click on a label acts on its control
    if (!SPECULATE) el = null;
    if (el && hot[slot] !== el) {
      hot[slot] = el; retries = 0;
      clearTimeout(rest); rest = 0;
      if (!cache.has(el)) { if (now) schedule(); else rest = setTimeout(() => { rest = 0; schedule(); }, REST_MS); }
    } else if (el && now && !cache.has(el)) schedule();
    intent_ms = Math.max(intent_ms, performance.now() - t0);
  };
  window.addEventListener('pointerover', e => intent('pointer', e, false), true);
  window.addEventListener('focusin', e => intent('focus', e, true), true);

  // DOM evidence of the target as it is when the action happens. Cheap by construction: a few attributes, at
  // most 80 characters of text, and the element's position among its siblings up to the root.
  const evidence = el => {
    const attrs = {};
    for (const n of ['id', 'data-testid', 'name', 'type', 'role', 'aria-label', 'placeholder', 'href']) { const v = el.getAttribute(n); if (v !== null) attrs[n] = v.slice(0, 200); }
    let text = '';
    if (!isText(el)) { const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT); for (let n; text.length < 80 && (n = w.nextNode());) text += n.data; }
    const path = [];
    for (let n = el; path.length < 64;) { // through shadow roots too: an element at the top of one has no parentElement
      const p = n.parentElement || (n.parentNode instanceof ShadowRoot ? n.parentNode : null);
      if (!p) break;
      path.push(Array.prototype.indexOf.call(p.children, n));
      n = p instanceof ShadowRoot ? p.host : p;
    }
    return { tag: el.tagName.toLowerCase(), attrs, text: text.replace(/\s+/g, ' ').trim().slice(0, 80), path: path.reverse() };
  };

  // ───────────────────────────── Actions ─────────────────────────────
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
  const cost = {};             // action id -> ms spent in the handler that captured it; reported with its 'end'

  // Synchronous and cheap: what happened, to which element, evidence of that element, and either a locator
  // that was verified against exactly this page or a place in the queue. No engine call in here.
  const begin = (o, el, e) => {
    const t0 = performance.now();
    want();
    o.id = open = ++seq;
    o.delay_ms = e && e.isTrusted ? Math.max(0, t0 - e.timeStamp) : 0; // how long the event waited for the page's thread
    o.target = evidence(el);
    flush();
    let ready = pw && cache.get(el);
    // The target as it is now, and as it was just before this action's own effect on it: a click has already
    // flipped a checkbox, and a fill or a choice is by definition a new value.
    const now = stateOf(el), before = { ...now };
    if ((o.type === 'check' || o.type === 'uncheck') && el.type === 'checkbox') before.checked = !now.checked;
    const own = el.type === 'radio' ? 'checked' : (o.type === 'fill' || o.type === 'select') ? 'value' : null;
    const drift = ready && differs(ready.state, before, own);
    if (drift) ready = null; // checked ahead on a target that has since changed in a way no mutation record shows
    if (ready) { o.status = 'verified'; o.locators = ready.list; o.resolve_ms = ready.ms; ready.used = 1; }
    // Why nothing was ready, for the record: this is what decides whether the action can still be verified.
    else o.ahead = drift ? `checked ahead, but the target changed since (${drift})` : !pw ? 'the locator engine was not loaded yet' : !SPECULATE ? 'checking ahead is switched off' : checkedOnce.has(el) ? `checked ahead, but the page changed since (${lastChange})` : (hot.pointer === el || hot.focus === el) ? 'the check ahead had not run yet' : 'no pointer or focus signalled this element';
    if (ready) {}
    else if (jobs.length >= MAX_JOBS) { o.status = 'unresolved'; o.reason = 'too many actions were waiting for a locator'; }
    else { watch(el); jobs.push({ id: o.id, el, at: t0, changed: false, state: now }); schedule(); }
    retries = 0;
    o.intent_ms = intent_ms; intent_ms = 0;
    // The handler's time so far. The complete figure, including this report, follows with the action's 'end';
    // this one stands when no 'end' reaches the recorder in time (several actions fired by one script).
    o.capture_ms = performance.now() - t0;
    send(o);
    cost[o.id] = performance.now() - t0;
    const mine = last = { id: o.id, el };
    setTimeout(() => { if (last === mine) last = null; }, 0);
  };
  const resume = id => { open = id; send({ type: 'resume', id }); };
  // `now`: close at once. Only for an action reported from inside another event's handler, where no page code
  // runs between its begin and its end.
  const end = now => {
    const id = open; open = 0;
    const close = () => { send({ type: 'end', id, capture_ms: cost[id] }); delete cost[id]; };
    if (id) { if (now === true) close(); else queueMicrotask(close); }
  };
  const fill = (el, e) => {
    dirty.delete(el);
    const secret = secretField(el); // secret fields: the value never leaves the page
    begin({ type: 'fill', secret, value: secret ? null : el.value, name: el.name || el.id || '' }, el, e);
  };

  window.addEventListener('input', e => { const el = origin(e); if (el && el.tagName && isText(el)) dirty.add(el); }, true);

  window.addEventListener('pointerdown', e => { enter = null; intent('pointer', e, true); }, true);

  window.addEventListener('click', e => {
    const at = origin(e);
    const el = at && at.closest && (at.closest(ACTIONABLE) || at);
    if (!el || !el.tagName || isText(el) || el.tagName === 'SELECT' || el.tagName === 'OPTION') return; // fields and selects report on change
    // Enter in a form clicks its default button for the user: part of the key press, not a second action.
    if (enter && e.detail === 0 && isSubmit(el) && el.form === enter.form) return resume(enter.id);
    // A click on a label is passed on to its control, whose own event is the one to record.
    const label = at.closest('label');
    if (label && label.control && label.control !== el) return;
    begin({ type: isToggle(el) ? toggled(el) : 'click' }, el, e);
  }, true);

  window.addEventListener('change', e => {
    const el = origin(e); if (!el || !el.tagName) return;
    if (isToggle(el)) return last && last.el === el ? resume(last.id) : begin({ type: toggled(el) }, el, e);
    if (el.tagName === 'SELECT') {
      if (el.multiple) return send({ type: 'unsupported', name: 'multi-select' });
      const secret = secretField(el);
      return begin({ type: 'select', secret, value: secret ? null : el.value, name: el.name || el.id || '' }, el, e);
    }
    if (el.tagName === 'INPUT' && el.type === 'file') return send({ type: 'unsupported', name: 'file upload' });
    // After Enter the value was already reported (see keydown); the browser's change for it is not a second fill.
    if (isText(el) && (dirty.has(el) || !e.isTrusted)) fill(el, e);
  }, true);

  window.addEventListener('keydown', e => {
    want();
    const el = origin(e);
    if (e.key !== 'Enter' || e.isComposing || !el || el.tagName !== 'INPUT' || !isText(el)) return;
    // The browser reports the field's change only after this key. Replay must type before it presses Enter.
    if (dirty.has(el)) { fill(el, e); end(true); }
    begin({ type: 'press', key: 'Enter' }, el, e);
    enter = { id: seq, form: el.form };
  }, true);
  window.addEventListener('keyup', () => { enter = null; }, true);

  window.addEventListener('submit', e => {
    if (enter && enter.form && enter.form === e.target) resume(enter.id);
    else if (last && e.submitter && e.submitter === last.el) resume(last.id);
  }, true);

  for (const t of ['click', 'change', 'keydown', 'submit']) window.addEventListener(t, end, false);
})();
