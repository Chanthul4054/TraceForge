//! A30's press boundary (DAY8.md 4.4, DESIGN.md A30). A check made ahead that was still true when a trusted press
//! began verifies the click that ends that press and the change of the field the press takes the focus from, even
//! though the press then changes the page itself (Material UI's ripple). Each page below either makes a press
//! change the page the way Material UI does, or tries to get a locator verified that must not be.
mod common;
use common::{assert_handlers_within_budget, settled, Session};
use serde_json::json;
use std::time::Duration;
use tf_capture::testkit::Server;
use tf_model::*;

async fn install(s: &Session, html: &str, script: &str) {
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; {script}; return 1; }})()", serde_json::to_string(html).unwrap())).await;
}
/// The press: as the testkit's `press_at` (1–6 ms), or held for a person's length of time (O3, proposal section 8, V5).
async fn press_here(s: &Session, x: f64, y: f64, hold: Option<Duration>) {
    match hold {
        None => s.page.press_at(x, y).await,
        Some(h) => s.page.press_held(x, y, h).await,
    }
}
/// Point at `sel`, rest (its locator is checked ahead), press.
async fn user_press(s: &Session, sel: &str, hold: Option<Duration>) {
    let (x, y) = s.page.centre_of(sel).await;
    s.page.hover_at(x, y).await;
    press_here(s, x, y, hold).await;
}
async fn user_click(s: &Session, n: usize, sel: &str, hold: Option<Duration>) -> Action {
    user_press(s, sel, hold).await;
    s.actions(n).await.pop().unwrap()
}
fn at_press(a: &Action) -> bool {
    matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::AtPressStart, .. })
}
fn code(a: &Action) -> Option<&str> {
    a.locator().map(|l| l.code.as_str())
}
fn show(what: &str, a: &Action) {
    println!("{what:<40} {:?} {:?} text={:?} | {}", a.resolution, code(a), a.target.as_ref().map(|t| t.text.as_str()), a.ahead);
}
const PAY: &str = "getByRole('button', { name: 'Pay' })";
// Material UI's ripple, reduced: a textless span inserted at mousedown, its child's class changed at mouseup.
const RIPPLE: &str = "for (const b of document.querySelectorAll('.mui')) { b.addEventListener('mousedown', () => { const r = document.createElement('span'); r.className = 'ripple'; r.append(document.createElement('span')); b.append(r); }); b.addEventListener('mouseup', () => { const c = b.querySelector('.ripple span'); if (c) c.className = 'leaving'; }); }";

#[tokio::test(flavor = "multi_thread")]
async fn a_check_true_when_the_press_began_verifies_that_press_and_nothing_else() {
    cases(4631, "press", None).await;
}
/// The same cases, every press held 50 ms: the length of a person's press, long enough for the resolver to check
/// again during the press. Nothing it checks then may change these results (O3).
#[tokio::test(flavor = "multi_thread")]
async fn the_same_cases_with_presses_held_50_ms() {
    cases(4632, "press-50", Some(Duration::from_millis(50))).await;
}

async fn cases(port: u16, name: &str, hold: Option<Duration>) {
    let server = Server::start(port);
    let s = Session::start(name, &server).await;
    let mut n = 0;

    // 1. The ripple alone, as measured on the reference application: verified at the press.
    install(&s, r#"<button class="mui" id="t">Pay</button> <button class="mui">Cancel</button>"#, RIPPLE).await;
    n += 1;
    let a = user_click(&s, n, "#t", hold).await;
    show("1 ripple", &a);
    assert!(at_press(&a) && code(&a) == Some(PAY), "{:?} {}", a.resolution, a.ahead);
    assert!(a.ahead.starts_with("the press changed the page after the check"), "{}", a.ahead);

    // 2. The press reveals a second "Pay". Unique when the press began, which is when a replay resolves it
    //    (DAY8.md 4.2): verified at the press. This is the meaning A30 gives "verified", recorded as such.
    install(&s, r#"<style>.twin{display:none} .pressed .twin{display:inline-block}</style><div id="bar"><button class="mui" id="t">Pay</button><button class="twin">Pay</button></div>"#,
        &format!("{RIPPLE}; document.querySelector('#t').addEventListener('mousedown', () => document.querySelector('#bar').classList.add('pressed'))")).await;
    n += 1;
    let a = user_click(&s, n, "#t", hold).await;
    show("2 press reveals a twin", &a);
    assert!(at_press(&a) && code(&a) == Some(PAY) && a.locator().unwrap().matches == 1, "{:?}", a.resolution);

    // 3. The press renames its own target: the evidence at the click is not what the locator was checked on.
    install(&s, r#"<button class="mui" id="t">Pay</button>"#, &format!("{RIPPLE}; document.querySelector('#t').addEventListener('mousedown', e => e.currentTarget.firstChild.data = 'Paying')")).await;
    n += 1;
    let a = user_click(&s, n, "#t", hold).await;
    show("3 press renames the target", &a);
    assert!(!at_press(&a) && code(&a) != Some(PAY), "{:?} {:?}", a.resolution, code(&a));

    // 4. The page changes after the check and before the press: the check is void, as today.
    install(&s, r#"<style>.twin{display:none} .shown .twin{display:inline-block}</style><div id="bar"><button class="mui" id="t">Pay</button><button class="twin">Pay</button></div>"#, RIPPLE).await;
    let (x, y) = s.page.centre_of("#t").await;
    s.page.hover_at(x, y).await;
    s.page.eval("document.querySelector('#bar').classList.add('shown'); document.body.append(document.createElement('i')); 1").await;
    press_here(&s, x, y, hold).await;
    n += 1;
    let a = s.actions(n).await.pop().unwrap();
    show("4 change before the press", &a);
    // The check made before the change can never serve. A fresh check of the changed page may, if the resolver's
    // re-check (30 ms quiet) ran before the press arrived: then it describes the page the press began on.
    assert!(code(&a) != Some(PAY), "{:?} {:?}", a.resolution, code(&a));

    // 5. A keyboard click after the pointer rested on the button, whose keydown changes the page: no press.
    install(&s, r#"<button class="mui" id="t">Pay</button>"#, &format!("{RIPPLE}; document.querySelector('#t').addEventListener('keydown', e => e.currentTarget.append(document.createElement('span')))")).await;
    let (x, y) = s.page.centre_of("#t").await;
    s.page.hover_at(x, y).await;
    s.page.eval("document.querySelector('#t').focus(); 1").await;
    s.page.settle().await;
    for t in ["keyDown", "keyUp"] {
        s.page.call("Input.dispatchKeyEvent", json!({"type": t, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": if t == "keyDown" { "\r" } else { "" }})).await.unwrap();
    }
    n += 1;
    let a = s.actions(n).await.pop().unwrap();
    show("5 keyboard click", &a);
    assert!(!at_press(&a), "{:?}", a.resolution);

    // 6. Pressed on one button, released on another: the click goes to their common ancestor.
    install(&s, r#"<div id="row"><button class="mui" id="a">Pay</button> <button class="mui" id="b">Cancel</button></div>"#, RIPPLE).await;
    let (ax, ay) = s.page.centre_of("#a").await;
    let (bx, by) = s.page.centre_of("#b").await;
    s.page.hover_at(ax, ay).await;
    s.page.call("Input.dispatchMouseEvent", json!({"type": "mousePressed", "x": ax, "y": ay, "button": "left", "clickCount": 1})).await.unwrap();
    s.page.call("Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": bx, "y": by, "button": "left"})).await.unwrap();
    s.page.call("Input.dispatchMouseEvent", json!({"type": "mouseReleased", "x": bx, "y": by, "button": "left", "clickCount": 1})).await.unwrap();
    n += 1;
    let a = s.actions(n).await.pop().unwrap();
    show("6 pressed on one, released on another", &a);
    assert!(!at_press(&a), "{:?}", a.resolution);

    // 7. The press replaces its target with a copy (a re-render with a new key). Chrome dispatched no click at all
    //    when this was measured; whatever it does, nothing may be verified at the press.
    install(&s, r#"<div id="w"><button class="mui" id="t">Pay</button></div>"#, "window.__c = 0; document.addEventListener('click', () => window.__c++, true); document.querySelector('#t').addEventListener('mousedown', e => { const c = e.currentTarget.cloneNode(true); e.currentTarget.replaceWith(c); })").await;
    user_press(&s, "#t", hold).await;
    s.page.settle().await;
    let clicks = s.page.eval("window.__c").await.as_u64().unwrap();
    println!("7 press replaces the target: clicks dispatched {clicks}");
    for _ in 0..clicks {
        n += 1;
        let a = s.actions(n).await.pop().unwrap();
        show("7 press replaces the target", &a);
        assert!(!at_press(&a), "{:?}", a.resolution);
    }

    // 8. A checkbox in a label, Material UI style: the input under a ripple.
    install(&s, r#"<label class="mui"><input type="checkbox" id="c"> Accept the terms</label>"#, RIPPLE).await;
    n += 1;
    let a = user_click(&s, n, "#c", hold).await;
    show("8 checkbox with a ripple", &a);
    assert!(at_press(&a) && code(&a) == Some("getByRole('checkbox', { name: 'Accept the terms' })"), "{:?} {:?}", a.resolution, code(&a));

    // 9. A field typed into, then a press elsewhere that blurs it: its change event happens inside the press.
    install(&s, r#"<label>Note <input id="f"></label> <button class="mui" id="t">Save</button>"#, RIPPLE).await;
    s.page.click_like_a_user("#f").await;
    s.page.call("Input.insertText", json!({"text": "lunch"})).await.unwrap();
    s.page.settle().await;
    user_press(&s, "#t", hold).await;
    n += 2;
    let both = s.actions(n).await;
    let (fill, click) = (&both[n - 2], &both[n - 1]);
    show("9 fill ended by the press", fill);
    show("9 the press's click", click);
    assert!(fill.action == ActionKind::Fill && at_press(fill) && code(fill) == Some("getByRole('textbox', { name: 'Note' })"), "{:?} {:?}", fill.resolution, code(fill));
    assert!(at_press(click) && code(click) == Some("getByRole('button', { name: 'Save' })"), "{:?}", click.resolution);

    // 10. A script clicks the pressed button from its own pointer-up handler: that click is not the press's.
    //     The trusted click that ends the press still is.
    install(&s, r#"<button class="mui" id="t">Pay</button>"#, &format!("{RIPPLE}; document.querySelector('#t').addEventListener('pointerup', e => e.currentTarget.click())")).await;
    user_press(&s, "#t", hold).await;
    n += 2;
    let both = s.actions(n).await;
    let (scripted, trusted) = (&both[n - 2], &both[n - 1]);
    show("10 scripted click inside the press", scripted);
    show("10 the press's own click", trusted);
    assert!(!at_press(scripted), "{:?}", scripted.resolution);
    assert!(at_press(trusted) && code(trusted) == Some(PAY), "{:?}", trusted.resolution);

    // 11. Control: a press that changes nothing is verified before the action, as today.
    install(&s, r#"<button id="t">Pay</button>"#, "").await;
    n += 1;
    let a = user_click(&s, n, "#t", hold).await;
    show("11 press with no effect", &a);
    assert!(matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }) && a.ahead.is_empty(), "{:?} {}", a.resolution, a.ahead);

    let (log, stats) = s.end().await;
    assert_handlers_within_budget(&settled(&log), &stats);
    let worst = settled(&log).iter().filter_map(|a| a.capture_ms).fold(0f32, f32::max);
    println!("slowest capturing handler {worst:.2} ms; slowest intent handler, the press's work included, {:.2} ms; at the press {}", stats.intent_ms_max, stats.locators_at_press);
    assert_eq!(stats.locators_at_press, 6, "cases 1, 2, 8, 9 (twice) and 10");
}
