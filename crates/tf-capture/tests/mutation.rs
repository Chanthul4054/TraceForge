//! Changes to the page that a mutation observer on the document does not report: properties, style, shadow
//! roots. A locator checked before such a change must not be handed to an action that happens after it.
//!
//! Each test checks an element ahead (the pointer rests on it, or focus is in it), changes the page behind the
//! recorder's back, then acts. `gap_` tests assert a change that is NOT detected, so the boundary is on record
//! and a later fix shows up as a failing test.
mod common;
use common::{assert_handlers_within_budget, settled, Session};
use serde_json::json;
use tf_capture::capture::Resolver;
use tf_capture::testkit::Server;
use tf_model::*;

async fn install(s: &Session, html: &str, script: &str) {
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; {script}; return 1; }})()", serde_json::to_string(html).unwrap())).await;
}
/// Rest the pointer on `selector` (its locator is then checked ahead), run `change` in the page, click.
async fn rest_change_click(s: &Session, selector: &str, change: &str, n: usize) -> Action {
    let (x, y) = s.page.centre_of(selector).await;
    s.page.hover_at(x, y).await;
    s.page.eval(&format!("(() => {{ {change}; return 1; }})()")).await;
    s.page.press_at(x, y).await;
    s.actions(n).await.pop().unwrap()
}
fn before(a: &Action) -> bool {
    matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. })
}
fn show(what: &str, a: &Action) {
    println!("{what:<58} {:?} {:?} | {}", a.resolution, a.locator().map(|l| l.code.as_str()), a.ahead);
}
async fn finish(s: Session) {
    let (log, stats) = s.end().await;
    assert_handlers_within_budget(&settled(&log), &stats);
}

#[tokio::test(flavor = "multi_thread")]
async fn input_value_property_changes() {
    let server = Server::start(4500);
    let s = Session::start("mut-value", &server).await;
    // Checked ahead while focused; a script then sets `value` (a property: no mutation record); Enter is pressed.
    install(&s, r#"<form onsubmit="return false"><input id="q" aria-label="Search"></form>"#, "").await;
    s.page.click_like_a_user("#q").await;
    s.page.settle().await;
    s.page.eval("document.getElementById('q').value = 'set by a script'; 1").await;
    for t in ["keyDown", "keyUp"] {
        s.page.call("Input.dispatchKeyEvent", json!({"type": t, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": if t == "keyDown" { "\r" } else { "" }})).await.unwrap();
    }
    let press = s.actions(1).await.pop().unwrap();
    show("value set by a script between the check and Enter:", &press);
    assert!(!before(&press) && press.ahead.contains("target changed since (value)"), "{:?} {}", press.resolution, press.ahead);

    // Nothing checked ahead; the change handler empties the field (as an "add item" form does) before the check.
    install(&s, r#"<input id="item" aria-label="Item">"#, "document.getElementById('item').addEventListener('change', e => { e.target.value = ''; })").await;
    s.page.eval("(() => { const i = document.getElementById('item'); i.value = 'milk'; i.dispatchEvent(new Event('change', {bubbles: true})); return 1; })()").await;
    let fill = s.actions(2).await.pop().unwrap();
    show("value cleared by the page's own handler before the check:", &fill);
    assert!(matches!(&fill.resolution, Resolution::Unresolved { reason } if reason.contains("target changed") && reason.contains("value")), "{:?}", fill.resolution);
    assert_eq!(fill.value.as_deref(), Some("milk"), "what was typed is still recorded");
    finish(s).await;
}

/// Focus `#tags` (it is checked ahead), type, wait for the recorder if `settle`, run `change`, press Enter: the
/// fill and the key press.
async fn type_then_enter(s: &Session, script: &str, settle: bool, change: &str, n: usize) -> (Action, Action) {
    install(s, r#"<input id="tags" aria-label="Tags"><div class="tag-list"></div>"#, script).await;
    // Not `hover_at`, which waits for the recorder: with a long rest it would wait out the rest.
    let (x, y) = s.page.centre_of("#tags").await;
    s.page.call("Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "button": "none"})).await.unwrap();
    s.page.press_at(x, y).await;
    s.page.settle().await;
    s.page.call("Input.insertText", json!({"text": "tf-ref"})).await.unwrap();
    if settle { s.page.settle().await; }
    s.page.eval(&format!("(() => {{ {change}; return 1; }})()")).await;
    for t in ["keyDown", "keyUp"] {
        s.page.call("Input.dispatchKeyEvent", json!({"type": t, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": if t == "keyDown" { "\r" } else { "" }})).await.unwrap();
    }
    let mut a = s.actions(n).await;
    let press = a.pop().unwrap();
    (a.pop().unwrap(), press)
}
fn unresolved(a: &Action) -> &str {
    match &a.resolution { Resolution::Unresolved { reason } => reason, _ => "" }
}

/// C1 record 42: Enter in a field typed into since its check. A replay presses Enter on the field as the typing left
/// it, and typing changes only the field's value, which no mutation record shows: the field is checked again once
/// typing rests, and only that check can verify the key press. With no such check (the rest outlasts the test), or
/// with the field changed after it, the key press keeps the rule before.
#[tokio::test(flavor = "multi_thread")]
async fn enter_after_typing_is_checked_as_typed() {
    // As the C1 editor does: Enter adds the typed tag beside the field and empties it.
    const ADDS_TAG: &str = "document.getElementById('tags').addEventListener('keypress', e => { if (e.key !== 'Enter') return; e.preventDefault(); \
        const t = document.createElement('span'); t.textContent = e.target.value; document.querySelector('.tag-list').append(t); e.target.value = ''; })";
    // Enter replaces the field with a new one.
    const REPLACES: &str = "document.getElementById('tags').addEventListener('keypress', e => { if (e.key !== 'Enter') return; e.preventDefault(); \
        const n = document.createElement('input'); n.id = 'tags'; n.setAttribute('aria-label', 'Tags'); e.target.replaceWith(n); n.focus(); })";
    const TAGS: Option<&str> = Some("getByRole('textbox', { name: 'Tags' })");
    let server = Server::start(4509);
    let s = Session::start("mut-typed", &server).await;
    let (fill, press) = type_then_enter(&s, ADDS_TAG, true, "", 2).await;
    show("typed, paused, Enter adds a tag: the fill", &fill);
    show("typed, paused, Enter adds a tag: the key press", &press);
    assert!(before(&fill) && fill.locator().map(|l| l.code.as_str()) == TAGS, "{:?}", fill.resolution);
    assert!(before(&press) && press.locator().map(|l| l.code.as_str()) == TAGS && press.ahead.is_empty(), "{:?} {}", press.resolution, press.ahead);
    // What Enter then does to the page is after the moment a replay resolves the field: a replaced field too.
    let (_, press) = type_then_enter(&s, REPLACES, true, "", 4).await;
    show("typed, paused, Enter replaces the field: the key press", &press);
    assert!(before(&press) && press.locator().map(|l| l.code.as_str()) == TAGS, "{:?}", press.resolution);
    // The field's value set by a script after the new check: that check no longer describes the field.
    let (_, press) = type_then_enter(&s, ADDS_TAG, true, "document.getElementById('tags').value = 'TF-REF'", 6).await;
    show("typed, paused, value set by a script, Enter: the key press", &press);
    assert!(!before(&press) && press.ahead.contains("target changed since (value)") && unresolved(&press) == "the page changed before the target could be verified", "{:?} {}", press.resolution, press.ahead);
    finish(s).await;

    // Enter before typing rests: the only check is from before typing, as in the C1 recording.
    let s = Session::start_with("mut-typed-norest", &server, Resolver { speculate: true, rest_ms: 60_000 }).await;
    let (fill, press) = type_then_enter(&s, ADDS_TAG, false, "", 2).await;
    show("typed, no rest, Enter adds a tag: the fill", &fill);
    show("typed, no rest, Enter adds a tag: the key press", &press);
    assert!(before(&fill) && fill.locator().map(|l| l.code.as_str()) == TAGS, "{:?}", fill.resolution);
    assert!(press.ahead.contains("target changed since (value)") && unresolved(&press) == "the page changed before the target could be verified", "{:?} {}", press.resolution, press.ahead);
    let (_, press) = type_then_enter(&s, REPLACES, false, "", 4).await;
    show("typed, no rest, Enter replaces the field: the key press", &press);
    assert!(press.ahead.contains("target changed since (value)") && unresolved(&press) == "the target was removed before it could be verified", "{:?} {}", press.resolution, press.ahead);
    finish(s).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn checkbox_and_radio_checked_property_changes() {
    let server = Server::start(4501);
    let s = Session::start("mut-checked", &server).await;
    // An ordinary click on a checkbox that nothing else touched is still served by the check made ahead:
    // the click's own flip of `checked` is not a change behind the recorder's back.
    install(&s, r#"<label><input type="checkbox" id="c"> Remember me</label>"#, "").await;
    let plain = rest_change_click(&s, "#c", "", 1).await;
    show("checkbox, nothing changed:", &plain);
    assert!(before(&plain) && plain.action == ActionKind::Check);

    // Checked ahead while unchecked; a script ticks it (a property: no mutation record); the user then clicks.
    install(&s, r#"<label><input type="checkbox" id="c"> Remember me</label>"#, "").await;
    let flipped = rest_change_click(&s, "#c", "document.getElementById('c').checked = true", 2).await;
    show("checkbox ticked by a script between the check and the click:", &flipped);
    assert!(!before(&flipped) && flipped.ahead.contains("target changed since (checked)"), "{:?} {}", flipped.resolution, flipped.ahead);
    assert_eq!(flipped.action, ActionKind::Uncheck, "and the action is what the user's click really did");

    // Radio, nothing checked ahead: the page's handler un-ticks it again before the check.
    install(&s, r#"<input type="radio" name="p" id="r" aria-label="Plan B">"#, "document.getElementById('r').addEventListener('click', e => { setTimeout(() => { e.target.checked = false; }, 0); })").await;
    s.page.eval("document.getElementById('r').click(); 1").await;
    let radio = s.actions(3).await.pop().unwrap();
    show("radio un-ticked by the page before the check:", &radio);
    assert!(matches!(&radio.resolution, Resolution::Unresolved { reason } if reason.contains("target changed") && reason.contains("checked")) || radio.resolution_is_after(), "{:?}", radio.resolution);
    finish(s).await;
}

trait After { fn resolution_is_after(&self) -> bool; }
impl After for Action {
    /// The check won the race against the page's timer: it saw the radio still ticked, exactly as at the action.
    fn resolution_is_after(&self) -> bool {
        matches!(self.resolution, Resolution::Verified { when: ResolvedWhen::AfterAction, .. })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn style_only_changes() {
    let server = Server::start(4502);
    let s = Session::start("mut-style", &server).await;
    const PAGE: &str = r#"<style id="sheet">#twin { display: none }</style><button id="save">Save</button> <button id="twin">Save</button>"#;
    // A rule is removed and a hidden look-alike appears: the locator checked ahead now matches two elements.
    install(&s, PAGE, "").await;
    let revealed = rest_change_click(&s, "#save", "document.getElementById('sheet').sheet.deleteRule(0)", 1).await;
    show("look-alike revealed by deleting a rule:", &revealed);
    assert!(!before(&revealed) && revealed.ahead.contains("style sheets"), "{:?} {}", revealed.resolution, revealed.ahead);
    if let Some(l) = revealed.locator() {
        assert_ne!(l.code, "getByRole('button', { name: 'Save' })", "a locator verified afterwards must tell the two apart");
    }

    // A look-alike is revealed by its own inline style or by a class: these are attributes, so they are reported.
    for (n, what, change) in [(2, "look-alike revealed by an inline style:", "document.getElementById('twin').style.display = 'inline-block'"),
                              (3, "look-alike revealed by a class on <body>:", "document.getElementById('sheet').sheet.insertRule('.all #twin { display: inline-block }', 1); document.body.className = 'all'")] {
        install(&s, PAGE, "document.body.className = ''").await;
        let (x, y) = s.page.centre_of("#save").await;
        s.page.hover_at(x, y).await;
        s.page.eval(&format!("(() => {{ {change}; return 1; }})()")).await;
        s.page.press_at(x, y).await;
        let a = s.actions(n).await.pop().unwrap();
        show(what, &a);
        assert_ne!(a.locator().map(|l| l.code.as_str()), Some("getByRole('button', { name: 'Save' })"), "{what} {:?}", a.resolution);
    }
    finish(s).await;
}
/// BOUNDARY: an edit inside an existing rule that shows or hides ANOTHER element is not detected. Nothing
/// reports it (no mutation record, no change in the number of rules) and finding it would mean re-resolving the
/// locator inside the event handler. The action below is recorded as verified with a locator that, after the
/// edit, matches two visible buttons.
#[tokio::test(flavor = "multi_thread")]
async fn gap_style_edit_inside_a_rule_on_another_element_is_not_detected() {
    let server = Server::start(4503);
    let s = Session::start("mut-style-gap", &server).await;
    install(&s, r#"<style id="sheet">#twin { display: none }</style><button id="save">Save</button> <button id="twin">Save</button>"#, "").await;
    let a = rest_change_click(&s, "#save", "document.getElementById('sheet').sheet.cssRules[0].style.display = 'inline-block'", 1).await;
    show("GAP: look-alike revealed by an edit inside a rule:", &a);
    assert!(before(&a) && a.locator().unwrap().code == "getByRole('button', { name: 'Save' })", "if this fails the gap is closed: update DAY2.md. {:?} {}", a.resolution, a.ahead);
    finish(s).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn open_shadow_dom_mutations_and_host_changes() {
    let server = Server::start(4504);
    let s = Session::start("mut-shadow", &server).await;
    // Three open shadow roots: the target's, one with a different button, one hidden with a look-alike.
    const PAGE: &str = r#"<div id="host"></div><div id="other"></div><div id="third" hidden></div>"#;
    const SHADOWS: &str = "const a = document.getElementById('host').attachShadow({mode: 'open'}); a.innerHTML = '<button id=\"in\">Save</button><span id=\"note\">x</span>'; const b = document.getElementById('other').attachShadow({mode: 'open'}); b.innerHTML = '<button id=\"far\">Cancel</button>'; document.getElementById('third').attachShadow({mode: 'open'}).innerHTML = '<button>Save</button>'; window.__a = a; window.__b = b;";
    const STALE: &str = "getByRole('button', { name: 'Save' })"; // right before each change below, wrong after it
    let centre = "(() => { const r = window.__a.getElementById('in').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()";
    let mut n = 0;
    for (what, change) in [
        ("nothing changed (control):", ""),
        ("a look-alike is added inside the target's own shadow root:", "window.__a.getElementById('note').outerHTML = '<button>Save</button>'"),
        ("a look-alike appears in ANOTHER open shadow root:", "window.__b.getElementById('far').textContent = 'Save'"),
        ("an attribute of the target's shadow host changes:", "document.getElementById('host').setAttribute('aria-hidden', 'true')"),
        ("an attribute of another host reveals a look-alike:", "document.getElementById('third').removeAttribute('hidden')"),
    ] {
        n += 1;
        install(&s, PAGE, SHADOWS).await;
        let at = s.page.eval(centre).await;
        let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
        s.page.hover_at(x, y).await;
        s.page.eval(&format!("(() => {{ {change}; return 1; }})()")).await;
        s.page.press_at(x, y).await;
        let a = s.actions(n).await.pop().unwrap();
        show(what, &a);
        // The pointer going down starts a fresh check, which may finish before the click: a locator verified
        // before the action is then right. What must never happen is the one checked before the change.
        let code = a.locator().map(|l| l.code.as_str());
        if change.is_empty() { assert!(before(&a) && code == Some(STALE), "{what} {:?}", a.resolution); } else { assert_ne!(code, Some(STALE), "{what} {:?} {}", a.resolution, a.ahead); }
    }

    // Nothing checked ahead on a page with shadow roots: nobody was watching them when the action happened,
    // so what they held at that moment cannot be vouched for.
    install(&s, PAGE, SHADOWS).await;
    s.page.eval("window.__a.getElementById('in').click(); 1").await;
    let unwatched = s.actions(n + 1).await.pop().unwrap();
    show("scripted click, shadow roots not yet watched:", &unwatched);
    assert!(matches!(&unwatched.resolution, Resolution::Unresolved { reason } if reason.contains("shadow root")), "{:?}", unwatched.resolution);
    finish(s).await;
}

/// BOUNDARY: a shadow root attached after the check is not detected. Attaching one produces no mutation record,
/// and finding it means walking the page, which the event handler must not do.
#[tokio::test(flavor = "multi_thread")]
async fn gap_shadow_root_attached_after_the_check_is_not_detected() {
    let server = Server::start(4505);
    let s = Session::start("mut-shadow-gap", &server).await;
    install(&s, r#"<button id="save">Save</button><div id="late"></div>"#, "").await;
    let a = rest_change_click(&s, "#save", "document.getElementById('late').attachShadow({mode: 'open'}).innerHTML = '<button>Save</button>'", 1).await;
    show("GAP: look-alike in a shadow root attached after the check:", &a);
    assert!(before(&a) && a.locator().unwrap().code == "getByRole('button', { name: 'Save' })", "if this fails the gap is closed: update DAY2.md. {:?} {}", a.resolution, a.ahead);
    finish(s).await;
}
