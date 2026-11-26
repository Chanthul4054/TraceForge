//! O3, the press boundary (docs/proposals/press-time-locator-checks.md, section 6; validation matrix V2–V6 and the
//! boundary cases of Phase B). For the actions a trusted press produces (the click that ends the press, and the
//! `change` of the text field the press blurs), only evidence established before the press began verifies them:
//! a check made before pointer-down that still holds (`before_action`), or A30's press-start entry
//! (`at_press_start`). A check made after pointer-down never does. Without such evidence the action is checked from
//! the queue only if no change was seen since pointer-down, and is `unresolved` otherwise.
//!
//! Every case is pressed four ways (each press's length, as the page measured it, is printed with its result): as
//! `press_at` presses, held 50 ms and 150 ms, and held until a check
//! made after pointer-down is cached (so that the check the rule refuses certainly exists when the click is
//! reported). Every verified locator is then resolved by the real Playwright library, in another browser, on the
//! page as it was before the press: where a replay resolves the target (DAY8.md 4.2). What a check made after
//! pointer-down would have recorded must not find the target alone there.
//!
//! V8, the last test, covers presses that do not end in one click on the pressed element: double clicks, presses
//! released on another element (whose click, on the common ancestor, is the press's too), touch presses cancelled,
//! and native drags.
mod common;
use common::{assert_handlers_within_budget, settled, Session};
use serde_json::{json, Value};
use std::time::Duration;
use tf_capture::browser::chrome_path;
use tf_capture::capture::Resolver;
use tf_capture::testkit::Server;
use tf_model::*;

/// The reason O3 gives (proposal, open question 4).
const O3: &str = "the press changed the page, and no check from before it verifies this action";
/// The queue check's own reason, unchanged.
const QUEUE_CHANGED: &str = "the page changed before the target could be verified";
// Material UI's ripple, reduced (as press.rs): a textless span inserted at mousedown, its child's class changed at mouseup.
macro_rules! ripple {
    () => {
        "for (const b of document.querySelectorAll('.mui')) { b.addEventListener('mousedown', () => { const r = document.createElement('span'); r.className = 'ripple'; r.append(document.createElement('span')); b.append(r); }); b.addEventListener('mouseup', () => { const c = b.querySelector('.ripple span'); if (c) c.className = 'leaving'; }); }"
    };
}
const RIPPLE: &str = ripple!();
// Press timings as the page sees them (main world): [pointerdown, pointerup] event timestamps of each press.
const PRESS_LOG: &str = "(() => { if (!window.__presses) { window.__presses = []; addEventListener('pointerdown', e => __presses.push([e.timeStamp]), true); addEventListener('pointerup', e => { const p = __presses[__presses.length - 1]; if (p && p.length === 1) p.push(e.timeStamp); }, true); } return 1; })()";

#[derive(Clone, Copy, Debug)]
enum Press {
    Fast,
    Held(u64),
    UntilChecked,
}
const PRESSES: [Press; 4] = [Press::Fast, Press::Held(50), Press::Held(150), Press::UntilChecked];

/// What the recorder checks before an action.
#[derive(Clone, Copy, PartialEq)]
enum Checks {
    /// As shipped: the element the pointer rests on, or focus is in, is checked ahead.
    Ahead,
    /// Checks start only at pointer-down (the rest before a check is longer than any test): nothing is checked
    /// before the press, and the press's own element is checked during it.
    FromPointerDown,
    /// No checks ahead at all: every action goes to the queue.
    Off,
}
fn resolver(c: Checks) -> Resolver {
    match c {
        Checks::Ahead => Resolver::default(),
        Checks::FromPointerDown => Resolver { speculate: true, rest_ms: 60_000 },
        Checks::Off => Resolver { speculate: false, rest_ms: 40 },
    }
}

#[derive(Clone, Copy, Debug)]
enum Want {
    Before,
    AtPress,
    After,
    /// Unresolved with this reason, and no locator at all in the session.
    Unresolved(&'static str),
    /// Unresolved with one of these reasons (which one depends only on when the queue check runs), and no locator.
    UnresolvedOneOf(&'static [&'static str]),
    /// Verified before or after the action (which one depends on whether the resolver's re-check ran before the press).
    BeforeOrAfter,
    /// Verified at the press, or unresolved with this reason (which one depends on whether a check was cached when the
    /// press began).
    AtPressOrUnresolved(&'static str),
}

/// One page. The pressed element is `#t`; a field, if any, is `#f`.
struct Case {
    name: &'static str,
    html: &'static str,
    script: &'static str,
    /// Run after the checks ahead and before the press: a change the press did not make.
    before: &'static str,
    /// Focus `#f` and type into it first; the press then blurs it, and its fill is the first action.
    field: bool,
    /// One per action the press produces, the field's fill first.
    want: &'static [Want],
    /// What a check made after pointer-down would record: none may find `#t` alone on the page before the press.
    wrong: &'static [&'static str],
    /// The press empties the cache, or nothing was cached before it: held until a check is cached, that check was
    /// made after pointer-down.
    late: bool,
}

fn when(a: &Action) -> &'static str {
    match &a.resolution {
        Resolution::Verified { when: ResolvedWhen::BeforeAction, .. } => "before_action",
        Resolution::Verified { when: ResolvedWhen::AfterAction, .. } => "after_action",
        Resolution::Verified { when: ResolvedWhen::AtPressStart, .. } => "at_press_start",
        Resolution::Unresolved { .. } => "unresolved",
        Resolution::Pending => "pending",
    }
}
fn reason(a: &Action) -> &str {
    if let Resolution::Unresolved { reason } = &a.resolution { reason } else { "" }
}
fn code(a: &Action) -> Option<&str> {
    a.locator().map(|l| l.code.as_str())
}
fn meets(a: &Action, w: Want) -> bool {
    match w {
        Want::Before => when(a) == "before_action",
        Want::AtPress => when(a) == "at_press_start",
        Want::After => when(a) == "after_action",
        Want::Unresolved(r) => when(a) == "unresolved" && reason(a) == r && a.locators.is_empty(),
        Want::UnresolvedOneOf(rs) => when(a) == "unresolved" && rs.contains(&reason(a)) && a.locators.is_empty(),
        Want::BeforeOrAfter => matches!(when(a), "before_action" | "after_action"),
        Want::AtPressOrUnresolved(r) => when(a) == "at_press_start" || meets(a, Want::Unresolved(r)),
    }
}

async fn install(s: &Session, c: &Case) {
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; {}; return 1; }})()", serde_json::to_string(c.html).unwrap(), c.script)).await;
    s.page.eval(PRESS_LOG).await;
}
/// The page as it was when the press began, for the independent check: `window.__target` is what the action targets.
fn before_the_press(c: &Case, target: &str) -> String {
    format!("(() => {{ document.body.innerHTML = {}; {}; {}; window.__target = document.querySelector({}); return 1; }})()",
        serde_json::to_string(c.html).unwrap(), c.script, c.before, serde_json::to_string(target).unwrap())
}
async fn mouse(s: &Session, kind: &str, x: f64, y: f64) {
    let (button, count) = if kind == "mouseMoved" { ("none", 0) } else { ("left", 1) };
    s.page.call("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": button, "clickCount": count})).await.unwrap();
}
/// Press at (x, y). For `UntilChecked`, returns how many checks the recorder held when the button was released.
async fn press(s: &Session, x: f64, y: f64, how: Press) -> Option<u64> {
    match how {
        Press::Fast => s.page.press_at(x, y).await,
        Press::Held(ms) => s.page.press_held(x, y, Duration::from_millis(ms)).await,
        Press::UntilChecked => {
            mouse(s, "mousePressed", x, y).await;
            let mut cached = 0;
            for _ in 0..300 {
                cached = s.page.eval_recorder("globalThis.__tfSizes().cache").await.and_then(|v| v.as_u64()).unwrap_or(0);
                if cached > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            mouse(s, "mouseReleased", x, y).await;
            return Some(cached);
        }
    }
    None
}
async fn last_press_ms(s: &Session) -> f64 {
    let p = s.page.eval("(() => { const p = window.__presses[window.__presses.length - 1]; return p && p.length === 2 ? p[1] - p[0] : -1; })()").await;
    p.as_f64().unwrap_or(-1.0)
}

/// Resolve every verified locator with the real Playwright library on the page as it was before the press, and
/// check that no `wrong` locator finds the target alone there. Returns what it printed, and whether all held.
fn at_the_replay_point(name: &str, cases: &[Value]) -> (String, bool) {
    let expected: usize = cases.iter().map(|c| c["locators"].as_array().unwrap().len() + c["wrong"].as_array().unwrap().len()).sum();
    let file = std::env::temp_dir().join(format!("tf-boundary-{name}-{}.json", std::process::id()));
    std::fs::write(&file, serde_json::to_string(cases).unwrap()).unwrap();
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::process::Command::new("node")
        .arg(here.join("tests/check-locators.mjs")).arg(&file)
        .current_dir(here.join("../../spikes/replay")) // where playwright-core is installed
        .env("TF_CHROME", chrome_path().unwrap())
        .output().expect("node not found");
    let _ = std::fs::remove_file(&file);
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let ok = out.status.success() && text.matches("ok  ").count() == expected;
    (text, ok)
}

/// Every case of `cases`, pressed every way, in one recording.
async fn run(name: &str, port: u16, checks: Checks, cases: &[Case]) {
    let server = Server::start(port);
    let s = Session::start_with(name, &server, resolver(checks)).await;
    let (mut n, mut problems, mut replay) = (0usize, Vec::<String>::new(), Vec::<Value>::new());
    for c in cases {
        for how in PRESSES {
            // Away first: the last press left the pointer where the new `#t` appears, and the hover update after the
            // install would signal it to the resolver before this press.
            mouse(&s, "mouseMoved", 1.0, 1.0).await;
            install(&s, c).await;
            if c.field {
                s.page.click_like_a_user("#f").await; // focuses it: no action, and (when checking ahead) its check
                s.page.call("Input.insertText", json!({"text": "lunch"})).await.unwrap();
                s.page.settle().await;
            }
            let (x, y) = s.page.centre_of("#t").await;
            mouse(&s, "mouseMoved", 1.0, 1.0).await;
            // From pointer-down: the pointer reaches `#t` with the press itself, so nothing can check it before the
            // press, neither the rest timer nor the re-check that a change (this install) schedules for the hovered
            // element. Otherwise the pointer rests on it first and it is checked before the press.
            if checks != Checks::FromPointerDown {
                s.page.hover_at(x, y).await;
            }
            if !c.before.is_empty() {
                s.page.eval(&format!("(() => {{ {}; return 1; }})()", c.before)).await;
            }
            let cached = press(&s, x, y, how).await;
            n += c.want.len();
            let all = s.actions(n).await;
            let ms = last_press_ms(&s).await;
            for (i, (a, w)) in all[n - c.want.len()..n].iter().zip(c.want).enumerate() {
                let label = format!("{} [{how:?}] action {}", c.name, i + 1);
                println!("{label:<78} press {ms:>6.1} ms | {:<14} {:<48} | {}{}", when(a), code(a).unwrap_or("-"), if reason(a).is_empty() { "" } else { "reason: " }, if reason(a).is_empty() { &a.ahead } else { reason(a) });
                if !meets(a, *w) {
                    problems.push(format!("{label}: want {w:?}, got {:?} {:?} | ahead: {}", a.resolution, code(a), a.ahead));
                }
                let target = if c.field && i == 0 { "#f" } else { "#t" };
                let wrong: &[&str] = if target == "#t" { c.wrong } else { &[] };
                let verified: Vec<&Locator> = a.locators.iter().filter(|l| l.verified()).collect();
                if !verified.is_empty() || !wrong.is_empty() {
                    replay.push(json!({"name": label, "install": before_the_press(c, target), "locators": verified, "wrong": wrong}));
                }
            }
            if let (Some(k), true) = (cached, c.late) {
                if k == 0 {
                    problems.push(format!("{} [{how:?}]: no check made after pointer-down was cached at the release", c.name));
                }
            }
        }
    }
    let (log, stats) = s.end().await;
    println!("{name}: slowest capturing handler {:.2} ms; slowest intent handler, the press's work included, {:.2} ms; at the press {}", stats.capture_ms_max, stats.intent_ms_max, stats.locators_at_press);
    let (text, ok) = at_the_replay_point(name, &replay);
    print!("{text}");
    assert_eq!(settled(&log).len(), n, "every press produced exactly the actions expected");
    assert!(problems.is_empty() && ok, "{} problem(s):\n{}\n{}", problems.len(), problems.join("\n"), if ok { "" } else { "and the page before the press disagrees (above)" });
    assert_handlers_within_budget(&settled(&log), &stats);
}

const SAVE_RENAMES: &str = "document.querySelector('#t').addEventListener('mousedown', e => { e.currentTarget.textContent = 'Saving…'; })";
const SAVING: &str = "getByRole('button', { name: 'Saving…' })";
const PAY: &str = "getByRole('button', { name: 'Pay' })";
const PRESS_SHOWS_BAR: &str = "document.querySelector('#t').addEventListener('mousedown', () => document.querySelector('#bar').classList.add('pressed'))";

/// The element is checked before the press, as when a person points and pauses.
#[tokio::test(flavor = "multi_thread")]
async fn checked_before_the_press() {
    run("boundary-ahead", 4640, Checks::Ahead, &[
        // V2: the defect. The button renames itself in its own mousedown; "Saving…" matches nothing before the press.
        Case { name: "V2 self-renaming button, checked before", html: r#"<button id="t">Save</button>"#, script: SAVE_RENAMES, before: "", field: false,
               want: &[Want::Unresolved(O3)], wrong: &[SAVING], late: true },
        // V3: a check made before pointer-down that still holds keeps verifying.
        Case { name: "V3 a press that changes nothing", html: r#"<button id="t">Pay</button>"#, script: "", before: "", field: false,
               want: &[Want::Before], wrong: &[], late: false },
        Case { name: "V3 a typed field, then a press that changes nothing", html: r#"<label>Note <input id="f"></label> <button id="t">Save</button>"#, script: "", before: "", field: true,
               want: &[Want::Before, Want::Before], wrong: &[], late: false },
        // V4: the press changes a look-alike elsewhere; the target's own evidence is unchanged, so A30's entry serves.
        Case { name: "V4 the press reveals a look-alike", html: r#"<style>.twin{display:none} .pressed .twin{display:inline-block}</style><div id="bar"><button id="t">Pay</button><button class="twin">Pay</button></div>"#,
               script: PRESS_SHOWS_BAR, before: "", field: false, want: &[Want::AtPress], wrong: &[], late: true },
        // A check made after the look-alike was hidden would give a locator that names two buttons before the press.
        Case { name: "V4 the press hides a look-alike", html: r#"<style>.pressed .twin{display:none}</style><div id="bar"><button id="t">Pay</button><button class="twin">Pay</button></div>"#,
               script: PRESS_SHOWS_BAR, before: "", field: false, want: &[Want::AtPress], wrong: &[PAY], late: true },
        // V5: A30's conditions, one by one.
        Case { name: "V5 a ripple only: the target's evidence unchanged", html: r#"<button class="mui" id="t">Pay</button> <button class="mui">Cancel</button>"#, script: RIPPLE, before: "", field: false,
               want: &[Want::AtPress], wrong: &[], late: true },
        Case { name: "V5 the press changes its target's text", html: r#"<button class="mui" id="t">Pay</button>"#,
               script: concat!(ripple!(), "; document.querySelector('#t').addEventListener('mousedown', e => { e.currentTarget.firstChild.data = 'Paying'; })"),
               before: "", field: false, want: &[Want::Unresolved(O3)], wrong: &["getByRole('button', { name: 'Paying' })"], late: true },
        Case { name: "V5 the press changes its target's attribute", html: r#"<button class="mui" id="t" data-testid="pay">Pay</button>"#,
               script: concat!(ripple!(), "; document.querySelector('#t').addEventListener('mousedown', e => { e.currentTarget.setAttribute('data-testid', 'paying'); })"),
               before: "", field: false, want: &[Want::Unresolved(O3)], wrong: &["getByTestId('paying')"], late: true },
        // The press moves its target in the tree and the click still lands on it (an empty sibling before it): its
        // evidence (its place among its siblings) is not what it was, so the press-start entry does not serve.
        Case { name: "V5 the press moves its target among its siblings", html: r#"<div id="w"><button id="t">Pay</button></div>"#,
               script: "document.querySelector('#t').addEventListener('mousedown', () => document.querySelector('#w').prepend(document.createElement('span')))",
               before: "", field: false, want: &[Want::Unresolved(O3)], wrong: &[], late: true },
        // State drift on the press-start entry: the press's script ticks the box (a property), its ripple changes the page.
        Case { name: "V5 state drift on the press-start entry", html: r#"<label class="mui"><input type="checkbox" id="t"> Remember me</label>"#,
               script: concat!(ripple!(), "; document.querySelector('#t').addEventListener('mousedown', e => { e.currentTarget.checked = true; })"),
               before: "", field: false, want: &[Want::Unresolved(O3)], wrong: &[], late: true },
        // State drift on a check made before pointer-down that is still cached (no mutation): it is not reused; nothing
        // changed that the recorder saw, so the queue checks it, as before.
        Case { name: "V5 state drift on a check made before pointer-down", html: r#"<label><input type="checkbox" id="t"> Remember me</label>"#,
               script: "document.querySelector('#t').addEventListener('mousedown', e => { e.currentTarget.checked = true; })", before: "", field: false,
               want: &[Want::After], wrong: &[], late: false },
        // V6: a field typed into, then a press elsewhere whose mousedown changes the page; both checks were held.
        Case { name: "V6 a typed field, a press that changes the page, both held", html: r#"<label>Note <input id="f"></label> <button class="mui" id="t">Save</button>"#, script: RIPPLE, before: "", field: true,
               want: &[Want::AtPress, Want::AtPress], wrong: &[], late: true },
        // A check made before pointer-down, voided by a change before the press: never reused. What verifies the click
        // instead describes the page as the press found it (look-alike shown), so it is not the bare role locator.
        Case { name: "boundary: a check voided by a change before the press", html: r#"<style>.twin{display:none} .shown .twin{display:inline-block}</style><div id="bar"><button id="t">Pay</button><button class="twin">Pay</button></div>"#,
               script: "", before: "document.querySelector('#bar').classList.add('shown')", field: false, want: &[Want::BeforeOrAfter], wrong: &[PAY], late: false },
    ]).await;
}

/// Nothing is checked before the press; the pressed element is checked during it, which O3 refuses as evidence.
#[tokio::test(flavor = "multi_thread")]
async fn checked_only_after_pointer_down() {
    run("boundary-late", 4641, Checks::FromPointerDown, &[
        // V2 again: the check during the press sees "Saving…", the button as the press made it.
        Case { name: "V2 self-renaming button, not checked before", html: r#"<button id="t">Save</button>"#, script: SAVE_RENAMES, before: "", field: false,
               want: &[Want::Unresolved(O3)], wrong: &[SAVING], late: true },
        Case { name: "V4 the press reveals a look-alike, not checked before", html: r#"<style>.twin{display:none} .pressed .twin{display:inline-block}</style><div id="bar"><button id="t">Pay</button><button class="twin">Pay</button></div>"#,
               script: PRESS_SHOWS_BAR, before: "", field: false, want: &[Want::Unresolved(O3)], wrong: &[], late: true },
        // A press that changes nothing: the queue verifies it after the action, never the check made during the press.
        Case { name: "boundary: a press that changes nothing", html: r#"<button id="t">Pay</button>"#, script: "", before: "", field: false,
               want: &[Want::After], wrong: &[], late: true },
        // The click's own handler changes the page: the queued check, pending, runs after that change.
        Case { name: "boundary: the click's handler changes the page", html: r#"<button id="t">Pay</button> <p id="n">0</p>"#,
               script: "document.querySelector('#t').addEventListener('click', () => { const n = document.querySelector('#n'); n.textContent = +n.textContent + 1; })", before: "", field: false,
               want: &[Want::Unresolved(QUEUE_CHANGED)], wrong: &[], late: true },
    ]).await;
}

/// No checks ahead at all: the queue path alone, for a field the press blurs (V6) and the press's click.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_checked_ahead() {
    run("boundary-off", 4642, Checks::Off, &[
        // V6: nothing held; the press's mousedown changes the page: neither the fill nor the click may be verified
        // on the page after the press.
        Case { name: "V6 a typed field, no check held, a press that changes the page", html: r#"<label>Note <input id="f"></label> <button class="mui" id="t">Save</button>"#, script: RIPPLE, before: "", field: true,
               want: &[Want::Unresolved(O3), Want::Unresolved(O3)], wrong: &[], late: false },
        // Nothing changes from pointer-down to the queue checks: both are verified after the action.
        Case { name: "V6 a typed field, no check held, a press that changes nothing", html: r#"<label>Note <input id="f"></label> <button id="t">Save</button>"#, script: "", before: "", field: true,
               want: &[Want::After, Want::After], wrong: &[], late: false },
        // The field's own change handler changes the page after its fill is queued: that pending check runs after
        // the change. The click comes after a change seen since pointer-down.
        Case { name: "boundary: the fill's queued check runs after a change", html: r#"<label>Note <input id="f"></label> <button id="t">Save</button> <p id="saved"></p>"#,
               script: "document.querySelector('#f').addEventListener('change', () => { document.querySelector('#saved').textContent = 'Saved'; })", before: "", field: true,
               want: &[Want::Unresolved(QUEUE_CHANGED), Want::Unresolved(O3)], wrong: &[], late: false },
        // The fill's queued check fails on a change no mutation record shows (its handler rewrites the value), which
        // leaves nothing cached mid-press; the press's mouseup then renames the button. The page is still watched
        // until the press ends, so the rename is seen and the click is not verified on the renamed page. (In a fast
        // press the fill's check can run after the rename instead, and then fails on that first: either way the
        // fill is unresolved for a queue reason.)
        Case { name: "boundary: nothing cached mid-press, then the mouseup renames the button", html: r#"<label>Note <input id="f"></label> <button id="t">Save</button>"#,
               script: "document.querySelector('#f').addEventListener('change', e => { e.currentTarget.value = e.currentTarget.value.toUpperCase(); }); \
                        document.querySelector('#t').addEventListener('mouseup', e => { e.currentTarget.textContent = 'Saving…'; })",
               before: "", field: true,
               want: &[Want::UnresolvedOneOf(&["the target changed before it could be verified (value)", QUEUE_CHANGED]), Want::Unresolved(O3)], wrong: &[SAVING], late: false },
    ]).await;
}

/// The press replaces, moves or removes its own target. Whatever Chrome then dispatches, nothing is verified at the
/// press, and anything verified is true of the page before the press.
#[tokio::test(flavor = "multi_thread")]
async fn the_press_replaces_moves_or_removes_its_target() {
    let server = Server::start(4643);
    let s = Session::start("boundary-target", &server).await;
    let (mut n, mut problems, mut replay) = (0usize, Vec::<String>::new(), Vec::<Value>::new());
    for (name, how_it_changes) in [
        ("V5 the press replaces its target with a copy", "e.currentTarget.replaceWith(e.currentTarget.cloneNode(true))"),
        ("V5 the press moves its target elsewhere", "document.querySelector('#elsewhere').append(e.currentTarget)"),
        ("V5 the press removes its target", "e.currentTarget.remove()"),
    ] {
        for how in PRESSES {
            let c = Case { name, html: r#"<div id="w"><button id="t">Pay</button></div><div id="elsewhere"></div>"#, script: "", before: "", field: false, want: &[], wrong: &[], late: false };
            install(&s, &c).await;
            s.page.eval(&format!("(() => {{ window.__c = 0; if (!window.__counting) {{ window.__counting = 1; addEventListener('click', () => window.__c++, true); }} document.querySelector('#t').addEventListener('mousedown', e => {{ {how_it_changes}; }}); return 1; }})()")).await;
            let (x, y) = s.page.centre_of("#t").await;
            mouse(&s, "mouseMoved", 1.0, 1.0).await;
            s.page.hover_at(x, y).await;
            press(&s, x, y, how).await;
            s.page.settle().await;
            let clicks = s.page.eval("window.__c").await.as_u64().unwrap() as usize;
            let ms = last_press_ms(&s).await;
            if ms < 0.0 {
                problems.push(format!("{name} [{how:?}]: the press did not reach the page"));
            }
            // A click that never fires records no action, so nothing can be verified wrongly; said, not skipped.
            println!("{:<78} press {ms:>6.1} ms, clicks {clicks}", format!("{name} [{how:?}]"));
            n += clicks;
            let all = s.actions(n).await;
            for a in &all[n - clicks..n] {
                let label = format!("{name} [{how:?}]");
                println!("{label:<78} clicks {clicks} | {:<14} {:<48} | {}", when(a), code(a).unwrap_or("-"), if reason(a).is_empty() { &a.ahead } else { reason(a) });
                if when(a) == "at_press_start" {
                    problems.push(format!("{label}: verified at the press: {:?}", code(a)));
                }
                let verified: Vec<&Locator> = a.locators.iter().filter(|l| l.verified()).collect();
                if !verified.is_empty() {
                    replay.push(json!({"name": label, "install": before_the_press(&c, "#t"), "locators": verified, "wrong": []}));
                }
            }
        }
    }
    let (log, stats) = s.end().await;
    let (text, ok) = at_the_replay_point("boundary-target", &replay);
    print!("{text}");
    assert_eq!(settled(&log).len(), n);
    assert!(problems.is_empty() && ok, "{}", problems.join("\n"));
    assert_handlers_within_budget(&settled(&log), &stats);
}

/// Actions no press produced keep the rule before: a keyboard click, Enter in a field, a script's click.
#[tokio::test(flavor = "multi_thread")]
async fn actions_no_press_produced_keep_the_rule_before() {
    let server = Server::start(4644);
    let s = Session::start("boundary-nopress", &server).await;
    let enter = || async {
        for t in ["keyDown", "keyUp"] {
            s.page.call("Input.dispatchKeyEvent", json!({"type": t, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": if t == "keyDown" { "\r" } else { "" }})).await.unwrap();
        }
    };
    // A keyboard click on a button checked while the pointer rested on it, whose keydown changes the page.
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; document.querySelector('#t').addEventListener('keydown', e => e.currentTarget.append(document.createElement('span'))); return 1; }})()", serde_json::to_string(r#"<button id="t">Pay</button>"#).unwrap())).await;
    let (x, y) = s.page.centre_of("#t").await;
    s.page.hover_at(x, y).await;
    s.page.eval("document.querySelector('#t').focus(); 1").await;
    s.page.settle().await;
    enter().await;
    let key_click = s.actions(1).await.pop().unwrap();
    // Enter in a field checked while it had focus: the fill and the key press.
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; return 1; }})()", serde_json::to_string(r#"<form onsubmit="return false"><label>Search <input id="q"></label></form>"#).unwrap())).await;
    s.page.click_like_a_user("#q").await;
    s.page.call("Input.insertText", json!({"text": "lunch"})).await.unwrap();
    s.page.settle().await;
    enter().await;
    let both = s.actions(3).await;
    // A script's click on a button checked while the pointer rested on it.
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; return 1; }})()", serde_json::to_string(r#"<button id="t">Pay</button>"#).unwrap())).await;
    let (x, y) = s.page.centre_of("#t").await;
    s.page.hover_at(x, y).await;
    s.page.eval("document.querySelector('#t').click(); 1").await;
    let scripted = s.actions(4).await.pop().unwrap();
    for (what, a) in [("keyboard click, keydown changes the page", &key_click), ("Enter in a field: the fill", &both[1]), ("Enter in a field: the key press", &both[2]), ("a script's click", &scripted)] {
        println!("{what:<44} {:<14} {:<48} | {}", when(a), code(a).unwrap_or("-"), if reason(a).is_empty() { &a.ahead } else { reason(a) });
    }
    let (log, stats) = s.end().await;
    // The same results as before O3 (they were measured at 30f6772 with this test, before the change), except the
    // key press: after_action then, it is now verified by the field's check made again once typing rested
    // (mutation.rs, enter_after_typing_is_checked_as_typed).
    assert!(when(&key_click) == "after_action" && code(&key_click) == Some(PAY), "{:?} {:?}", key_click.resolution, code(&key_click));
    assert!(both[1].action == ActionKind::Fill && when(&both[1]) == "before_action" && code(&both[1]) == Some("getByRole('textbox', { name: 'Search' })"), "{:?}", both[1].resolution);
    assert!(both[2].action == ActionKind::Press && when(&both[2]) == "before_action" && code(&both[2]) == Some("getByRole('textbox', { name: 'Search' })") && both[2].ahead.is_empty(), "{:?} {}", both[2].resolution, both[2].ahead);
    assert!(when(&scripted) == "before_action" && code(&scripted) == Some(PAY), "{:?}", scripted.resolution);
    assert_handlers_within_budget(&settled(&log), &stats);
}

// ───────────────────────────── V8 ─────────────────────────────

/// How V8 presses `#t`.
#[derive(Clone, Copy, Debug)]
enum Gesture {
    /// Two presses with Chrome's click counts 1 and 2: each held `hold` ms, the second `gap` ms after the first.
    DoubleClick { hold: u64, gap: u64 },
    /// Pressed on `#t`, moved onto `#o` after `hold` ms, released there: Chrome clicks their common ancestor.
    Drag { hold: u64 },
    /// `Drag` with no hold, and while the button is held the page dispatches an untrusted pointer event of this type
    /// on `#t`. Chrome's own press is untouched by it.
    DragPastSynthetic(&'static str),
    /// A touch on `#t`, cancelled: `pointercancel`, and no click.
    TouchCancel,
    /// `#t` is draggable and is dragged away: Chrome cancels the press when the drag starts (`pointercancel`), and no
    /// pointer-up or click follows. (Playwright intercepts drags, and a drag it drives sends no `pointercancel`.)
    NativeDrag,
}
/// What the user does after the gesture, by keyboard only (no press).
#[derive(Clone, Copy)]
enum Then {
    Nothing,
    /// Focus `#t` and press Enter: a keyboard click.
    EnterOnTarget,
    /// Tab out of `#f`.
    TabOut,
    /// Focus `#f` again and type; the page adds a second "Note" field; Tab out of `#f`.
    RetypeThenTabOut,
}
/// One action V8 expects, and the page as it is where a replay resolves that action's target.
struct Step {
    want: Want,
    page: &'static str,
    target: &'static str,
    /// Locators that must not find the target alone on `page`.
    wrong: &'static [&'static str],
}
struct V8Case {
    name: &'static str,
    html: &'static str,
    script: &'static str,
    /// Focus `#f` and type into it first.
    field: bool,
    ways: &'static [Gesture],
    then: Then,
    steps: &'static [Step],
}
/// The page's own record of each gesture (main world): Chrome must have dispatched it as designed.
const EVENT_LOG: &str = "(() => { window.__ev = []; if (!window.__evOn) { window.__evOn = 1; for (const t of ['pointerdown', 'pointerup', 'pointercancel', 'click', 'dragstart']) addEventListener(t, e => __ev.push(t + ':' + (e.target.id || e.target.className || e.target.tagName.toLowerCase())), true); } return 1; })()";
const NOTE: &str = "getByRole('textbox', { name: 'Note' })";
const PAY_BUTTON: &str = r#"<button id="t">Pay</button>"#;
const GROUP: &str = r#"<div class="g" role="group" aria-label="Payment"><button id="t">Pay</button> <button id="o">Cancel</button></div>"#;
const GROUP_TWIN: &str = r#"<style>.pressed .twin{display:none}</style><div id="bar"><div class="g" role="group" aria-label="Payment"><button id="t">Pay</button> <button id="o">Cancel</button></div><div class="twin" role="group" aria-label="Payment">Payment</div></div>"#;
const NOTE_PAY: &str = r#"<label>Note <input id="f"></label> <button id="t">Pay</button>"#;
const NOTE_PAY_TWIN: &str = r#"<label>Note <input id="f"></label> <button id="t">Pay</button><label>Note <input id="twin"></label>"#;
const NOTE_DRAG: &str = r#"<label>Note <input id="f"></label> <div id="t" draggable="true" style="display:inline-block;width:80px;height:30px;background:#ccc">Move</div>"#;
const NOTE_DRAG_TWIN: &str = r#"<label>Note <input id="f"></label> <div id="t" draggable="true" style="display:inline-block;width:80px;height:30px;background:#ccc">Move</div><label>Note <input id="twin"></label>"#;
const GROUP_PAYMENT: &str = "getByRole('group', { name: 'Payment' })";
const ADD_TWIN_NOTE: &str =r#"document.body.insertAdjacentHTML('beforeend', '<label>Note <input id="twin"></label>')"#;
const DOUBLE: &[Gesture] = &[Gesture::DoubleClick { hold: 0, gap: 0 }, Gesture::DoubleClick { hold: 50, gap: 0 }, Gesture::DoubleClick { hold: 0, gap: 150 }];
const DRAGS: &[Gesture] = &[Gesture::Drag { hold: 0 }, Gesture::Drag { hold: 50 }];

const V8_CASES: &[V8Case] = &[
    V8Case { name: "V8 double click, a button that changes nothing", html: PAY_BUTTON, script: "", field: false, ways: DOUBLE, then: Then::Nothing,
             steps: &[Step { want: Want::Before, page: PAY_BUTTON, target: "#t", wrong: &[] },
                      Step { want: Want::Before, page: PAY_BUTTON, target: "#t", wrong: &[] }] },
    // Each click ends its own press: the second press begins on the page the first click made.
    V8Case { name: "V8 double click, the first click renames the button", html: PAY_BUTTON,
             script: "document.querySelector('#t').addEventListener('click', e => { if (e.currentTarget.textContent === 'Pay') e.currentTarget.textContent = 'Paid'; })",
             field: false, ways: DOUBLE, then: Then::Nothing,
             steps: &[Step { want: Want::Before, page: PAY_BUTTON, target: "#t", wrong: &[] },
                      Step { want: Want::BeforeOrAfter, page: r#"<button id="t">Paid</button>"#, target: "#t", wrong: &[PAY] }] },
    // V2 twice: each press renames the button at its mousedown, so the second press begins on "Saving…".
    V8Case { name: "V8 double click, the button renames itself at mousedown", html: r#"<button id="t">Save</button>"#, script: SAVE_RENAMES, field: false, ways: DOUBLE, then: Then::Nothing,
             steps: &[Step { want: Want::Unresolved(O3), page: r#"<button id="t">Save</button>"#, target: "#t", wrong: &[SAVING] },
                      Step { want: Want::AtPressOrUnresolved(O3), page: r#"<button id="t">Saving…</button>"#, target: "#t", wrong: &["getByRole('button', { name: 'Save' })"] }] },
    // Pressed on one button, released on its sibling: the click lands on the group that holds both, and is the
    // press's. Nothing changes from pointer-down to the queue check, so the queue verifies the group itself.
    V8Case { name: "V8 drag released on a sibling, nothing changes", html: GROUP, script: "", field: false, ways: DRAGS, then: Then::Nothing,
             steps: &[Step { want: Want::BeforeOrAfter, page: GROUP, target: "div.g", wrong: &[] }] },
    // The press hides a look-alike of that group: the page changed since pointer-down and nothing from before it was
    // checked for the group. A check made after pointer-down would verify a locator naming two groups before the press.
    V8Case { name: "V8 drag released on a sibling, the press hides a look-alike", html: GROUP_TWIN, script: PRESS_SHOWS_BAR, field: false, ways: DRAGS, then: Then::Nothing,
             steps: &[Step { want: Want::Unresolved(O3), page: GROUP_TWIN, target: "div.g", wrong: &[GROUP_PAYMENT] }] },
    // The same press, with an event the page dispatches while the button is held: an untrusted pointer event neither
    // ends the press nor begins one, so the click on the group is still the press's.
    V8Case { name: "V8 drag released on a sibling, the press hides a look-alike, a synthetic event during the press", html: GROUP_TWIN, script: PRESS_SHOWS_BAR, field: false,
             ways: &[Gesture::DragPastSynthetic("pointerup"), Gesture::DragPastSynthetic("pointercancel"), Gesture::DragPastSynthetic("pointerdown")], then: Then::Nothing,
             steps: &[Step { want: Want::Unresolved(O3), page: GROUP_TWIN, target: "div.g", wrong: &[GROUP_PAYMENT] }] },
    // A ripple only: the pressed button's press-start check still holds, but it was made for the button, so it never
    // verifies the group the click lands on.
    V8Case { name: "V8 drag released on a sibling, a ripple only", html: r#"<div class="g" role="group" aria-label="Payment"><button class="mui" id="t">Pay</button> <button class="mui" id="o">Cancel</button></div>"#,
             script: RIPPLE, field: false, ways: DRAGS, then: Then::Nothing,
             steps: &[Step { want: Want::Unresolved(O3), page: GROUP, target: "div.g", wrong: &[] }] },
    // A touch renames the button and is cancelled; a keyboard click follows. No press produced it.
    V8Case { name: "V8 a touch press cancelled, then a keyboard click", html: PAY_BUTTON,
             script: "document.querySelector('#t').addEventListener('pointerdown', e => { if (e.pointerType === 'touch') e.currentTarget.textContent = 'Send'; })",
             field: false, ways: &[Gesture::TouchCancel], then: Then::EnterOnTarget,
             steps: &[Step { want: Want::BeforeOrAfter, page: r#"<button id="t">Send</button>"#, target: "#t", wrong: &[PAY] }] },
    // A typed field keeps the focus through a touch that is cancelled; the touch adds a second "Note" field. Tab ends
    // the fill. No press produced it, so the check held when the touch began must not serve.
    V8Case { name: "V8 a typed field, a touch press cancelled, then Tab", html: NOTE_PAY,
             script: r#"document.querySelector('#t').addEventListener('pointerdown', e => { if (e.pointerType === 'touch') document.body.insertAdjacentHTML('beforeend', '<label>Note <input id="twin"></label>'); })"#,
             field: true, ways: &[Gesture::TouchCancel], then: Then::TabOut,
             steps: &[Step { want: Want::BeforeOrAfter, page: NOTE_PAY_TWIN, target: "#f", wrong: &[NOTE] }] },
    // A native drag: its mousedown blurs the typed field (a fill the press produced), and the drag then cancels the
    // press. The field is typed into again by the keyboard, a second "Note" field appears, and Tab ends the second
    // fill. No press produced that one, so the check held when the drag's press began must not serve.
    V8Case { name: "V8 a typed field, a native drag, then the field retyped and left", html: NOTE_DRAG, script: "", field: true, ways: &[Gesture::NativeDrag], then: Then::RetypeThenTabOut,
             steps: &[Step { want: Want::BeforeOrAfter, page: NOTE_DRAG, target: "#f", wrong: &[] },
                      Step { want: Want::BeforeOrAfter, page: NOTE_DRAG_TWIN, target: "#f", wrong: &[NOTE] }] },
];

async fn left(s: &Session, kind: &str, x: f64, y: f64, count: u32) {
    s.page.call("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": count})).await.unwrap();
}
async fn key(s: &Session, name: &str, vk: u32, text: &str) {
    let down = if text.is_empty() { "rawKeyDown" } else { "keyDown" };
    s.page.call("Input.dispatchKeyEvent", json!({"type": down, "key": name, "code": name, "windowsVirtualKeyCode": vk, "text": text})).await.unwrap();
    s.page.call("Input.dispatchKeyEvent", json!({"type": "keyUp", "key": name, "code": name, "windowsVirtualKeyCode": vk})).await.unwrap();
}
async fn gesture(s: &Session, how: Gesture, (x, y): (f64, f64)) {
    let wait = |ms: u64| tokio::time::sleep(Duration::from_millis(ms));
    match how {
        Gesture::DoubleClick { hold, gap } => {
            for count in [1, 2] {
                if count == 2 && gap > 0 {
                    wait(gap).await;
                }
                left(s, "mousePressed", x, y, count).await;
                if hold > 0 {
                    wait(hold).await;
                }
                left(s, "mouseReleased", x, y, count).await;
            }
        }
        Gesture::Drag { hold } => {
            let (ox, oy) = s.page.centre_of("#o").await;
            left(s, "mousePressed", x, y, 1).await;
            if hold > 0 {
                wait(hold).await;
            }
            left(s, "mouseMoved", ox, oy, 0).await;
            left(s, "mouseReleased", ox, oy, 1).await;
        }
        Gesture::DragPastSynthetic(kind) => {
            let (ox, oy) = s.page.centre_of("#o").await;
            left(s, "mousePressed", x, y, 1).await;
            s.page.eval(&format!("document.querySelector('#t').dispatchEvent(new PointerEvent('{kind}', {{ bubbles: true, button: 0, isPrimary: true, pointerId: 1, pointerType: 'mouse' }})); 1")).await;
            left(s, "mouseMoved", ox, oy, 0).await;
            left(s, "mouseReleased", ox, oy, 1).await;
        }
        Gesture::TouchCancel => {
            s.page.call("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [{"x": x, "y": y}]})).await.unwrap();
            s.page.call("Input.dispatchTouchEvent", json!({"type": "touchCancel", "touchPoints": []})).await.unwrap();
        }
        Gesture::NativeDrag => {
            left(s, "mousePressed", x, y, 1).await;
            for i in 1..=6 {
                left(s, "mouseMoved", x + 15.0 * i as f64, y + 10.0 * i as f64, 0).await;
            }
            left(s, "mouseReleased", x + 90.0, y + 60.0, 1).await;
        }
    }
}
async fn then(s: &Session, t: Then) {
    match t {
        Then::Nothing => {}
        Then::EnterOnTarget => {
            s.page.eval("document.querySelector('#t').focus(); 1").await;
            s.page.settle().await;
            key(s, "Enter", 13, "\r").await;
        }
        Then::TabOut => {
            s.page.settle().await;
            key(s, "Tab", 9, "").await;
        }
        Then::RetypeThenTabOut => {
            s.page.eval("document.querySelector('#f').focus(); 1").await;
            s.page.call("Input.insertText", json!({"text": " later"})).await.unwrap();
            s.page.eval(&format!("(() => {{ {ADD_TWIN_NOTE}; return 1; }})()")).await;
            s.page.settle().await;
            key(s, "Tab", 9, "").await;
        }
    }
}
/// The page as it is where a replay resolves an action, for the independent check: `window.__target` is its target.
fn page_at(page: &str, target: &str) -> String {
    format!("(() => {{ document.body.innerHTML = {}; window.__target = document.querySelector({}); return 1; }})()",
        serde_json::to_string(page).unwrap(), serde_json::to_string(target).unwrap())
}
/// Whether Chrome dispatched the gesture as designed, from the page's own record of it.
fn as_designed(how: Gesture, ev: &str) -> bool {
    let ev: Vec<&str> = ev.split(' ').filter(|e| !e.is_empty()).collect();
    let count = |x: &str| ev.iter().filter(|e| **e == x).count();
    let clicks = ev.iter().filter(|e| e.starts_with("click:")).count();
    match how {
        Gesture::DoubleClick { .. } => clicks == 2 && count("click:t") == 2,
        Gesture::Drag { .. } => clicks == 1 && count("click:g") == 1,
        // the synthetic event on `#t`, besides Chrome's own pointer-down there and pointer-up on `#o`
        Gesture::DragPastSynthetic(kind) => clicks == 1 && count("click:g") == 1 && count(&format!("{kind}:t")) == if kind == "pointerdown" { 2 } else { 1 } && count("pointerup:o") == 1,
        Gesture::TouchCancel => clicks == 0 && count("pointercancel:t") == 1,
        Gesture::NativeDrag => clicks == 0 && count("dragstart:t") == 1 && count("pointercancel:t") == 1 && !ev.iter().any(|e| e.starts_with("pointerup:")),
    }
}

/// V8: presses that do not end in one click on the pressed element, each pressed every way listed, in one recording.
/// Every action must be true of the page a replay resolves it on.
#[tokio::test(flavor = "multi_thread")]
async fn presses_that_do_not_end_in_one_click() {
    let server = Server::start(4645);
    let s = Session::start("boundary-v8", &server).await;
    let (mut n, mut problems, mut replay) = (0usize, Vec::<String>::new(), Vec::<Value>::new());
    for c in V8_CASES {
        for &how in c.ways {
            mouse(&s, "mouseMoved", 1.0, 1.0).await;
            s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; {}; return 1; }})()", serde_json::to_string(c.html).unwrap(), c.script)).await;
            s.page.eval(EVENT_LOG).await;
            if c.field {
                s.page.click_like_a_user("#f").await;
                s.page.call("Input.insertText", json!({"text": "lunch"})).await.unwrap();
                s.page.settle().await;
            }
            let at = s.page.centre_of("#t").await;
            mouse(&s, "mouseMoved", 1.0, 1.0).await;
            s.page.hover_at(at.0, at.1).await; // the pointer rests on `#t`: it is checked ahead
            s.page.eval("window.__ev = []; 1").await; // the gesture's own events only, not the field's click
            gesture(&s, how, at).await;
            let ev = s.page.eval("window.__ev.join(' ')").await;
            let ev = ev.as_str().unwrap_or("");
            if !as_designed(how, ev) {
                problems.push(format!("{} [{how:?}]: Chrome did not dispatch the gesture as designed: {ev}", c.name));
            }
            then(&s, c.then).await;
            let first = n;
            n += c.steps.len();
            s.actions(n).await;
            s.page.settle().await;
            let all = s.actions(n).await;
            if all.len() != n {
                problems.push(format!("{} [{how:?}]: {} actions, expected {}", c.name, all.len() - first, c.steps.len()));
                n = all.len();
                continue;
            }
            for (i, (a, st)) in all[first..n].iter().zip(c.steps).enumerate() {
                let label = format!("{} [{how:?}] action {}", c.name, i + 1);
                println!("{label:<100} {:<14} {:<48} | {}{}", when(a), code(a).unwrap_or("-"), if reason(a).is_empty() { "" } else { "reason: " }, if reason(a).is_empty() { &a.ahead } else { reason(a) });
                if !meets(a, st.want) {
                    problems.push(format!("{label}: want {:?}, got {:?} {:?} | ahead: {}", st.want, a.resolution, code(a), a.ahead));
                }
                let verified: Vec<&Locator> = a.locators.iter().filter(|l| l.verified()).collect();
                if !verified.is_empty() || !st.wrong.is_empty() {
                    replay.push(json!({"name": label, "install": page_at(st.page, st.target), "locators": verified, "wrong": st.wrong}));
                }
            }
        }
    }
    let (log, stats) = s.end().await;
    println!("boundary-v8: slowest capturing handler {:.2} ms; slowest intent handler, the press's work included, {:.2} ms; at the press {}", stats.capture_ms_max, stats.intent_ms_max, stats.locators_at_press);
    let (text, ok) = at_the_replay_point("boundary-v8", &replay);
    print!("{text}");
    assert_eq!(settled(&log).len(), n, "every gesture produced exactly the actions expected");
    assert!(problems.is_empty() && ok, "{} problem(s):\n{}\n{}", problems.len(), problems.join("\n"), if ok { "" } else { "and the page a replay resolves on disagrees (above)" });
    assert_handlers_within_budget(&settled(&log), &stats);
}
