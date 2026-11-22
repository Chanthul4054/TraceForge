//! Day 2 increment 2: select, checkbox, radio, Enter-to-submit and navigation by link.
//! Each is recorded once, in order, and keeps the dispatch evidence attribution relies on.
mod common;
use common::Session;
use serde_json::json;
use std::time::Duration;
use tf_capture::network::Captured;
use tf_capture::testkit::{Page, Server};
use tf_model::*;

fn records(log: Vec<Captured>) -> Vec<Record> {
    log.into_iter().enumerate().map(|(i, c)| Record { seq: i as u64 + 1, wall_ms: c.wall_ms, event: c.event }).collect()
}
fn cause(url: &str) -> Option<&str> {
    url.split(['?', '&']).find_map(|kv| kv.strip_prefix("cause="))
}
async fn install(p: &Page, html: &str, script: &str) {
    p.eval(&format!("(() => {{ document.body.innerHTML = {}; window.hit = c => fetch('/api/echo?cause=' + c).then(r => r.text()).then(() => {{ window.__done = (window.__done || 0) + 1; }}); {script}; return 1; }})()", serde_json::to_string(html).unwrap())).await;
}
/// A real key press. `text` makes Chrome also send the character (needed for Enter to submit a form).
async fn key(p: &Page, key: &str, vk: u32, text: Option<&str>) {
    let mut down = json!({"type": if text.is_some() { "keyDown" } else { "rawKeyDown" }, "key": key, "code": key, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk});
    if let Some(t) = text {
        down["text"] = json!(t);
    }
    p.call("Input.dispatchKeyEvent", down).await.unwrap();
    p.call("Input.dispatchKeyEvent", json!({"type": "keyUp", "key": key, "code": key, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk})).await.unwrap();
}
async fn requests_done(p: &Page, n: u32) {
    p.wait_for(&format!("(window.__done || 0) >= {n}")).await;
}

const FORM: &str = r#"
<select id="colour" name="colour"><option value="r">Red</option><option value="g">Green</option><option value="b">Blue</option></select>
<p><label><input type="checkbox" id="news" name="news"> <span id="news-text">Newsletter</span></label></p>
<p><input type="radio" name="plan" id="plan-a" value="a" checked><label for="plan-a">Plan A</label>
   <input type="radio" name="plan" id="plan-b" value="b"><label for="plan-b" id="plan-b-label">Plan B</label></p>
<form id="f"><input id="q" name="q" aria-label="Search"><button id="go" type="submit">Search now</button></form>
<form id="g"><input id="solo" name="solo" aria-label="Quick add"></form>"#;
const HANDLERS: &str = r#"
const $ = id => document.getElementById(id); let n = 0;
$('colour').addEventListener('change', () => hit('select'));
$('news').addEventListener('click', () => hit('toggle-click-' + $('news').checked));
$('news').addEventListener('change', () => hit('toggle-change-' + $('news').checked));
$('plan-b').addEventListener('change', () => hit('radio'));
$('f').addEventListener('submit', e => { e.preventDefault(); hit('submit-f-' + (++n)); });
$('g').addEventListener('submit', e => { e.preventDefault(); hit('submit-g'); });"#;

#[tokio::test(flavor = "multi_thread")]
async fn each_action_kind_is_recorded_once_in_order_with_its_dispatch_evidence() {
    let server = Server::start(4473);
    let s = Session::start("actions", &server).await;
    let p = &s.page;
    install(p, FORM, HANDLERS).await;

    // 1. Select by keyboard, the way Chrome on Windows changes a closed select. Focus arrives by Tab, as a
    //    person's does: `focus()` from a script in a window without focus fires no focusin (see the test below).
    key(p, "Tab", 9, None).await;
    p.wait_for("document.activeElement.id === 'colour'").await;
    p.settle().await;
    key(p, "ArrowDown", 40, None).await;
    requests_done(p, 1).await;
    // 2. Checkbox through its label text, then directly: check, then uncheck.
    p.click_like_a_user("#news-text").await;
    requests_done(p, 3).await;
    p.click_like_a_user("#news").await;
    requests_done(p, 5).await;
    // 3. Radio through a separate label.
    p.click_like_a_user("#plan-b-label").await;
    requests_done(p, 6).await;
    // 4. Type and press Enter in a form with a submit button (the browser clicks that button itself).
    p.type_into("#q", "shoes").await;
    p.settle().await;
    key(p, "Enter", 13, Some("\r")).await;
    requests_done(p, 7).await;
    // 5. The same form submitted with a click on its button.
    p.click_like_a_user("#go").await;
    requests_done(p, 8).await;
    // 6. Enter in a form with no button.
    p.type_into("#solo", "milk").await;
    p.settle().await;
    key(p, "Enter", 13, Some("\r")).await;
    requests_done(p, 9).await;

    let (log, stats) = s.end().await;
    assert_eq!(stats.rejected_page_messages, 0);
    common::assert_handlers_within_budget(&common::settled(&log), &stats);
    let merged = common::settled(&log);
    let mut recs = records(log);
    tf_analyze::attribute(&mut recs);
    // Each action with its locator result, as finalisation leaves it.
    let actions: Vec<(u64, &Action)> = recs.iter().filter_map(|r| match &r.event { Event::Action(a) => Some((r.seq, merged.iter().find(|m| m.id == a.id).unwrap())), _ => None }).collect();
    for (seq, a) in &actions {
        println!("seq {seq:>2}  {:<8} {:<8} {:<48} {:?} {}", format!("{:?}", a.action), a.value.as_deref().unwrap_or("-"), a.locator().map_or("(no verified locator)", |l| l.code.as_str()), a.resolution, a.ahead);
    }
    assert!(matches!(actions[0].1.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }), "a select reached by keyboard is checked while it has focus: {:?}", actions[0].1.resolution);
    use ActionKind::*;
    let got: Vec<(ActionKind, Option<&str>, &str)> = actions.iter().map(|(_, a)| (a.action, a.value.as_deref(), a.locator().expect("verified locator").code.as_str())).collect();
    assert_eq!(got, vec![
        (Select, Some("g"), "locator('#colour')"),
        (Check, None, "getByRole('checkbox', { name: 'Newsletter' })"),
        (Uncheck, None, "getByRole('checkbox', { name: 'Newsletter' })"),
        (Check, None, "getByRole('radio', { name: 'Plan B' })"),
        (Fill, Some("shoes"), "getByRole('textbox', { name: 'Search' })"),
        (Press, Some("Enter"), "getByRole('textbox', { name: 'Search' })"),
        (Click, None, "getByRole('button', { name: 'Search now' })"),
        (Fill, Some("milk"), "getByRole('textbox', { name: 'Quick add' })"),
        (Press, Some("Enter"), "getByRole('textbox', { name: 'Quick add' })"),
    ], "each action once, in the order a replay must perform them");

    // Every request was issued while the browser was dispatching one action or its direct continuation.
    let seq_of = |i: usize| actions[i].0;
    let expect = [("select", 0), ("toggle-click-true", 1), ("toggle-change-true", 1), ("toggle-click-false", 2), ("toggle-change-false", 2),
                  ("radio", 3), ("submit-f-1", 5), ("submit-f-2", 6), ("submit-g", 8)];
    for (c, action) in expect {
        let e = recs.iter().find_map(|r| match &r.event { Event::Exchange(e) if cause(&e.url) == Some(c) => Some(e), _ => None }).unwrap_or_else(|| panic!("no request {c}"));
        println!("{c:<20} -> {:?}", e.attribution);
        assert!(matches!(e.attribution, Attribution::Action { action_seq, basis: Basis::Sync, .. } if action_seq == seq_of(action)), "{c}: {:?} (expected action seq {})", e.attribution, seq_of(action));
    }
    assert!(!recs.iter().any(|r| matches!(r.event, Event::Warning { code: WarningCode::LocatorUnverified | WarningCode::UnsupportedFeature, .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn link_navigation_is_one_click_followed_by_the_navigation() {
    let server = Server::start(4474);
    let s = Session::start("actions-link", &server).await;
    install(&s.page, r#"<a id="next" href="/?page=2">Next page</a>"#, "").await;
    s.page.eval("window.__old = 1").await;
    s.page.click_like_a_user("#next").await;
    s.page.wait_for("!window.__old && document.readyState==='complete' && location.search==='?page=2'").await;
    let (log, _) = s.end().await;
    let flow: Vec<String> = log.iter().filter_map(|c| match &c.event {
        Event::Action(a) => Some(format!("{:?} {}", a.action, a.locator().map_or("?", |l| l.code.as_str()))),
        Event::Navigation { url } => Some(format!("navigation {}", url.rsplit('/').next().unwrap())),
        _ => None,
    }).collect();
    println!("{flow:?}");
    assert_eq!(flow, vec!["navigation ".to_string(), "Click getByRole('link', { name: 'Next page' })".to_string(), "navigation ?page=2".to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn interactions_that_are_not_recorded_are_flagged() {
    let server = Server::start(4475);
    let s = Session::start("actions-unsupported", &server).await;
    let p = &s.page;
    install(p, r#"<select id="many" multiple><option>One</option><option>Two</option></select><input type="file" id="file">"#, "").await;
    p.eval("document.getElementById('many').focus(); 1").await;
    key(p, "ArrowDown", 40, None).await;
    p.eval("document.getElementById('file').dispatchEvent(new Event('change', {bubbles: true})); 1").await;
    for what in ["multi-select", "file upload"] {
        let w = s.wait_event(Duration::from_secs(3), |e| matches!(e, Event::Warning { code: WarningCode::UnsupportedFeature, detail } if detail == what)).await;
        assert!(w.is_some(), "{what} must be flagged");
    }
    let (log, _) = s.end().await;
    assert!(!log.iter().any(|c| matches!(c.event, Event::Action(_))), "nothing half-recorded");
}

/// A submit that is NOT the browser's continuation of a click must not inherit that click's evidence:
/// here the click is cancelled and a timer submits the form 300 ms later.
#[tokio::test(flavor = "multi_thread")]
async fn later_submit_by_a_script_is_not_credited_to_the_earlier_click() {
    let server = Server::start(4476);
    let s = Session::start("actions-stale", &server).await;
    let p = &s.page;
    install(p, r#"<form id="f"><button id="go" type="submit">Send</button></form>"#,
            "const f = document.getElementById('f'), b = document.getElementById('go'); b.addEventListener('click', e => { e.preventDefault(); setTimeout(() => f.requestSubmit(b), 300); }); f.addEventListener('submit', e => { e.preventDefault(); hit('late'); });").await;
    p.click("#go").await;
    requests_done(p, 1).await;
    let (log, _) = s.end().await;
    let mut recs = records(log);
    tf_analyze::attribute(&mut recs);
    let e = recs.iter().find_map(|r| match &r.event { Event::Exchange(e) if cause(&e.url) == Some("late") => Some(e), _ => None }).unwrap();
    println!("late submit -> {:?}", e.attribution);
    assert!(!matches!(e.attribution, Attribution::Action { basis: Basis::Sync, .. }), "{:?}", e.attribution);
}

/// Why a `<select>` changed by keyboard was once reported as verified after the action. The cause was the test:
/// `focus()` from a script in a window that does not have focus fires no `focusin`, so the recorder had no
/// signal to check the select ahead; the first key press then focuses the page and `focusin` arrives immediately
/// before `keydown`, `input` and `change`. With focus arriving as a person's does, the check runs first.
#[tokio::test(flavor = "multi_thread")]
async fn keyboard_select_event_sequence() {
    let server = Server::start(4506);
    let s = Session::start("actions-select", &server).await;
    let p = &s.page;
    const PAGE: &str = r#"<select id="colour"><option value="r">Red</option><option value="g">Green</option><option value="b">Blue</option></select>"#;
    const LOG: &str = "window.__ev = []; if (!window.__logging) { window.__logging = 1; for (const t of ['focusin', 'keydown', 'input', 'change']) window.addEventListener(t, e => window.__ev.push(t + ':' + (e.target.id || e.target.nodeName) + (t === 'keydown' ? ':' + e.key : '')), true); }";
    let events = || async { serde_json::from_value::<Vec<String>>(p.eval("window.__ev").await).unwrap() };

    // The artifact: no focusin until the key arrives, so nothing could be checked ahead. Still never a guess.
    install(p, PAGE, LOG).await;
    p.eval("document.getElementById('colour').focus(); 1").await;
    assert_eq!((p.eval("document.hasFocus()").await, events().await), (json!(false), vec![]), "a script's focus() in a window without focus is silent");
    p.settle().await;
    key(p, "ArrowDown", 40, None).await;
    let a = s.actions(1).await.pop().unwrap();
    println!("focus() from a script: {:?} -> {:?} ({})", events().await, a.resolution, a.ahead);
    assert_eq!(events().await, ["focusin:colour", "keydown:colour:ArrowDown", "input:colour", "change:colour"]);
    assert_eq!((a.action, a.value.as_deref()), (ActionKind::Select, Some("g")));
    assert!(!a.ahead.is_empty() && !matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }), "{:?}", a.resolution);
    assert!(a.locator().is_none_or(|l| l.code == "locator('#colour')"));

    // As a person does it: focus is already in the select and the recorder has had its pause.
    p.settle().await;
    p.eval("window.__ev = []; 1").await;
    key(p, "ArrowDown", 40, None).await;
    let a = s.actions(2).await.pop().unwrap();
    println!("focus already there:   {:?} -> {:?}", events().await, a.resolution);
    assert_eq!(events().await, ["keydown:colour:ArrowDown", "input:colour", "change:colour"]);
    assert_eq!((a.action, a.value.as_deref(), a.locator().map(|l| l.code.as_str())), (ActionKind::Select, Some("b"), Some("locator('#colour')")));
    assert!(matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }) && a.ahead.is_empty(), "{:?} {}", a.resolution, a.ahead);
    let (log, stats) = s.end().await;
    common::assert_handlers_within_budget(&common::settled(&log), &stats);
}
