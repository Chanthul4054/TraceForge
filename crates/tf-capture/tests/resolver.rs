//! Locator resolution happens outside the event handlers. These tests are the cases where that could go wrong:
//! the page changes, navigates or loses the target before the check, actions arrive faster than they can be
//! checked, and the recording stops with checks outstanding.
//!
//! In every case: each action is kept, in order; the capturing handler stays under 2 ms; and an action either
//! has a locator verified against the page as it was at the action, for ITS target, or says it is unresolved.
mod common;
use common::{assert_handlers_within_budget, settled, Session};
use serde_json::json;
use tf_capture::capture::Resolver;
use std::time::{Duration, Instant};
use tf_capture::testkit::Server;
use tf_model::*;

async fn install(s: &Session, html: &str, script: &str) {
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; {script}; return 1; }})()", serde_json::to_string(html).unwrap())).await;
}
fn test_id(a: &Action) -> &str {
    a.target.as_ref().and_then(|t| t.attrs.get("data-testid")).map_or("", String::as_str)
}
fn reason(a: &Action) -> &str {
    match &a.resolution {
        Resolution::Unresolved { reason } => reason,
        _ => "",
    }
}
fn tally(actions: &[Action]) -> String {
    let n = |f: fn(&Resolution) -> bool| actions.iter().filter(|a| f(&a.resolution)).count();
    format!("{} verified before, {} verified after, {} unresolved",
        n(|r| matches!(r, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. })), n(|r| matches!(r, Resolution::Verified { when: ResolvedWhen::AfterAction, .. })), n(|r| matches!(r, Resolution::Unresolved { .. })))
}
/// No guess: a verified action's locator is the one for its own target, and an unresolved one has none.
fn assert_no_guess(a: &Action, own: impl Fn(&str) -> bool) {
    match &a.resolution {
        Resolution::Verified { .. } => assert!(a.locator().is_some_and(|l| own(&l.code)), "action {}: {:?} is not a locator for its own target", a.id, a.locator().map(|l| &l.code)),
        Resolution::Unresolved { reason } => assert!(a.locators.is_empty() && a.locator().is_none() && !reason.is_empty(), "action {}", a.id),
        Resolution::Pending => panic!("action {} was never settled", a.id),
    }
}

/// The two forms the engine gives the button of table row `i` (0-based): by the row's own text when that is
/// unambiguous, by position when it is not. Any other row's number in the locator is a wrong target.
fn row(i: usize) -> impl Fn(&str) -> bool {
    move |code| code == format!("getByRole('row', {{ name: 'Row {i} Delete' }}).getByRole('button')") || code == format!("getByRole('row', {{ name: 'Row {i} Delete', exact: true }}).getByRole('button')") || code == format!("locator('tr:nth-child({}) > td:nth-child(2) > button')", i + 1)
}

/// Twenty real clicks at machine speed, alternating between two buttons whose handlers change the page.
#[tokio::test(flavor = "multi_thread")]
async fn rapid_consecutive_clicks_keep_order_and_never_borrow_a_locator() {
    let server = Server::start(4490);
    let s = Session::start("res-rapid", &server).await;
    install(&s, r#"<button data-testid="a">One</button> <button data-testid="b">Two</button> <p id="n">0</p>"#,
            "let n = 0; for (const b of document.querySelectorAll('button')) b.addEventListener('click', () => { document.getElementById('n').textContent = ++n; })").await;
    let (a, b) = (s.page.centre_of("[data-testid=a]").await, s.page.centre_of("[data-testid=b]").await);
    for i in 0..20 {
        let (x, y) = if i % 2 == 0 { a } else { b };
        s.page.click_at(x, y).await; // no pause: the next click arrives while the page is still reacting
    }
    let actions = s.actions(20).await;
    let (log, stats) = s.end().await;
    println!("rapid clicks: 20 actions; {}; slowest capturing handler {:.2} ms; longest wait in the resolver's queue {:.1} ms", tally(&actions), stats.capture_ms_max, stats.locator_queue_ms_max);
    for a in actions.iter().filter(|a| !reason(a).is_empty()) {
        println!("  action {:>2} ({}): not ready because {}; then {}", a.id, test_id(a), a.ahead, reason(a));
    }
    assert_eq!(actions.iter().map(test_id).collect::<Vec<_>>(), (0..20).map(|i| if i % 2 == 0 { "a" } else { "b" }).collect::<Vec<_>>(), "every click, in order");
    for a in &actions {
        assert_no_guess(a, |code| code == format!("getByTestId('{}')", test_id(a)));
    }
    assert_eq!(settled(&log).len(), 20);
    assert_handlers_within_budget(&actions, &stats);
}

/// A link is clicked and the page navigates at once.
#[tokio::test(flavor = "multi_thread")]
async fn navigation_immediately_after_a_click() {
    let server = Server::start(4491);
    let s = Session::start("res-nav", &server).await;
    // By a script, with nothing checked ahead: the check races the navigation and must lose honestly.
    install(&s, r#"<a id="next" href="/?page=2">Next page</a>"#, "").await;
    s.page.eval("window.__old = 1; document.getElementById('next').click(); 1").await;
    s.page.wait_for("!window.__old && document.readyState==='complete' && location.search==='?page=2'").await;
    let scripted = s.actions(1).await.pop().unwrap();
    // By a person: the pointer rests on the link first.
    s.page.settle().await;
    install(&s, r#"<a id="next" href="/?page=3">Next page</a>"#, "").await;
    s.page.eval("window.__old = 1").await;
    s.page.click_like_a_user("#next").await;
    s.page.wait_for("!window.__old && document.readyState==='complete' && location.search==='?page=3'").await;
    let pointed = s.actions(2).await.pop().unwrap();
    let (log, stats) = s.end().await;
    println!("navigation after a scripted click: {:?}", scripted.resolution);
    println!("navigation after a pointed click:  {:?}", pointed.resolution);
    assert_no_guess(&scripted, |code| code == "getByRole('link', { name: 'Next page' })");
    if !reason(&scripted).is_empty() {
        assert!(reason(&scripted).contains("navigated") || reason(&scripted).contains("changed"), "{}", reason(&scripted));
    }
    assert!(matches!(pointed.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }), "{:?}", pointed.resolution);
    assert_eq!(pointed.locator().unwrap().code, "getByRole('link', { name: 'Next page' })");
    let flow: Vec<String> = log.iter().filter_map(|c| match &c.event { Event::Action(a) => Some(format!("action {}", a.id)), Event::Navigation { url } => Some(format!("nav {}", url.rsplit('/').next().unwrap())), _ => None }).collect();
    assert_eq!(flow, ["nav ", "action 1", "nav ?page=2", "action 2", "nav ?page=3"], "order of actions and navigations is kept");
    assert_handlers_within_budget(&settled(&log), &stats);
}

/// The click handler rewrites the button the moment it is clicked.
#[tokio::test(flavor = "multi_thread")]
async fn dom_mutation_immediately_after_a_click() {
    let server = Server::start(4492);
    let s = Session::start("res-mutate", &server).await;
    const PAGE: &str = r#"<button id="save">Save</button> <button id="other">Saving...</button>"#;
    const HANDLER: &str = "document.getElementById('save').addEventListener('click', e => { e.target.textContent = 'Saving...'; })";
    // Nothing checked ahead: by the time the check could run, the page is no longer the page that was clicked.
    install(&s, PAGE, HANDLER).await;
    s.page.eval("document.getElementById('save').click(); 1").await;
    let scripted = s.actions(1).await.pop().unwrap();
    // Checked ahead: the locator describes the button as it was when clicked ("Save"), which is what a replay
    // will find, not what it turned into ("Saving...", which by then names two buttons).
    install(&s, PAGE, HANDLER).await;
    s.page.click_like_a_user("#save").await;
    let pointed = s.actions(2).await.pop().unwrap();
    let (log, stats) = s.end().await;
    println!("mutation after a scripted click: {:?}", scripted.resolution);
    println!("mutation after a pointed click:  {:?} -> {:?}", pointed.resolution, pointed.locator().map(|l| &l.code));
    assert!(reason(&scripted).contains("page changed"), "{:?}", scripted.resolution);
    assert_no_guess(&scripted, |_| false);
    assert_eq!(scripted.target.as_ref().unwrap().text, "Save", "the evidence is of the button as it was");
    assert!(matches!(pointed.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }));
    assert_eq!(pointed.locator().unwrap().code, "getByRole('button', { name: 'Save' })");
    assert!(log.iter().any(|c| matches!(&c.event, Event::Warning { code: WarningCode::LocatorUnverified, detail } if detail.starts_with("action 1:"))), "the unresolved action is reported in the session");
    assert_handlers_within_budget(&settled(&log), &stats);
}

/// The click handler removes the element that was clicked.
#[tokio::test(flavor = "multi_thread")]
async fn target_removed_before_verification() {
    let server = Server::start(4493);
    let s = Session::start("res-remove", &server).await;
    install(&s, r#"<ul><li>Alpha <button data-testid="del">Delete</button></li></ul>"#, "document.querySelector('button').addEventListener('click', e => e.target.closest('li').remove())").await;
    s.page.eval("document.querySelector('button').click(); 1").await;
    let a = s.actions(1).await.pop().unwrap();
    let (log, stats) = s.end().await;
    println!("target removed: {:?}", a.resolution);
    assert!(reason(&a).contains("removed"), "{:?}", a.resolution);
    assert_no_guess(&a, |_| false);
    assert_eq!(test_id(&a), "del", "what was clicked is still on record");
    assert_handlers_within_budget(&settled(&log), &stats);
}

/// Actions arrive faster than they can be checked: 30 clicks in one task on a 300-row table, then 100 at once.
#[tokio::test(flavor = "multi_thread")]
async fn high_volume_interactions_while_the_resolver_is_busy() {
    let server = Server::start(4494);
    let s = Session::start("res-busy", &server).await;
    install(&s, "", "document.body.innerHTML = '<table>' + Array.from({length: 300}, (_, i) => `<tr><td>Row ${i}</td><td><button>Delete</button></td></tr>`).join('') + '</table>'; window.__clicks = 0; document.addEventListener('click', () => { window.__clicks++; }, true)").await;
    s.page.eval("(() => { const b = document.querySelectorAll('button'); for (let i = 0; i < 30; i++) b[i * 10].click(); return 1; })()").await;
    // A real click while those 30 checks are queued: it has to wait for the page's thread like any input.
    let (x, y) = s.page.centre_of("tr:nth-child(6) button").await;
    s.page.click_at(x, y).await;
    let first = s.actions(31).await;
    let queued: Vec<f32> = first[..30].iter().map(|a| match a.resolution { Resolution::Verified { queued_ms, .. } => queued_ms, _ => -1.0 }).collect();
    let work: f32 = first[..30].iter().map(|a| match a.resolution { Resolution::Verified { resolve_ms, .. } => resolve_ms, _ => 0.0 }).sum();
    println!("busy resolver: 30 scripted clicks in one task: {}; engine time {work:.0} ms in total; wait in the queue {:.0} ms for the first, {:.0} ms for the last", tally(&first[..30]), queued[0], queued[29]);
    println!("               the real click made meanwhile: input waited {:.1} ms for the page's thread; {:?}", first[30].input_delay_ms, first[30].resolution);
    for (i, a) in first[..30].iter().enumerate() {
        assert!(matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::AfterAction, .. }), "action {}: {:?}", a.id, a.resolution);
        assert_no_guess(a, row(i * 10));
    }
    assert!(queued.windows(2).all(|w| w[0] <= w[1]), "checked in the order they happened: {queued:?}");
    assert_no_guess(&first[30], row(5));

    // More at once than the queue holds (64): the rest say so at once. None is lost, none waits for ever.
    s.page.settle().await;
    s.page.eval("(() => { const b = document.querySelectorAll('button'); for (let i = 0; i < 100; i++) b[i].click(); return 1; })()").await;
    let all = s.actions(131).await;
    let flood = &all[31..];
    let overflow = flood.iter().filter(|a| reason(a).contains("too many")).count();
    println!("               100 clicks in one task: {}; {overflow} refused because the queue was full", tally(flood));
    assert_eq!(flood.iter().map(|a| a.target.as_ref().unwrap().path.clone()).collect::<Vec<_>>().windows(2).filter(|w| w[0] >= w[1]).count(), 0, "all 100 kept, in order");
    // Some of these buttons were checked a moment ago and the page has not changed since: those need no queue.
    let known = flood.iter().filter(|a| matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. })).count();
    assert_eq!(overflow, 100 - 64 - known, "64 queued, the rest refused explicitly");
    for (i, a) in flood.iter().enumerate() {
        assert_no_guess(a, row(i));
    }
    // Oldest first: the queue went to the earlier actions, and no later action was served ahead of a refused one.
    let first_refused = flood.iter().position(|a| reason(a).contains("too many")).unwrap();
    assert!(flood[first_refused..].iter().all(|a| !matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::AfterAction, .. })), "a later action took a place in the queue");
    // What the page saw is what the session holds: 131 clicks, 131 actions, every one settled.
    assert_eq!(s.page.eval("window.__clicks").await, json!(131));
    assert_eq!(s.page.eval_recorder("globalThis.__tfSizes().jobs").await, Some(json!(0)));
    let (log, stats) = s.end().await;
    assert_eq!(settled(&log).len(), 131);
    assert!(settled(&log).iter().all(|a| a.resolution != Resolution::Pending));
    assert_eq!(log.iter().filter(|c| matches!(c.event, Event::Warning { code: WarningCode::LocatorUnverified, .. })).count(), overflow, "each refused action is reported in the session");
    assert_handlers_within_budget(&all, &stats);
}

/// The recording is stopped with several seconds of locator work still queued.
#[tokio::test(flavor = "multi_thread")]
async fn cancellation_and_shutdown_with_pending_locator_work() {
    let server = Server::start(4495);
    let s = Session::start("res-stop", &server).await;
    install(&s, "", "document.body.innerHTML = '<table>' + Array.from({length: 3000}, (_, i) => `<tr><td>Row ${i}</td><td><button>Delete</button></td></tr>`).join('') + '</table>'").await;
    s.page.eval("(() => { const b = document.querySelectorAll('button'); for (let i = 0; i < 10; i++) b[1000 + i * 100].click(); return 1; })()").await; // about 10 x 120 ms or more of checks
    let stopping = Instant::now();
    let (log, stats) = s.end().await;
    let took = stopping.elapsed();
    let actions = settled(&log);
    let ended = actions.iter().filter(|a| reason(a).contains("recording ended")).count();
    println!("shutdown with pending work: stopped in {} ms; 10 actions; {}; {ended} settled as 'recording ended'", took.as_millis(), tally(&actions));
    assert_eq!(actions.len(), 10, "every action is in the session");
    assert_eq!(actions.iter().map(|a| a.id).collect::<Vec<_>>(), (1..=10).collect::<Vec<_>>());
    for (i, a) in actions.iter().enumerate() {
        assert_no_guess(a, row(1000 + i * 100));
    }
    assert!(ended > 0, "the stop came while checks were outstanding: some must be settled by the shutdown");
    assert!(matches!(log.last().unwrap().event, Event::SessionEnded { reason: EndReason::Stopped }), "the end marker is last");
    assert!(took < Duration::from_secs(15), "{took:?}");
    assert_handlers_within_budget(&actions, &stats);
}

/// What the recorder holds in the page stays bounded however long a page that never changes is used.
#[tokio::test(flavor = "multi_thread")]
async fn memory_held_in_the_page_is_bounded() {
    let server = Server::start(4507);
    let s = Session::start("res-bound", &server).await;
    install(&s, "", "document.body.innerHTML = Array.from({length: 600}, (_, i) => `<button>B${i}</button>`).join(' ')").await;
    for batch in 0..10 {
        s.page.eval(&format!("(() => {{ const b = document.querySelectorAll('button'); for (let i = 0; i < 60; i++) b[{batch} * 60 + i].click(); return 1; }})()")).await;
        s.page.settle().await;
    }
    let actions = s.actions(600).await;
    let sizes = s.page.eval_recorder("globalThis.__tfSizes()").await.unwrap();
    println!("600 different elements clicked on a page that never changes: the recorder remembers {sizes}");
    assert!(actions.iter().all(|a| a.locator().is_some()), "{}", tally(&actions));
    assert_eq!((sizes["cache"].as_u64(), sizes["jobs"].as_u64()), (Some(256), Some(0)));
    // The oldest was forgotten, not kept wrongly: clicking it again is checked again, for the right element.
    s.page.eval("document.querySelector('button').click(); 1").await;
    let again = s.actions(601).await.pop().unwrap();
    assert!(matches!(again.resolution, Resolution::Verified { when: ResolvedWhen::AfterAction, .. }) && again.locator().unwrap().code == "getByRole('button', { name: 'B0' })", "{:?} {:?}", again.resolution, again.locator());
    let (log, stats) = s.end().await;
    assert_handlers_within_budget(&settled(&log), &stats);
}

/// What the investigation measured (DAY2.md), pinned: twenty clicks on a page that changes on every click.
/// Made with a pointer at a person's pace, every one is verified before it happens. Without checking ahead, or
/// made by a script with no pointer at all, none can be verified, and every one says so.
#[tokio::test(flavor = "multi_thread")]
async fn pointer_clicks_are_verified_ahead_and_scripted_ones_say_why_not() {
    let server = Server::start(4508);
    const PAGE: &str = r#"<button data-testid="a">One</button> <button data-testid="b">Two</button> <p id="n">0</p>"#;
    const CHANGES: &str = "let n = 0; for (const b of document.querySelectorAll('button')) b.addEventListener('click', () => { document.getElementById('n').textContent = ++n; })";
    for (label, resolver, pointer) in [("pointer, checking ahead", Resolver::default(), true), ("pointer, not checking ahead", Resolver { speculate: false, rest_ms: 40 }, true), ("script, checking ahead", Resolver::default(), false)] {
        let s = Session::start_with("res-paced", &server, resolver).await;
        install(&s, PAGE, CHANGES).await;
        let (a, b) = (s.page.centre_of("[data-testid=a]").await, s.page.centre_of("[data-testid=b]").await);
        for i in 0..20 {
            if !pointer {
                s.page.eval(&format!("document.querySelectorAll('button')[{}].click(); 1", i % 2)).await;
                continue;
            }
            let (x, y) = if i % 2 == 0 { a } else { b };
            for (kind, pause) in [("mouseMoved", 60), ("mousePressed", 80), ("mouseReleased", 0)] {
                s.page.call("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": if kind == "mouseMoved" { "none" } else { "left" }, "clickCount": if kind == "mouseMoved" { 0 } else { 1 }})).await.unwrap();
                tokio::time::sleep(Duration::from_millis(pause)).await;
            }
        }
        let actions = s.actions(20).await;
        let (log, stats) = s.end().await;
        println!("{label:<28} {}; checks ahead {} ({:.0} ms), unused {}", tally(&actions), stats.speculative_checks, stats.speculative_ms, stats.speculative_unused);
        assert_eq!(actions.len(), 20);
        for a in &actions {
            assert_no_guess(a, |code| code == format!("getByTestId('{}')", test_id(a)));
        }
        let unverified = log.iter().filter(|c| matches!(c.event, Event::Warning { code: WarningCode::LocatorUnverified, .. })).count();
        if pointer && resolver.speculate {
            assert!(actions.iter().all(|a| matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. })), "{}", tally(&actions));
        } else {
            let why = if pointer { "checking ahead is switched off" } else { "no pointer or focus signalled this element" };
            assert!(actions.iter().all(|a| !reason(a).is_empty() && a.ahead == why), "{} {:?}", tally(&actions), actions.iter().map(|a| &a.ahead).collect::<Vec<_>>());
            assert_eq!((unverified, stats.speculative_checks), (20, if pointer { 0 } else { stats.speculative_checks }), "each one is reported in the session");
        }
        assert_handlers_within_budget(&actions, &stats);
    }
}
