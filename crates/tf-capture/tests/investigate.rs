//! Day 2 follow-up: measurements behind the locator reliability report (DAY2.md). These print tables; the
//! regression tests that pin the conclusions are in resolver.rs. Run with:
//!   cargo test -p tf-capture --test investigate -- --ignored --nocapture --test-threads=1
mod common;
use common::Session;
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Duration;
use tf_capture::capture::Resolver;
use tf_capture::network::Stats;
use tf_capture::testkit::Server;
use tf_model::*;

const TWO_BUTTONS: &str = r#"<button data-testid="a">One</button> <button data-testid="b">Two</button> <p id="n">0</p>"#;
const MUTATING: &str = "let n = 0; for (const b of document.querySelectorAll('button')) b.addEventListener('click', () => { document.getElementById('n').textContent = ++n; })";

async fn install(s: &Session, html: &str, script: &str) {
    s.page.eval(&format!("(() => {{ document.body.innerHTML = {}; {script}; return 1; }})()", serde_json::to_string(html).unwrap())).await;
}
async fn mouse(s: &Session, kind: &str, (x, y): (f64, f64)) {
    let (button, n) = if kind == "mouseMoved" { ("none", 0) } else { ("left", 1) };
    s.page.call("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": button, "clickCount": n})).await.unwrap();
}
fn summary(actions: &[Action], stats: &Stats) -> String {
    let verified = |w: ResolvedWhen| actions.iter().filter(|a| matches!(a.resolution, Resolution::Verified { when, .. } if when == w)).count();
    // Why the unresolved ones were not ready at the action, and what then stopped the check afterwards.
    let mut causes: BTreeMap<String, usize> = BTreeMap::new();
    for a in actions {
        if let Resolution::Unresolved { reason } = &a.resolution {
            *causes.entry(format!("{} -> {}", a.ahead.split(" (").next().unwrap_or(""), reason)).or_default() += 1;
        }
    }
    format!("{:>2} before {:>2} after {:>2} unresolved | ahead-checks {:>3} ({:>5.1} ms), unused {:>3} | {}",
        verified(ResolvedWhen::BeforeAction), verified(ResolvedWhen::AfterAction), actions.len() - verified(ResolvedWhen::BeforeAction) - verified(ResolvedWhen::AfterAction),
        stats.speculative_checks, stats.speculative_ms, stats.speculative_unused,
        causes.iter().map(|(c, n)| format!("{n}x {c}")).collect::<Vec<_>>().join("; "))
}

/// 20 real clicks alternating two buttons whose handlers change the page. `lead`: pointer arrives this long
/// before the button goes down. `hold`: button held this long. Zero for both is as fast as the protocol allows.
async fn pointer_burst(server: &Server, resolver: Resolver, lead: u64, hold: u64) -> String {
    let s = Session::start_with("inv-burst", server, resolver).await;
    install(&s, TWO_BUTTONS, MUTATING).await;
    let (a, b) = (s.page.centre_of("[data-testid=a]").await, s.page.centre_of("[data-testid=b]").await);
    for i in 0..20 {
        let at = if i % 2 == 0 { a } else { b };
        mouse(&s, "mouseMoved", at).await;
        tokio::time::sleep(Duration::from_millis(lead)).await;
        mouse(&s, "mousePressed", at).await;
        tokio::time::sleep(Duration::from_millis(hold)).await;
        mouse(&s, "mouseReleased", at).await;
    }
    let actions = s.actions(20).await;
    let (_, stats) = s.end().await;
    assert_eq!(actions.len(), 20);
    summary(&actions, &stats)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "investigation: prints a table"]
async fn rapid_interaction_at_several_speeds() {
    let server = Server::start(4496);
    println!("20 pointer clicks on a page that changes on every click (lead = pointer arrives before press, hold = press to release)");
    for (label, resolver) in [("check ahead, rest 40 ms", Resolver { speculate: true, rest_ms: 40 }), ("check ahead, rest 0 ms ", Resolver { speculate: true, rest_ms: 0 }), ("no check ahead         ", Resolver { speculate: false, rest_ms: 40 })] {
        for (lead, hold) in [(0, 0), (0, 20), (0, 80), (20, 0), (20, 80), (60, 0), (60, 80), (150, 80)] {
            println!("{label} lead {lead:>3} ms hold {hold:>2} ms: {}", pointer_burst(&server, resolver, lead, hold).await);
        }
    }
    println!("\n20 scripted clicks, one per task (no pointer, no focus)");
    for (page, script) in [("page changes on click", MUTATING), ("page does not change ", "")] {
        for (label, resolver) in [("check ahead", Resolver::default()), ("no check ahead", Resolver { speculate: false, rest_ms: 40 })] {
            let s = Session::start_with("inv-script", &server, resolver).await;
            install(&s, TWO_BUTTONS, script).await;
            for i in 0..20 {
                s.page.eval(&format!("document.querySelectorAll('button')[{}].click(); 1", i % 2)).await;
            }
            let actions = s.actions(20).await;
            let (_, stats) = s.end().await;
            println!("{page}, {label:<14}: {}", summary(&actions, &stats));
        }
    }
}

/// The same burst at full machine speed while every core is kept busy: the conditions under which the first
/// measurement lost 7 to 9 of 20. Compares where the check ahead starts and how its task is posted.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "investigation: prints a table"]
async fn rapid_interaction_under_cpu_contention() {
    let server = Server::start(4497);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
    let hogs: Vec<_> = (0..cores).map(|_| { let s = stop.clone(); std::thread::spawn(move || { let mut x = 0u64; while !s.load(std::sync::atomic::Ordering::Relaxed) { x = x.wrapping_mul(6364136223846793005).wrapping_add(1); std::hint::black_box(x); } }) }).collect();
    println!("20 pointer clicks, no pauses, page changes on every click, {cores} busy threads");
    // A third variant, posting the pointer-down check as a `user-blocking` task, was measured here and removed:
    // 76 of 80 verified against 73 of 80 for the ordinary task, within run-to-run variation.
    for (label, resolver) in [("starts at pointer-down (rest 40 ms)        ", Resolver { speculate: true, rest_ms: 40 }),
                              ("starts when the pointer arrives (rest 0 ms)", Resolver { speculate: true, rest_ms: 0 })] {
        for _ in 0..4 {
            println!("{label}: {}", pointer_burst(&server, resolver, 0, 0).await);
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for h in hogs { h.join().unwrap(); }
}

/// What checking ahead costs when the pointer passes over things that are never clicked. A 300-row table of
/// look-alike buttons (about 20 ms per check): the pointer sweeps over 20 buttons, then rests on 3 and clicks them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "investigation: prints a table"]
async fn speculative_resolution_cost() {
    let server = Server::start(4498);
    println!("300 look-alike rows; pointer passes over 20 buttons (dwell per button as given), then rests on 3 and clicks them");
    for (label, resolver) in [("rest 40 ms", Resolver { speculate: true, rest_ms: 40 }), ("rest 0 ms ", Resolver { speculate: true, rest_ms: 0 }), ("no check  ", Resolver { speculate: false, rest_ms: 40 })] {
        for dwell in [5u64, 25, 80] {
            let s = Session::start_with("inv-cost", &server, resolver).await;
            install(&s, "", "document.body.innerHTML = '<table>' + Array.from({length: 300}, (_, i) => `<tr><td>Row ${i}</td><td><button>Delete</button></td></tr>`).join('') + '</table>'; let n = 0; document.body.addEventListener('click', () => { document.title = 'clicked ' + (++n); })").await;
            let centre = |row: usize| format!("(() => {{ const r = document.querySelectorAll('button')[{row}].getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()");
            let started = std::time::Instant::now();
            for row in 0..20 {
                let at = s.page.eval(&centre(row)).await;
                mouse(&s, "mouseMoved", (at[0].as_f64().unwrap(), at[1].as_f64().unwrap())).await;
                tokio::time::sleep(Duration::from_millis(dwell)).await;
            }
            let sweep = started.elapsed();
            for row in [3usize, 9, 15] {
                let at = s.page.eval(&centre(row)).await;
                let at = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
                mouse(&s, "mouseMoved", at).await;
                tokio::time::sleep(Duration::from_millis(150)).await; // a person's aim
                mouse(&s, "mousePressed", at).await;
                tokio::time::sleep(Duration::from_millis(80)).await;
                mouse(&s, "mouseReleased", at).await;
            }
            let actions = s.actions(3).await;
            let (_, stats) = s.end().await;
            println!("{label} dwell {dwell:>2} ms (sweep took {:>4} ms): {} | input held up at most {:.1} ms; handler at most {:.2} ms", sweep.as_millis(), summary(&actions, &stats), stats.input_delay_ms_max, stats.capture_ms_max.max(stats.intent_ms_max));
        }
    }
}

/// Why a `<select>` changed by keyboard was verified after the action, not before: which events the page sees.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "investigation: prints the event sequence"]
async fn keyboard_select_event_sequence() {
    let server = Server::start(4499);
    let s = Session::start("inv-select", &server).await;
    let key = |key: &'static str, vk: u32| { let p = s.page.clone(); async move {
        p.call("Input.dispatchKeyEvent", json!({"type": "rawKeyDown", "key": key, "code": key, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk})).await.unwrap();
        p.call("Input.dispatchKeyEvent", json!({"type": "keyUp", "key": key, "code": key, "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk})).await.unwrap();
    } };
    const PAGE: &str = r#"<input id="before"><select id="colour"><option value="r">Red</option><option value="g">Green</option></select>"#;
    const LOG: &str = "window.__ev = []; for (const t of ['focusin', 'keydown', 'input', 'change']) window.addEventListener(t, e => window.__ev.push(t + ':' + (e.target.id || e.target.nodeName)), true)";
    // As the action test did it: focus() from a script, then the key.
    install(&s, PAGE, LOG).await;
    s.page.eval("document.getElementById('colour').focus(); 1").await;
    println!("after focus() from a script: document.hasFocus() = {}, events = {}", s.page.eval("document.hasFocus()").await, s.page.eval("JSON.stringify(window.__ev)").await);
    s.page.settle().await;
    key("ArrowDown", 40).await;
    let a = s.actions(1).await.pop().unwrap();
    println!("after ArrowDown: events = {}\n  -> {:?} {}", s.page.eval("JSON.stringify(window.__ev)").await, a.resolution, a.ahead);
    // As a person does it: click into the field before, Tab to the select, then the key.
    install(&s, PAGE, LOG).await;
    s.page.click_like_a_user("#before").await;
    key("Tab", 9).await;
    println!("after click and Tab: document.hasFocus() = {}, events = {}", s.page.eval("document.hasFocus()").await, s.page.eval("JSON.stringify(window.__ev)").await);
    s.page.settle().await;
    key("ArrowDown", 40).await;
    let a = s.actions(2).await.pop().unwrap();
    println!("after ArrowDown: events = {}\n  -> {:?} {}", s.page.eval("JSON.stringify(window.__ev)").await, a.resolution, a.ahead);
    s.end().await;
}
