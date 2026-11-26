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
  //   * before the action, when the pointer rests on, or is pressed on, an element, focus enters one, or typing in
  //     the focused field pauses; or
  //   * after the action, from a queue, one job per task so that input gets a turn in between.
  // A result counts only if the page did not change between the check and the action: a MutationObserver is the
  // witness. For the actions a trusted press produces, "the action" is the moment the press began (A30; see the
  // pointerdown handler), and only a check made before that moment counts (O3): a check made during the press sees
  // the page after the press's own handlers, which a replay never resolves against. If the page changed,
  // navigated, or the target is gone, the action is reported unresolved. Nothing is ever checked against another
  // element and nothing is guessed.
  let pw = null, asked = 0;
  const want = () => { if (!asked) { asked = 1; send({ type: 'engine' }); } };
  if (document.readyState === 'complete') setTimeout(want, 0); else window.addEventListener('load', () => setTimeout(want, 0));

  // The same elements Playwright retargets a click to.
  const INTERACTIVE = 'button,select,input,[role=button],[role=checkbox],[role=radio],a,[role=link]';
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
        const hit = r.elements[0];
        list.push({ kind, selector: r.selector, code: pw.utils.asLocator('javascript', r.selector), matches: r.elements.length,
                    hits_target: r.elements.length === 1 && (hit === el || (hit.matches(INTERACTIVE) && hit.contains(el))) });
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
  const REST_MS = CONFIG.rest_ms === undefined ? 40 : CONFIG.rest_ms; // the pointer, or typing in the focused field, must rest this long before its element is checked ahead
  const QUIET_MS = 30;  // the page must be quiet this long before a changed page is checked again
  const cache = new Map();                   // element -> { list, ms }, true for the page as it is right now
  const jobs = [];                           // { id, el, at, changed }, oldest first
  const keep = (el, entry) => {
    if (cache.size >= MAX_CACHE) { const [old, c] = cache.entries().next().value; if (c.ahead && !c.used) spec.unused++; cache.delete(old); }
    const was = cache.get(el); if (was && was.ahead && !was.used && !was.held) spec.unused++; // replaced by a fresh check
    entry.pressed = pressed; // how many presses had begun when this check was made (O3)
    cache.set(el, entry); checkedOnce.add(el);
  };
  // A check describes its element only in the state it was checked in: a field typed into since then (no mutation
  // record shows that) is checked again before it counts as checked ahead.
  const fresh = el => { const c = cache.get(el); return !!c && !differs(c.state, stateOf(el)); };
  const hot = { pointer: null, focus: null }; // where the next action is likely to land
  let watching = false, scheduled = false, retries = 0, rest = 0, quiet = 0;
  // Accounting of work done ahead of actions: checks made, their cost, and how many were thrown away unused.
  const spec = { runs: 0, ms: 0, unused: 0 };
  const checkedOnce = new WeakSet(); // elements that had a result at some point
  let lastChange = '';               // what last changed the page, for the record of why a result was lost
  let seen = 0, pressed = 0;         // changes seen and trusted presses begun so far: counters, compared by O3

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
  const watchShadows = () => {
    let all = true;
    const walk = root => { for (const el of root.querySelectorAll('*')) if (el.shadowRoot) { if (!roots.has(el.shadowRoot)) { all = false; roots.add(el.shadowRoot); observer.observe(el.shadowRoot, OBSERVE); } walk(el.shadowRoot); } };
    walk(document);
    return all;
  };

  const changed = recs => {
    seen++;
    const r = recs && recs[0];
    if (r) lastChange = `${r.type} on <${(r.target.nodeName || '').toLowerCase()}${r.target.id ? '#' + r.target.id : ''}>${r.attributeName ? ' [' + r.attributeName + ']' : ''}`;
    for (const c of cache.values()) if (c.ahead && !c.used && !c.held) spec.unused++; // held by a press: it may still serve
    cache.clear();
    for (const j of jobs) j.changed = true;
    if (retries < RETRIES && (hot.pointer || hot.focus) && !quiet) quiet = setTimeout(() => { quiet = 0; retries++; schedule(); }, QUIET_MS);
  };
  const observer = new MutationObserver(changed);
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
      const el = [hot.pointer, hot.focus].find(el => el && el.isConnected && !fresh(el));
      if (el) {
        watch(el); watchShadows(); flush();
        const t0 = performance.now(), list = locators(el), ms = performance.now() - t0;
        keep(el, { list, ms, ahead: true, used: 0, state: stateOf(el) });
        spec.runs++; spec.ms += ms;
      }
    }
    if (jobs.length || [hot.pointer, hot.focus].some(el => el && el.isConnected && !fresh(el) && retries < RETRIES)) schedule();
    else {
      // Nothing to protect: stop watching the page. Not during a press, whose changes O3 must see.
      if (!cache.size && !press) { observer.disconnect(); watching = false; roots.clear(); }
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
    // The press that produced this action, if a trusted press did: the click that ends it on the pressed element, or
    // on the common ancestor it lands on when the press was released on another element, or the change of the text
    // field it blurred (A30). Any other action has none and keeps the rule before.
    const p = !(e && e.isTrusted) ? null : o.type === 'fill' && e.type === 'change' && document.activeElement !== el ? (press && press.f === el ? press : null) : e.type === 'click' && e.detail > 0 ? (released && (released.el === el || releasedOn(released, e)) ? released : null) : null;
    if (p && ready && ready.pressed >= p.n) ready = null; // O3: checked after the press began, on a page a replay never sees
    // A30: the press began on a page the check still described, and the target's evidence is what it was when the
    // press began. Used once, and only for the element it was noted for: never for the ancestor a press released
    // elsewhere clicks.
    let atPress = null;
    if (!ready && p) {
      const n = o.type === 'fill' ? p.field : p.target;
      if (n && n.el === el && n.entry && n.ev === JSON.stringify(o.target)) { ready = atPress = n.entry; n.entry = null; }
    }
    const drift = ready && differs(ready.state, before, own);
    if (drift) ready = null; // checked ahead on a target that has since changed in a way no mutation record shows
    if (ready) {
      o.status = 'verified'; o.locators = ready.list; o.resolve_ms = ready.ms; ready.used = 1;
      if (atPress) { o.at = 'press'; o.ahead = `the press changed the page after the check (${lastChange})`; }
    }
    // Why nothing was ready, for the record: this is what decides whether the action can still be verified.
    else o.ahead = drift ? `checked ahead, but the target changed since (${drift})` : !pw ? 'the locator engine was not loaded yet' : !SPECULATE ? 'checking ahead is switched off' : checkedOnce.has(el) ? `checked ahead, but the page changed since (${lastChange})` : (hot.pointer === el || hot.focus === el) ? 'the check ahead had not run yet' : 'no pointer or focus signalled this element';
    if (ready) {}
    // O3: a check made now would see the page after the press's own changes; only one from before the press counts.
    else if (p && seen > p.seen) { o.status = 'unresolved'; o.reason = 'the press changed the page, and no check from before it verifies this action'; }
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

  window.addEventListener('input', e => {
    const el = origin(e); if (!el || !el.tagName || !isText(el)) return;
    dirty.add(el);
    // The field's new value is the page an Enter that follows is replayed against: check it again once typing rests.
    if (el === hot.focus) { clearTimeout(rest); rest = setTimeout(() => { rest = 0; schedule(); }, REST_MS); }
  }, true);

  // A30's press boundary. A replay resolves a click's target before it presses (DAY8.md 4.2), so the page a check
  // must describe is the page as it was when the press began. Here, before any page handler, the changes seen so
  // far are counted, and the checks of the pressed element and of the focused text field are noted if they still
  // hold, with each one's evidence. What the press then does (a ripple, the blur of the field) cannot void them
  // for the actions this press produces; anything before it still does. A keyboard or scripted click has no press.
  // O3: the press is numbered and the changes seen so far are counted, after the flush and before any page handler,
  // and the page is watched from here even if nothing was, so that a change the press makes is always seen.
  let press = null, released = null;
  const holds = x => { const c = x && pw && cache.get(x); return c && !differs(c.state, stateOf(x), isText(x) ? 'value' : null) ? c : null; };
  const note = x => { const entry = holds(x); if (entry) entry.held = 1; return entry ? { el: x, entry, ev: JSON.stringify(evidence(x)) } : null; };
  window.addEventListener('pointerdown', e => {
    enter = null;
    if (e.isTrusted) press = released = null; // only the browser's own pointer events begin, end or cancel a press
    if (e.isTrusted && e.button === 0 && e.isPrimary) {
      const t0 = performance.now();
      flush();
      const at = origin(e), el = at && at.closest && (at.closest(ACTIONABLE) || at), f = document.activeElement;
      const t = el && el.tagName ? el : null, field = f && f !== el && f.tagName && isText(f) ? f : null;
      for (const x of [t, field]) if (x) watch(x);
      press = { el: t, f: field, n: ++pressed, seen, down: at, target: t && note(t), field: field && note(field) };
      intent_ms = Math.max(intent_ms, performance.now() - t0); // reported as an intent handler's time
    }
    intent('pointer', e, true);
  }, true);
  // The click that ends the press follows its pointer-up in the same task; a later click is not the press's.
  window.addEventListener('pointerup', e => { if (!e.isTrusted) return; const p = released = press; if (p) p.up = origin(e); press = null; setTimeout(() => { if (released === p) released = null; }, 0); }, true);
  window.addEventListener('pointercancel', e => { if (e.isTrusted) press = released = null; }, true);
  // Released on another element, the press's click lands on the nearest common ancestor of where the pointer went
  // down and where it came up (UI Events). It is recognised by those two elements and the click's own target, never
  // by time.
  const parentOf = n => n.parentNode instanceof ShadowRoot ? n.parentNode.host : n.parentNode;
  const releasedOn = (p, e) => {
    if (!p.down || !p.up || p.down === p.up) return false;
    const up = new Set();
    for (let n = p.up; n; n = parentOf(n)) up.add(n);
    for (let n = p.down; n; n = parentOf(n)) if (up.has(n)) return n === origin(e);
    return false;
  };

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
