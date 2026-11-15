//! Day 2 increment 1: locators are generated and checked in the page by Playwright's own selector engine,
//! and every recorded locator is then resolved again by the real Playwright library in a separate browser.
mod common;
use common::Session;
use serde_json::json;
use std::time::Duration;
use tf_capture::browser::chrome_path;
use tf_capture::testkit::Server;
use tf_model::*;

struct Fixture {
    name: &'static str,
    html: &'static str,
    /// Sets `window.__target` (the element the locator must find) and optionally `window.__point` (where to click).
    setup: &'static str,
    fill: Option<&'static str>,
    /// Exact code of the preferred locator, where it is predictable.
    code: Option<&'static str>,
    /// Text that must not appear in the preferred locator.
    forbid: Option<&'static str>,
}

const FIXTURES: &[Fixture] = &[
    Fixture { name: "test id wins over text", html: r#"<button data-testid="save">Save</button><button>Save</button>"#,
              setup: "window.__target = document.querySelector('[data-testid=save]')", fill: None, code: Some("getByTestId('save')"), forbid: None },
    Fixture { name: "two buttons with the same text", html: "<ul><li>Alpha <button>Delete</button></li><li>Beta <button>Delete</button></li></ul>",
              setup: "window.__target = document.querySelectorAll('button')[1]", fill: None, code: None, forbid: None },
    Fixture { name: "two fields with the same label", html: "<form><label>Email <input></label></form><form><label>Email <input></label></form>",
              setup: "window.__target = document.querySelectorAll('input')[1]", fill: Some("a@b.test"), code: None, forbid: None },
    Fixture { name: "click lands on a child of the button", html: "<button><span><i>*</i> Save draft</span></button>",
              setup: "window.__target = document.querySelector('button'); window.__point = document.querySelector('i')", fill: None, code: Some("getByRole('button', { name: '* Save draft' })"), forbid: None },
    Fixture { name: "icon button named by aria-label", html: r#"<button aria-label="Close dialog"><svg width="16" height="16"></svg></button><button aria-label="Open menu"><svg width="16" height="16"></svg></button>"#,
              setup: "window.__target = document.querySelector('button')", fill: None, code: Some("getByRole('button', { name: 'Close dialog' })"), forbid: None },
    Fixture { name: "two links with the same text", html: r##"<p><a href="#a">Read more</a></p><p><a href="#b">Read more</a></p>"##,
              setup: "window.__target = document.querySelectorAll('a')[1]", fill: None, code: None, forbid: None },
    Fixture { name: "open shadow root", html: r#"<div id="host"></div>"#,
              setup: "const r = document.getElementById('host').attachShadow({mode: 'open'}); r.innerHTML = '<button>Shadow OK</button>'; window.__target = r.querySelector('button')", fill: None, code: Some("getByRole('button', { name: 'Shadow OK' })"), forbid: None },
    Fixture { name: "generated id beside a placeholder", html: r#"<input id="input-8f3a9c2b17d0" placeholder="Search orders"><input id="input-77aa01bb23cc" placeholder="Search users">"#,
              setup: "window.__target = document.querySelector('input')", fill: Some("x"), code: Some("getByRole('textbox', { name: 'Search orders' })"), forbid: Some("8f3a9c2b17d0") },
    Fixture { name: "generated ids and nothing else", html: r#"<div><input id="r7x-8f3a9c2b17d0"></div><div><input id="r9x-77aa01bb23cc"></div>"#,
              setup: "window.__target = document.querySelectorAll('input')[1]", fill: Some("x"), code: None, forbid: None },
    // Nothing outside a closed shadow root can address what is inside it; the event is reported on the host.
    Fixture { name: "closed shadow root (host is all that can be addressed)", html: r#"<div id="host" data-testid="widget"></div>"#,
              setup: "const h = document.getElementById('host'); const r = h.attachShadow({mode: 'closed'}); r.innerHTML = '<button>Hidden</button>'; window.__target = h; window.__point = r.querySelector('button')", fill: None, code: Some("getByTestId('widget')"), forbid: None },
];

fn actions(s: &Session) -> Vec<Action> {
    s.log.lock().unwrap().iter().filter_map(|(_, c)| match &c.event { Event::Action(a) => Some(a.clone()), _ => None }).collect()
}
async fn next_action(s: &Session, before: usize) -> Action {
    for _ in 0..200 {
        if let Some(a) = actions(s).get(before) {
            return a.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no action was recorded");
}
fn install(html: &str, setup: &str) -> String {
    format!("(() => {{ delete window.__point; document.body.innerHTML = {}; {setup}; return 1; }})()", serde_json::to_string(html).unwrap())
}
const POINT: &str = "(() => { const e = window.__point || window.__target; e.scrollIntoView({block: 'center'}); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()";

#[tokio::test(flavor = "multi_thread")]
async fn locators_are_verified_by_the_engine_and_resolve_in_real_playwright() {
    let server = Server::start(4470);
    let s = Session::start("locators", &server).await;
    let mut cases = Vec::new();
    for f in FIXTURES {
        let script = install(f.html, f.setup);
        s.page.eval(&script).await;
        let before = actions(&s).len();
        let at = s.page.eval(POINT).await;
        s.page.click_at(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()).await;
        if let Some(text) = f.fill {
            s.page.call("Input.insertText", json!({"text": text})).await.unwrap();
            s.page.eval("document.activeElement.blur(); 1").await;
        }
        let a = next_action(&s, before).await;
        assert_eq!(a.action, if f.fill.is_some() { ActionKind::Fill } else { ActionKind::Click }, "{}", f.name);
        let best = a.locator().unwrap_or_else(|| panic!("{}: no verified locator in {:?}", f.name, a.locators));
        assert_eq!(best.kind, LocatorKind::Preferred, "{}", f.name);
        println!("{:<55} {}", f.name, a.locators.iter().map(|l| format!("{}{}", l.code, if l.verified() { "" } else { " (UNVERIFIED)" })).collect::<Vec<_>>().join("  |  "));
        if let Some(code) = f.code {
            assert_eq!(best.code, code, "{}", f.name);
        }
        if let Some(text) = f.forbid {
            assert!(!best.selector.contains(text), "{}: {}", f.name, best.selector);
        }
        cases.push(json!({"name": f.name, "install": script, "locators": a.locators.iter().filter(|l| l.verified()).collect::<Vec<_>>()}));
    }
    let (log, stats) = s.end().await;
    assert!(!log.iter().any(|c| matches!(c.event, Event::Warning { code: WarningCode::LocatorUnverified, .. })), "no fixture may be flagged");
    assert!(matches!(&log[0].event, Event::SessionStarted { locator_engine, .. } if locator_engine.starts_with("playwright ")), "the session names its locator engine");
    println!("slowest locator generation in the page: {:.2} ms; engine loaded into {} document(s)", stats.locator_ms_max, stats.engine_loads);

    // The independent check: the real Playwright library, a different browser instance, the same DOM.
    let file = std::env::temp_dir().join(format!("tf-locator-cases-{}.json", std::process::id()));
    std::fs::write(&file, serde_json::to_string(&cases).unwrap()).unwrap();
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = std::process::Command::new("node")
        .arg(here.join("tests/check-locators.mjs")).arg(&file)
        .current_dir(here.join("../../spikes/replay")) // where playwright-core is installed
        .env("TF_CHROME", chrome_path().unwrap())
        .output().expect("node not found");
    let _ = std::fs::remove_file(&file);
    let text = String::from_utf8_lossy(&out.stdout);
    print!("{text}");
    assert!(out.status.success(), "real Playwright disagreed:\n{text}\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(text.matches("ok  ").count(), cases.iter().map(|c| c["locators"].as_array().unwrap().len()).sum::<usize>());
}

/// An action that arrives before the engine has no checked locator. It is recorded with none and flagged;
/// the recorder never falls back to a guess of its own.
#[tokio::test(flavor = "multi_thread")]
async fn action_before_the_engine_is_loaded_is_flagged_not_guessed() {
    let server = Server::start(4471);
    let s = Session::start("locators-early", &server).await;
    // The image keeps the load event (and with it the engine) away; a scripted click sends no pointer event either.
    let url = format!("data:text/html,<button data-testid=\"early\">Go</button><img src=\"{}/api/stall?ms=4000\">", server.url());
    s.page.eval("window.__old = 1").await;
    s.page.call("Page.navigate", json!({"url": url})).await.unwrap();
    s.page.wait_for("!window.__old && !!document.querySelector('button')").await;
    let before = actions(&s).len();
    s.page.eval("document.querySelector('button').click(); 1").await;
    let a = next_action(&s, before).await;
    assert!(a.locators.is_empty() && a.locator().is_none(), "{:?}", a.locators);
    let flagged = s.wait_event(Duration::from_secs(3), |e| matches!(e, Event::Warning { code: WarningCode::LocatorUnverified, detail } if *detail == format!("action {}", a.id))).await;
    assert!(flagged.is_some(), "the action must be flagged");
    s.end().await;
}

/// The cost of generating locators inside a click handler, on pages with many near-identical rows (the
/// generator's worst case: it must tell the target apart from every look-alike).
#[tokio::test(flavor = "multi_thread")]
async fn locator_generation_cost_on_large_pages() {
    let server = Server::start(4472);
    for rows in [50, 300, 3000] {
        let s = Session::start("locators-large", &server).await;
        s.page.eval(&format!("(() => {{ document.body.innerHTML = '<table>' + Array.from({{length: {rows}}}, (_, i) => `<tr><td>Row ${{i}}</td><td><button>Delete</button></td></tr>`).join('') + '</table>'; window.__target = document.querySelectorAll('button')[{}]; return 1; }})()", rows / 2)).await;
        let at = s.page.eval(POINT).await;
        s.page.click_at(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()).await;
        let a = next_action(&s, 0).await;
        let (_, stats) = s.end().await;
        println!("{rows:>5} rows: {:.1} ms in the click handler -> {}", stats.locator_ms_max, a.locators.iter().map(|l| l.code.as_str()).collect::<Vec<_>>().join("  |  "));
        assert!(a.locator().is_some(), "{:?}", a.locators);
    }
}
