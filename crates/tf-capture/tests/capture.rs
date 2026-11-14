//! Capture loop against a real Chrome and the test app. Evidence for increment 5:
//! the three regressions behind the original 66% body-capture failure, A21, A22, A23, A26.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tf_capture::browser::chrome_path;
use tf_capture::capture::{start, Handle, Options};
use tf_capture::network::{Captured, Stats};
use tf_capture::testkit::{pid_alive, seeds, suspend, temp_root, Page, Server};
use tf_model::*;
use tokio::task::JoinHandle;

type Log = Arc<Mutex<Vec<(Instant, Captured)>>>;

/// Several of these tests assert timings. Ten Chromes at once on one machine distort them,
/// so at most two sessions run at a time however many test threads there are.
static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

struct Session {
    h: Handle,
    page: Page,
    log: Log,
    collector: JoinHandle<()>,
    _gate: tokio::sync::SemaphorePermit<'static>,
}

impl Session {
    async fn start(name: &str, server: &Server) -> Session {
        let _gate = GATE.acquire().await.unwrap();
        let mut h = start(Options { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", profiles_root: temp_root(name) }).await.unwrap();
        let (_, closed) = tokio::sync::mpsc::unbounded_channel();
        let mut events = std::mem::replace(&mut h.events, closed);
        let log: Log = Arc::default();
        let l = log.clone();
        let collector = tokio::spawn(async move {
            while let Some(c) = events.recv().await {
                l.lock().unwrap().push((Instant::now(), c));
            }
        });
        let page = Page { cdp: h.cdp.clone(), session: h.page.clone() };
        page.wait_for("location.pathname==='/' && document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
        Session { h, page, log, collector, _gate }
    }

    /// Wait until an event matching `pred` has been captured.
    async fn wait_event(&self, max: Duration, pred: impl Fn(&Event) -> bool) -> Option<(Instant, Captured)> {
        let start = Instant::now();
        loop {
            if let Some(hit) = self.log.lock().unwrap().iter().find(|(_, c)| pred(&c.event)).cloned() {
                return Some(hit);
            }
            if start.elapsed() > max {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn end(mut self) -> (Vec<Captured>, Stats) {
        self.h.stop();
        self.collector.await.unwrap();
        let stats = self.h.finished().await;
        let log = self.log.lock().unwrap().iter().map(|(_, c)| c.clone()).collect();
        (log, stats)
    }

    /// Wait for a different document to finish loading after `trigger`.
    async fn after_new_document(&self, trigger: &str) {
        self.page.eval("window.__old = 1").await;
        self.page.eval(trigger).await;
        self.page.wait_for("!window.__old && document.readyState==='complete'").await;
    }
}

fn api(log: &[Captured]) -> Vec<&Exchange> {
    log.iter().filter_map(|c| match &c.event { Event::Exchange(e) if e.url.contains("/api/") => Some(e), _ => None }).collect()
}
fn records(log: Vec<Captured>) -> Vec<Record> {
    log.into_iter().enumerate().map(|(i, c)| Record { seq: i as u64 + 1, wall_ms: c.wall_ms, event: c.event }).collect()
}
fn cause(url: &str) -> Option<&str> {
    url.split(['?', '&']).find_map(|kv| kv.strip_prefix("cause="))
}
fn test_id(a: &Action) -> Option<&str> {
    a.locators.iter().find_map(|l| match l { Locator::TestId { value, .. } => Some(value.as_str()), _ => None })
}

/// Regression 1 of 3 for the 66% failure: Chrome sends no `loadingFinished` for a fetch whose body the page
/// never reads. The original design never closed such exchanges and could not get their bodies.
#[tokio::test(flavor = "multi_thread")]
async fn regression_body_the_page_never_reads_is_captured() {
    let server = Server::start(4441);
    let s = Session::start("cap-unread", &server).await;
    tokio::time::sleep(Duration::from_millis(3600)).await; // the app polls /api/ping every second and ignores the body
    let (log, _) = s.end().await;
    let pings: Vec<&Exchange> = api(&log).into_iter().filter(|e| e.url.ends_with("/api/ping")).collect();
    assert!(pings.len() >= 3, "only {} polling calls recorded", pings.len());
    let closed: Vec<&&Exchange> = pings.iter().filter(|e| e.completion != Completion::OpenAtSessionEnd).collect();
    assert!(closed.len() >= 3);
    for e in closed {
        assert_eq!(e.completion, Completion::UnreadByPage);
        assert_eq!(e.body, BodyState::Captured, "{e:?}");
        assert!(e.res_body.as_deref().unwrap().starts_with("{\"t\":"));
        assert_eq!(e.status, Some(200));
    }
    println!("unread bodies: {} polling calls, all captured", pings.len());
}

/// Regression 2 of 3: the page reads a response and navigates at once (login, then redirect).
/// Asking for the body afterwards loses it; copying it while the response is paused cannot.
#[tokio::test(flavor = "multi_thread")]
async fn regression_response_read_then_immediate_navigation_keeps_body() {
    let server = Server::start(4442);
    let s = Session::start("cap-redirect", &server).await;
    for i in 0..20 {
        let trigger = format!("void fetch('/api/echo?cause=nav{i}').then(r => r.json()).then(() => {{ location.href = location.pathname === '/' ? '/page2.html' : '/'; }})");
        s.after_new_document(&trigger).await;
    }
    let (log, _) = s.end().await;
    let hits: Vec<&Exchange> = api(&log).into_iter().filter(|e| cause(&e.url).is_some_and(|c| c.starts_with("nav"))).collect();
    assert_eq!(hits.len(), 20);
    let captured = hits.iter().filter(|e| e.body == BodyState::Captured && e.res_body.as_deref().is_some_and(|b| b.contains("\"note\""))).count();
    println!("read-then-navigate: {captured}/20 bodies captured");
    assert_eq!(captured, 20, "{:?}", hits.iter().map(|e| (&e.body, &e.completion)).collect::<Vec<_>>());
}

/// Regression 3 of 3: bursts cut off by navigation and reload. Chrome reports nothing more for the old
/// document's requests; every request the server received must still be recorded, and nothing the page
/// actually consumed may be missing its body.
#[tokio::test(flavor = "multi_thread")]
async fn regression_every_request_is_recorded_across_navigation_and_reload() {
    let server = Server::start(4443);
    let s = Session::start("cap-complete", &server).await;
    for _ in 0..3 {
        s.page.click("[data-testid=burst]").await;
        s.page.wait_for("window.__burstMs").await;
        s.page.click("[data-testid=misc]").await; // redirect, 204, 3 MB, binary
        s.page.wait_for("document.querySelector('[data-testid=out]').textContent==='misc ok'").await;
        s.after_new_document("document.querySelector('[data-testid=burstnav]').click()").await; // 20 requests racing a navigation
        s.after_new_document("document.querySelector('#back').click()").await;
        s.page.eval("window.__old = 1; document.querySelector('[data-testid=burst]').click(); 1").await; // reload mid-burst
        s.page.call("Page.reload", serde_json::json!({})).await.unwrap();
        s.page.wait_for("!window.__old && document.readyState==='complete'").await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let received = server.api_hits();
    let (log, stats) = s.end().await;
    let all = api(&log);

    println!("server received {received} API requests; recorded {}; body states {:?}; completions {:?}", all.len(), stats.body_states, stats.completions);
    assert!(received >= 200, "scenario too small: {received}");
    assert!(all.len() as u64 >= received, "recorded {} but the server received {received}", all.len());

    // Anything the page consumed (finished normally) must have its body or a deliberate reason not to.
    let consumed: Vec<&&Exchange> = all.iter().filter(|e| e.completion == Completion::Finished).collect();
    let lost: Vec<&&&Exchange> = consumed.iter().filter(|e| matches!(e.body, BodyState::Unavailable { .. })).collect();
    assert!(lost.is_empty(), "bodies lost for consumed responses: {:?}", lost.iter().map(|e| (&e.url, &e.body)).collect::<Vec<_>>());

    // Overall: of every exchange that got a response, at least 98% have the body or a deliberate skip (was 66%).
    // "Got a response" means the page received it: a response still paused when its document went away never reached the page.
    let responded: Vec<&&Exchange> = all.iter().filter(|e| e.status.is_some() && !matches!(e.completion, Completion::Redirect | Completion::CancelledBeforeResponse)).collect();
    let ok = responded.iter().filter(|e| !matches!(e.body, BodyState::Unavailable { .. } | BodyState::NoResponse)).count();
    let rate = 100.0 * ok as f64 / responded.len() as f64;
    println!("body captured or deliberately skipped: {ok}/{} = {rate:.2}%", responded.len());
    assert!(rate >= 98.0, "{rate:.2}%");
    assert!(all.iter().any(|e| e.body == BodyState::TooLarge) && all.iter().any(|e| e.body == BodyState::SkippedBinary) && all.iter().any(|e| e.completion == Completion::Redirect));
    let cut = all.iter().filter(|e| e.completion == Completion::CancelledBeforeResponse).count();
    println!("cut off before the page received a response: {cut}");
    assert!(cut > 0, "the scenario should cut requests off");
}

/// A22: a body that never completes must not block the recorder or any other exchange,
/// and the stall must be reported promptly.
#[tokio::test(flavor = "multi_thread")]
async fn stalled_body_never_blocks_other_exchanges() {
    let server = Server::start(4444);
    let s = Session::start("cap-stall", &server).await;
    let fired = Instant::now();
    s.page.eval("void fetch('/api/stall?cause=stall'); 1").await;

    // While the copy of the stalled body is pending, other requests go through at normal speed.
    let mut slowest = 0f64;
    for i in 0..5 {
        let ms = s.page.eval(&format!("(async () => {{ const t = performance.now(); await (await fetch('/api/echo?cause=during{i}')).text(); return performance.now() - t; }})()")).await.as_f64().unwrap();
        slowest = slowest.max(ms);
    }
    assert!(fired.elapsed() < Duration::from_millis(1900), "the probes must run while the copy is still pending");

    let warned = s.wait_event(Duration::from_secs(6), |e| matches!(e, Event::Warning { code: WarningCode::BodyCopyTimeout, .. })).await.expect("stall was never reported");
    let reported_after = warned.0.duration_since(fired);
    // The recorder keeps working after the timeout.
    s.page.eval("fetch('/api/echo?cause=afterstall').then(r => r.text())").await;
    let copies_left = s.h.cdp.pending();
    let (log, stats) = s.end().await;

    println!("stalled body: other requests took at most {slowest:.1} ms; stall reported after {} ms; copy timeouts {}", reported_after.as_millis(), stats.copy_timeouts);
    assert!(slowest < 100.0, "another exchange was delayed {slowest:.1} ms");
    assert!(reported_after < Duration::from_millis(2500), "{reported_after:?}");
    assert_eq!(stats.copy_timeouts, 1);
    assert_eq!(copies_left, 0, "the timed-out copy must not leave a pending call");
    let all = api(&log);
    let stall = all.iter().find(|e| cause(&e.url) == Some("stall")).expect("stalled exchange must still be recorded at session end");
    assert_eq!(stall.body, BodyState::Unavailable { reason: "timeout".into() });
    assert_eq!(stall.res_body, None, "a partial body must not be stored as if it were complete");
    assert_eq!(stall.completion, Completion::OpenAtSessionEnd);
    assert_eq!(all.iter().filter(|e| cause(&e.url).is_some_and(|c| c.starts_with("during") || c == "afterstall") && e.body == BodyState::Captured).count(), 6);
}

/// KNOWN LIMIT, asserted so it cannot change unnoticed. With Fetch interception Chrome hands a response to
/// the page only when its whole body has arrived. A response that takes longer than the copy timeout
/// reaches the page late and in one piece, and its body is not recorded.
#[tokio::test(flavor = "multi_thread")]
async fn known_limit_slow_response_reaches_the_page_only_when_complete_and_is_not_recorded() {
    let server = Server::start(4450);
    let s = Session::start("cap-slow", &server).await;
    // The server sends headers and half the body at once, the rest 3.5 s later.
    s.page.eval("window.__t0 = performance.now(); void fetch('/api/stall?ms=3500&cause=slow').then(r => { window.__headersAt = performance.now() - window.__t0; return r.text(); }).then(t => { window.__text = t; }); 1").await;
    tokio::time::sleep(Duration::from_millis(2600)).await; // past the 2 s copy timeout
    assert!(s.page.eval("window.__headersAt ?? null").await.is_null(), "if this fails, Chrome now releases the response at timeout: revisit D15");
    s.page.wait_for("window.__text").await;
    let headers_at = s.page.eval("window.__headersAt").await.as_f64().unwrap();
    let text = s.page.eval("window.__text").await;
    let closed = s.wait_event(Duration::from_secs(3), |e| matches!(e, Event::Exchange(x) if x.url.contains("cause=slow"))).await.expect("slow exchange not recorded");
    s.end().await;
    println!("slow response: page received headers after {headers_at:.0} ms (server sent them at ~0 ms); page got the complete body: {text}");
    assert!(headers_at >= 3400.0);
    assert_eq!(text, "{\"partial\":1}", "the page still receives the correct, complete response");
    let Event::Exchange(e) = &closed.1.event else { unreachable!() };
    assert_eq!((e.status, &e.completion), (Some(200), &Completion::Finished));
    assert_eq!(e.body, BodyState::Unavailable { reason: "timeout".into() }, "the body is lost to the recording");
}

/// A23: a streaming response is passed straight through and never copied.
#[tokio::test(flavor = "multi_thread")]
async fn streaming_response_is_not_held_or_copied() {
    let server = Server::start(4445);
    let s = Session::start("cap-sse", &server).await;
    // Read the stream in the page and measure how late each event arrives (server and page share a clock).
    let r = s.page.eval("(async () => { const rd = (await fetch('/api/sse?cause=sse')).body.getReader(); const dec = new TextDecoder(); let n = 0, worst = 0; \
        for (;;) { const { done, value } = await rd.read(); if (done) break; \
          for (const m of dec.decode(value).matchAll(/\"sent\":(\\d+)/g)) { n++; worst = Math.max(worst, Date.now() - Number(m[1])); } } \
        return [n, worst]; })()").await;
    let (events, worst) = (r[0].as_u64().unwrap(), r[1].as_f64().unwrap());
    s.page.eval("fetch('/api/echo?cause=after').then(r => r.text())").await;
    let (log, stats) = s.end().await;
    println!("streaming: {events} events, worst delivery delay {worst} ms; copies started {}", stats.copies_started);
    assert_eq!(events, 5);
    assert!(worst < 50.0, "an event reached the page {worst} ms late: the stream was held");
    let all = api(&log);
    let sse = all.iter().find(|e| cause(&e.url) == Some("sse")).expect("stream not recorded");
    assert_eq!(sse.body, BodyState::SkippedStreaming);
    assert_eq!(sse.res_body, None);
    assert_eq!(sse.status, Some(200));
    assert!(all.iter().any(|e| cause(&e.url) == Some("after") && e.body == BodyState::Captured), "capture must keep working after a stream");
}

/// A21 (capture half): a browser that is alive but frozen ends the capture as unresponsive, and is killed.
#[tokio::test(flavor = "multi_thread")]
async fn hung_browser_ends_the_capture_as_unresponsive() {
    let server = Server::start(4446);
    let s = Session::start("cap-hung", &server).await;
    s.page.click("[data-testid=burst]").await;
    s.page.wait_for("window.__burstMs").await;
    let pid = s.h.browser_pid;

    let frozen = Instant::now();
    suspend(pid);
    let ended = s.wait_event(Duration::from_secs(20), |e| matches!(e, Event::SessionEnded { .. })).await.expect("capture did not end");
    let took = ended.0.duration_since(frozen);
    let Session { h, collector, log, .. } = s;
    collector.await.unwrap();
    h.finished().await;
    println!("hung browser: capture ended after {} ms", took.as_millis());

    assert!(matches!(ended.1.event, Event::SessionEnded { reason: EndReason::BrowserUnresponsive }), "{:?}", ended.1.event);
    assert!(took < Duration::from_secs(15), "{took:?}");
    assert!(!pid_alive(pid), "the frozen browser must be killed");
    let log = log.lock().unwrap();
    assert!(log.iter().filter(|(_, c)| matches!(&c.event, Event::Exchange(e) if e.url.contains("/api/blob") && e.body == BodyState::Captured)).count() == 40, "what was captured before the hang must survive");
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_closed_from_outside_ends_the_capture() {
    let server = Server::start(4447);
    let s = Session::start("cap-closed", &server).await;
    let pid = s.h.browser_pid;
    let _ = s.page.cdp.notify("Browser.close", serde_json::json!({}), None);
    let ended = s.wait_event(Duration::from_secs(10), |e| matches!(e, Event::SessionEnded { .. })).await.expect("capture did not end");
    assert!(matches!(ended.1.event, Event::SessionEnded { reason: EndReason::BrowserClosed | EndReason::BrowserCrashed }));
    let Session { h, collector, .. } = s;
    collector.await.unwrap();
    h.finished().await;
    assert!(!pid_alive(pid));
}

/// Actions, secrets and attribution on a normal flow. Also proves the stream is NOT yet redacted here,
/// so the redaction tests in the next layer are not vacuous.
#[tokio::test(flavor = "multi_thread")]
async fn login_flow_actions_and_attribution() {
    let server = Server::start(4448);
    let password = seeds().into_iter().find(|(k, _)| k == "password").unwrap().1;
    let s = Session::start("cap-flow", &server).await;
    s.page.type_into("#username", "demo").await;
    s.page.type_into("#password", &password).await;
    s.page.click("[data-testid=signin]").await;
    s.page.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('Signed in')").await;
    s.page.type_into("#item", "Widget").await;
    s.page.click("[data-testid=add]").await;
    s.page.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('Added')").await;
    let (log, stats) = s.end().await;
    assert_eq!(stats.rejected_page_messages, 0);

    let mut recs = records(log);
    tf_analyze::attribute(&mut recs);
    let actions: Vec<(u64, &Action)> = recs.iter().filter_map(|r| match &r.event { Event::Action(a) => Some((r.seq, a)), _ => None }).collect();
    let kinds: Vec<(ActionKind, &str)> = actions.iter().map(|(_, a)| (a.action, a.field_name.as_str())).collect();
    assert_eq!(kinds, vec![(ActionKind::Fill, "username"), (ActionKind::Fill, "password"), (ActionKind::Click, ""), (ActionKind::Fill, "item"), (ActionKind::Click, "")]);
    assert_eq!(actions[0].1.value.as_deref(), Some("demo"));
    assert!(actions[1].1.secret && actions[1].1.value.is_none(), "the typed password must never leave the page");
    assert!(!format!("{:?}", actions).contains(&password));

    // Unredacted at this layer: the login request body really contains the password.
    let login = recs.iter().find_map(|r| match &r.event { Event::Exchange(e) if e.url.contains("/api/login") => Some(e), _ => None }).unwrap();
    assert!(login.req_body.as_deref().unwrap().contains(&password));
    assert!(login.res_headers["set-cookie"].contains("sid="), "real Set-Cookie header must be captured");

    let click = |tid: &str| actions.iter().find(|(_, a)| test_id(a) == Some(tid)).unwrap().0;
    let mut ambiguous = 0;
    for r in &recs {
        let Event::Exchange(e) = &r.event else { continue };
        let Some(truth) = cause(&e.url) else { continue };
        println!("{:<6} {:<40} -> {:?}", e.method, e.url.split('?').next().unwrap().rsplit('/').next().unwrap(), e.attribution);
        if let Some(seq) = e.attribution.assertable_action() {
            assert_eq!(seq, click(truth), "confidently attributed to the wrong action: {}", e.url);
        }
        if let Attribution::Ambiguous { candidates } = &e.attribution {
            assert!(candidates.len() >= 2 && candidates.iter().any(|c| c.action_seq == click(truth)), "the true cause must be among the candidates");
            ambiguous += 1;
        }
    }
    assert_eq!(login.attribution.assertable_action(), Some(click("signin")), "{:?}", login.attribution);
    assert_eq!(login.issued_by, actions.iter().find(|(_, a)| test_id(a) == Some("signin")).map(|(_, a)| a.id), "dispatch evidence must name the sign-in click");
    let post = recs.iter().find_map(|r| match &r.event { Event::Exchange(e) if e.method == "POST" && e.url.contains("/api/items") => Some(e), _ => None }).unwrap();
    assert_eq!(post.attribution.assertable_action(), Some(click("add")), "{:?}", post.attribution);
    assert!(ambiguous >= 1, "the follow-up requests after 'add' have several plausible causes and must say so");
}

/// A26: pairs of clicks 20–500 ms apart, each firing a request at once and another 150 ms later.
/// No request may be attributed with assertable confidence to the wrong click.
#[tokio::test(flavor = "multi_thread")]
async fn rapid_successive_clicks_are_never_confidently_misattributed() {
    let server = Server::start(4449);
    let s = Session::start("cap-rapid", &server).await;
    s.page.eval("(() => { for (const n of ['a', 'b']) { const b = document.createElement('button'); b.dataset.testid = 'rc-' + n; b.textContent = 'RC ' + n; \
        b.style.cssText = 'position:fixed;top:10px;width:150px;height:60px;left:' + (n === 'a' ? 10 : 200) + 'px'; \
        b.onclick = () => { const k = window.__k = (window.__k || 0) + 1; \
          fetch('/api/blob?cause=rc-' + n + '&when=now&i=' + k + '&size=10').then(r => r.text()); \
          setTimeout(() => fetch('/api/blob?cause=rc-' + n + '&when=late&i=' + k + '&size=10').then(r => r.text()), 150); }; \
        document.body.appendChild(b); } return 1; })()").await;
    const TRIALS: usize = 5;
    for gap in [20u64, 50, 100, 250, 500] {
        for _ in 0..TRIALS {
            s.page.click_at(85.0, 40.0).await;
            tokio::time::sleep(Duration::from_millis(gap)).await;
            s.page.click_at(275.0, 40.0).await;
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
    }
    let (log, _) = s.end().await;
    let mut recs = records(log);
    tf_analyze::attribute(&mut recs);

    let actions: std::collections::HashMap<u64, (&str, f64)> = recs.iter().filter_map(|r| match &r.event { Event::Action(a) => Some((r.seq, (test_id(a)?, r.wall_ms))), _ => None }).collect();
    assert_eq!(actions.len(), 2 * 5 * TRIALS, "every click must be recorded");
    let (mut wrong, mut now_right, mut now_total, mut late_right, mut late_ambiguous, mut late_total) = (0, 0, 0, 0, 0, 0);
    for r in &recs {
        let Event::Exchange(e) = &r.event else { continue };
        let Some(truth) = cause(&e.url).filter(|c| c.starts_with("rc-")) else { continue };
        let immediate = e.url.contains("when=now");
        if immediate { now_total += 1 } else { late_total += 1 }
        match e.attribution.assertable_action() {
            Some(seq) if actions[&seq].0 == truth => {
                if immediate { now_right += 1 } else { late_right += 1 }
            }
            Some(seq) => { wrong += 1; println!("WRONG: {} attributed to {} ({:?})", e.url, actions[&seq].0, e.attribution); }
            None => if let Attribution::Ambiguous { candidates } = &e.attribution {
                assert!(candidates.iter().any(|c| actions[&c.action_seq].0 == truth), "true cause missing from candidates: {}", e.url);
                if !immediate { late_ambiguous += 1 }
            },
        }
    }
    println!("rapid clicks: {} requests; confidently wrong {wrong}", now_total + late_total);
    println!("  immediate: {now_right}/{now_total} confidently correct");
    println!("  delayed:   {late_right}/{late_total} confidently correct, {late_ambiguous} ambiguous with the true cause among the candidates");
    assert_eq!((now_total, late_total), (2 * 5 * TRIALS, 2 * 5 * TRIALS));
    assert_eq!(wrong, 0);
    assert_eq!(now_right, now_total, "every request issued during a click's dispatch must be attributed to that click");
    let late_by: Vec<_> = recs.iter().filter_map(|r| match &r.event { Event::Exchange(e) if e.url.contains("when=late") => e.issued_by, _ => None }).collect();
    assert!(late_by.is_empty(), "a timer-fired request must never carry dispatch evidence: {late_by:?}");
}
