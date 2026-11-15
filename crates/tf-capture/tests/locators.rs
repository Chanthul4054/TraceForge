//! Locators are generated and checked in the page by Playwright's own selector engine, outside the event
//! handlers, and every recorded locator is then resolved again by the real Playwright library in a separate
//! browser. The handler that captures the action is timed on its own and must stay under 2 ms.
mod common;
use common::{assert_handlers_within_budget, settled, Session};
use serde_json::json;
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
    Fixture { name: "nested button: click lands on a child", html: "<button><span><i>*</i> Save draft</span></button>",
              setup: "window.__target = document.querySelector('button'); window.__point = document.querySelector('i')", fill: None, code: Some("getByRole('button', { name: '* Save draft' })"), forbid: None },
    Fixture { name: "icon button named by aria-label", html: r#"<button aria-label="Close dialog"><svg width="16" height="16"></svg></button><button aria-label="Open menu"><svg width="16" height="16"></svg></button>"#,
              setup: "window.__target = document.querySelector('button')", fill: None, code: Some("getByRole('button', { name: 'Close dialog' })"), forbid: None },
    Fixture { name: "two links with the same text", html: r##"<p><a href="#a">Read more</a></p><p><a href="#b">Read more</a></p>"##,
              setup: "window.__target = document.querySelectorAll('a')[1]", fill: None, code: None, forbid: None },
    Fixture { name: "open shadow root", html: r#"<div id="host"></div>"#,
              setup: "const r = document.getElementById('host').attachShadow({mode: 'open'}); r.innerHTML = '<button>Shadow OK</button>'; window.__target = r.querySelector('button')", fill: None, code: Some("getByRole('button', { name: 'Shadow OK' })"), forbid: None },
    Fixture { name: "dynamic id beside a placeholder", html: r#"<input id="input-8f3a9c2b17d0" placeholder="Search orders"><input id="input-77aa01bb23cc" placeholder="Search users">"#,
              setup: "window.__target = document.querySelector('input')", fill: Some("x"), code: Some("getByRole('textbox', { name: 'Search orders' })"), forbid: Some("8f3a9c2b17d0") },
    Fixture { name: "dynamic ids and nothing else", html: r#"<div><input id="r7x-8f3a9c2b17d0"></div><div><input id="r9x-77aa01bb23cc"></div>"#,
              setup: "window.__target = document.querySelectorAll('input')[1]", fill: Some("x"), code: None, forbid: None },
    // Nothing outside a closed shadow root can address what is inside it; the event is reported on the host.
    Fixture { name: "closed shadow root (host is all that can be addressed)", html: r#"<div id="host" data-testid="widget"></div>"#,
              setup: "const h = document.getElementById('host'); const r = h.attachShadow({mode: 'closed'}); r.innerHTML = '<button>Hidden</button>'; window.__target = h; window.__point = r.querySelector('button')", fill: None, code: Some("getByTestId('widget')"), forbid: None },
];

fn install(html: &str, setup: &str) -> String {
    format!("(() => {{ delete window.__point; document.body.innerHTML = {}; {setup}; return 1; }})()", serde_json::to_string(html).unwrap())
}
const POINT: &str = "(() => { const e = window.__point || window.__target; e.scrollIntoView({block: 'center'}); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()";

fn timing(a: &Action) -> String {
    match &a.resolution {
        Resolution::Verified { when, resolve_ms, queued_ms } => format!("handler {:.2} ms; resolved {when:?} in {resolve_ms:.1} ms, queued {queued_ms:.1} ms; input waited {:.1} ms", a.capture_ms.unwrap_or(-1.0), a.input_delay_ms),
        other => format!("handler {:.2} ms; {other:?}", a.capture_ms.unwrap_or(-1.0)),
    }
}

/// Small pages, duplicate labels, nested buttons, dynamic ids: a person points, then clicks or types.
#[tokio::test(flavor = "multi_thread")]
async fn locators_are_verified_by_the_engine_and_resolve_in_real_playwright() {
    let server = Server::start(4470);
    let s = Session::start("locators", &server).await;
    let mut cases = Vec::new();
    for (i, f) in FIXTURES.iter().enumerate() {
        let script = install(f.html, f.setup);
        s.page.eval(&script).await;
        let at = s.page.eval(POINT).await;
        let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
        s.page.hover_at(x, y).await;
        s.page.press_at(x, y).await;
        if let Some(text) = f.fill {
            s.page.settle().await; // focus is in the field: its locator is checked before anything is typed
            s.page.call("Input.insertText", json!({"text": text})).await.unwrap();
            s.page.eval("document.activeElement.blur(); 1").await;
        }
        let a = s.actions(i + 1).await.pop().unwrap();
        assert_eq!(a.action, if f.fill.is_some() { ActionKind::Fill } else { ActionKind::Click }, "{}", f.name);
        let best = a.locator().unwrap_or_else(|| panic!("{}: no verified locator: {:?}", f.name, a.resolution));
        assert_eq!(best.kind, LocatorKind::Preferred, "{}", f.name);
        assert!(matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }), "{}: {:?}", f.name, a.resolution);
        assert!(a.target.as_ref().is_some_and(|t| !t.tag.is_empty() && !t.path.is_empty()), "{}: no evidence of the target", f.name);
        println!("{:<55} {}\n{:<55}   {}", f.name, a.locators.iter().map(|l| l.code.as_str()).collect::<Vec<_>>().join("  |  "), "", timing(&a));
        if let Some(code) = f.code {
            assert_eq!(best.code, code, "{}", f.name);
        }
        if let Some(text) = f.forbid {
            assert!(!best.selector.contains(text), "{}: {}", f.name, best.selector);
        }
        cases.push(json!({"name": f.name, "install": script, "locators": a.locators.iter().filter(|l| l.verified()).collect::<Vec<_>>()}));
    }
    let (log, stats) = s.end().await;
    assert_handlers_within_budget(&settled(&log), &stats);
    assert!(!log.iter().any(|c| matches!(c.event, Event::Warning { code: WarningCode::LocatorUnverified, .. })), "no fixture may be flagged");
    assert!(matches!(&log[0].event, Event::SessionStarted { locator_engine, .. } if locator_engine.starts_with("playwright ")), "the session names its locator engine");
    println!("slowest: capturing handler {:.2} ms, intent handler {:.2} ms, locator resolution {:.1} ms; {} verified before the action, {} after, {} unresolved",
        stats.capture_ms_max, stats.intent_ms_max, stats.locator_ms_max, stats.locators_before, stats.locators_after, stats.locators_unresolved);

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

/// An action in a document that has not finished loading, made by a script (no pointer, no focus): nothing was
/// checked ahead of it. It is recorded at once and settled afterwards; it never gets a guess.
#[tokio::test(flavor = "multi_thread")]
async fn action_with_nothing_checked_ahead_is_settled_afterwards_not_guessed() {
    let server = Server::start(4471);
    let s = Session::start("locators-early", &server).await;
    // The image keeps the load event away; a scripted click sends no pointer event either.
    let url = format!("data:text/html,<button data-testid=\"early\">Go</button><img src=\"{}/api/stall?ms=4000\">", server.url());
    s.page.eval("window.__old = 1").await;
    s.page.call("Page.navigate", json!({"url": url})).await.unwrap();
    s.page.wait_for("!window.__old && !!document.querySelector('button')").await;
    s.page.eval("document.querySelector('button').click(); 1").await;
    let a = s.actions(1).await.pop().unwrap();
    println!("early action: {}", timing(&a));
    assert_eq!(a.target.as_ref().unwrap().attrs.get("data-testid").map(String::as_str), Some("early"), "the evidence is captured in the handler regardless");
    match &a.resolution {
        Resolution::Verified { when, .. } => assert_eq!((*when, a.locator().unwrap().code.as_str()), (ResolvedWhen::AfterAction, "getByTestId('early')")),
        Resolution::Unresolved { .. } => assert!(a.locator().is_none() && a.locators.is_empty()),
        Resolution::Pending => unreachable!(),
    }
    let (log, stats) = s.end().await;
    assert_handlers_within_budget(&settled(&log), &stats);
}

/// 50, 300 and 3,000 look-alike rows (the generator's worst case: it must tell the target apart from every
/// look-alike). Once as a person does it (point, then click) and once at machine speed with no pointer at all.
/// The capturing handler stays under 2 ms in every case; the resolution cost is reported, not hidden.
#[tokio::test(flavor = "multi_thread")]
async fn look_alike_rows_cost_is_outside_the_handler_and_reported() {
    let server = Server::start(4472);
    for rows in [50, 300, 3000] {
        let s = Session::start("locators-rows", &server).await;
        s.page.eval(&format!("(() => {{ document.body.innerHTML = '<table>' + Array.from({{length: {rows}}}, (_, i) => `<tr><td>Row ${{i}}</td><td><button>Delete</button></td></tr>`).join('') + '</table>'; window.__target = document.querySelectorAll('button')[{}]; return 1; }})()", rows / 2)).await;
        // A person: the pointer arrives, rests, then the button goes down.
        let at = s.page.eval(POINT).await;
        let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
        s.page.hover_at(x, y).await;
        s.page.press_at(x, y).await;
        // A script: no pointer, no focus, straight to the click, on another row.
        s.page.eval(&format!("document.querySelectorAll('button')[{}].click(); 1", rows / 2 + 3)).await;
        let actions = s.actions(2).await;
        let (log, stats) = s.end().await;
        let slow: Vec<&str> = log.iter().filter_map(|c| match &c.event { Event::Warning { code: WarningCode::LocatorSlow, detail } => Some(detail.as_str()), _ => None }).collect();
        println!("{rows:>5} rows, pointed then clicked: {}", timing(&actions[0]));
        println!("{rows:>5} rows, scripted click:       {}", timing(&actions[1]));
        println!("{:>5}       slow-locator warnings: {slow:?}", "");
        for (a, row, when) in [(&actions[0], rows / 2, ResolvedWhen::BeforeAction), (&actions[1], rows / 2 + 3, ResolvedWhen::AfterAction)] {
            let Resolution::Verified { when: got, resolve_ms, .. } = &a.resolution else { panic!("{rows} rows: {:?}", a.resolution) };
            assert_eq!(*got, when);
            assert_eq!(a.locator().unwrap().code, format!("locator('tr:nth-child({}) > td:nth-child(2) > button')", row + 1), "the locator must be this row's, not a look-alike's");
            assert_eq!(*resolve_ms > SLOW_LOCATOR_MS, slow.iter().any(|d| d.starts_with(&format!("action {}:", a.id))), "a resolution over 50 ms is reported, one under is not");
        }
        assert_handlers_within_budget(&actions, &stats);
    }
}
