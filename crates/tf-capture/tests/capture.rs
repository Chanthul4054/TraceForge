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

// ───────── Body copying with a 30 s limit: the ten required regression tests (R1–R10) ─────────

/// R1: fast ordinary JSON response. Recorded exactly as the page received it, with negligible delay.
#[tokio::test(flavor = "multi_thread")]
async fn r01_fast_json_response_is_captured_exactly() {
    let server = Server::start(4451);
    let s = Session::start("r01", &server).await;
    let r = s.page.eval("(async () => { const t = performance.now(); const text = await (await fetch('/api/echo?cause=fast')).text(); return [performance.now() - t, text]; })()").await;
    let (ms, text) = (r[0].as_f64().unwrap(), r[1].as_str().unwrap().to_string());
    s.wait_event(Duration::from_secs(2), |e| matches!(e, Event::Exchange(x) if x.url.contains("cause=fast"))).await.expect("exchange not closed");
    let (log, stats) = s.end().await;
    let all = api(&log);
    let e = all.iter().find(|e| cause(&e.url) == Some("fast")).unwrap();
    println!("R1 fast JSON: page had the full response after {ms:.1} ms");
    assert_eq!((e.status, &e.body, &e.completion), (Some(200), &BodyState::Captured, &Completion::Finished));
    assert_eq!(e.res_body.as_deref(), Some(text.as_str()), "the recorded body must be byte-for-byte what the page received");
    assert_eq!(e.res_headers["content-type"], "application/json");
    assert!(ms < 100.0 && stats.copy_timeouts == 0);
    assert!(tf_analyze::replay_blocker(e).is_none());
}

/// R2: a slow response that completes inside the limit is recorded whole. (At 2 s this body was lost.)
/// Still true and asserted: the page receives it only once it is complete.
#[tokio::test(flavor = "multi_thread")]
async fn r02_slow_response_within_the_limit_is_captured_whole() {
    let server = Server::start(4450);
    let s = Session::start("r02", &server).await;
    // The server sends headers and half the body at once, the rest 3.5 s later.
    s.page.eval("window.__t0 = performance.now(); void fetch('/api/stall?ms=3500&cause=slow').then(r => { window.__headersAt = performance.now() - window.__t0; return r.text(); }).then(t => { window.__text = t; }); 1").await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let probe = s.page.eval("(async () => { const t = performance.now(); await (await fetch('/api/echo?cause=probe')).text(); return performance.now() - t; })()").await.as_f64().unwrap();
    s.page.wait_for("window.__text").await;
    let headers_at = s.page.eval("window.__headersAt").await.as_f64().unwrap();
    let closed = s.wait_event(Duration::from_secs(3), |e| matches!(e, Event::Exchange(x) if x.url.contains("cause=slow"))).await.expect("slow exchange not recorded");
    let (_, stats) = s.end().await;
    let Event::Exchange(e) = &closed.1.event else { unreachable!() };
    println!("R2 slow response: body complete at 3500 ms, page received it at {headers_at:.0} ms, recorded {:?}; an unrelated request meanwhile took {probe:.1} ms", e.body);
    assert_eq!((e.status, &e.body, &e.completion), (Some(200), &BodyState::Captured, &Completion::Finished));
    assert_eq!(e.res_body.as_deref(), Some("{\"partial\":1}"));
    assert!(probe < 100.0, "a slow response delayed an unrelated request by {probe:.1} ms");
    assert_eq!(stats.copy_timeouts, 0);
    // Known and unchanged: Chrome hands a paused response to the page only when its body is complete.
    assert!(headers_at >= 3400.0, "if this fails, Chrome now streams paused responses: revisit D15");
}

/// R3: a response that takes longer than the limit. At 30 s the body is marked unavailable and reported;
/// the page still gets its (correct, complete) response when the server finishes.
#[tokio::test(flavor = "multi_thread")]
async fn r03_response_exceeding_the_limit_is_marked_unavailable() {
    let server = Server::start(4452);
    let s = Session::start("r03", &server).await;
    let fired = Instant::now();
    s.page.eval("void fetch('/api/stall?ms=33000&cause=over').then(r => r.text()).then(t => { window.__text = t; }); 1").await;
    let warned = s.wait_event(Duration::from_secs(40), |e| matches!(e, Event::Warning { code: WarningCode::BodyCopyTimeout, .. })).await.expect("timeout never reported");
    let reported = warned.0.duration_since(fired);
    assert!(s.log.lock().unwrap().iter().all(|(_, c)| !matches!(c.event, Event::SessionEnded { .. })), "a long copy must not look like a hung browser");
    for _ in 0..400 {
        if !s.page.eval("window.__text ?? null").await.is_null() { break; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let text = s.page.eval("window.__text ?? null").await;
    let closed = s.wait_event(Duration::from_secs(3), |e| matches!(e, Event::Exchange(x) if x.url.contains("cause=over"))).await.expect("exchange not recorded");
    let (log, stats) = s.end().await;
    let Event::Exchange(e) = &closed.1.event else { unreachable!() };
    println!("R3 over the limit: reported unavailable after {:.1} s; page then received {text}; recorded {:?} / {:?}", reported.as_secs_f64(), e.body, e.completion);
    assert!(reported >= Duration::from_millis(29_500) && reported < Duration::from_millis(31_500), "{reported:?}");
    assert_eq!(text, "{\"partial\":1}", "the page must still receive the complete response");
    assert_eq!(e.body, BodyState::Unavailable { reason: "timeout".into() });
    assert_eq!((e.res_body.as_deref(), e.status, &e.completion), (None, Some(200), &Completion::Finished));
    assert_eq!(stats.copy_timeouts, 1);
    // The gap is visible to whatever generates a test from this session.
    let blockers = tf_analyze::replay_blockers(&records(log));
    assert!(blockers.iter().any(|b| b.url.contains("cause=over") && b.reason.contains("timeout")), "{blockers:?}");
}

/// R4: a response that never completes. Bounded at 30 s, reported, recording carries on, nothing left waiting.
#[tokio::test(flavor = "multi_thread")]
async fn r04_response_that_never_completes_is_bounded() {
    let server = Server::start(4444);
    let s = Session::start("r04", &server).await;
    let fired = Instant::now();
    s.page.eval("void fetch('/api/stall?cause=never'); 1").await;
    let warned = s.wait_event(Duration::from_secs(40), |e| matches!(e, Event::Warning { code: WarningCode::BodyCopyTimeout, .. })).await.expect("stall was never reported");
    let reported = warned.0.duration_since(fired);
    // Still recording normally afterwards.
    s.page.eval("fetch('/api/echo?cause=afterstall').then(r => r.text())").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let pending = s.h.cdp.pending();
    let still_running = s.log.lock().unwrap().iter().all(|(_, c)| !matches!(c.event, Event::SessionEnded { .. }));
    let (log, stats) = s.end().await;
    let all = api(&log);
    let stall = all.iter().find(|e| cause(&e.url) == Some("never")).expect("the stalled exchange must still be recorded at session end");
    println!("R4 never completes: reported after {:.1} s; recorded {:?} / {:?}; calls still waiting {pending}", reported.as_secs_f64(), stall.body, stall.completion);
    assert!(reported >= Duration::from_millis(29_500) && reported < Duration::from_millis(31_500), "{reported:?}");
    assert!(still_running && pending <= 1, "only a heartbeat may be in flight, not the abandoned copy");
    assert_eq!(stall.body, BodyState::Unavailable { reason: "timeout".into() });
    assert_eq!((stall.res_body.as_deref(), &stall.completion), (None, &Completion::OpenAtSessionEnd), "a partial body must not be stored as if it were complete");
    assert_eq!(stats.copy_timeouts, 1);
    assert!(all.iter().any(|e| cause(&e.url) == Some("afterstall") && e.body == BodyState::Captured));
    assert!(tf_analyze::replay_blocker(stall).is_some());
}

/// R6: NDJSON delivered in several chunks is passed straight through, never buffered.
#[tokio::test(flavor = "multi_thread")]
async fn r06_ndjson_stream_is_passed_through() {
    let server = Server::start(4453);
    let s = Session::start("r06", &server).await;
    let r = s.page.eval("(async () => { const rd = (await fetch('/api/ndjson?cause=ndjson')).body.getReader(); const dec = new TextDecoder(); let n = 0, worst = 0, chunks = 0; \
        for (;;) { const { done, value } = await rd.read(); if (done) break; chunks++; \
          for (const m of dec.decode(value).matchAll(/\"sent\":(\\d+)/g)) { n++; worst = Math.max(worst, Date.now() - Number(m[1])); } } \
        return [n, worst, chunks]; })()").await;
    let (lines, worst, chunks) = (r[0].as_u64().unwrap(), r[1].as_f64().unwrap(), r[2].as_u64().unwrap());
    let (log, stats) = s.end().await;
    let all = api(&log);
    let e = all.iter().find(|e| cause(&e.url) == Some("ndjson")).expect("stream not recorded");
    println!("R6 NDJSON: {lines} lines in {chunks} chunks, worst delivery delay {worst} ms; recorded {:?}", e.body);
    assert_eq!(lines, 5);
    assert!(chunks >= 3, "arrived in {chunks} chunk(s): the stream was buffered");
    assert!(worst < 50.0, "a line reached the page {worst} ms late");
    assert_eq!((e.status, &e.body, e.res_body.as_deref()), (Some(200), &BodyState::SkippedStreaming, None));
    assert_eq!(e.res_headers["content-type"], "application/x-ndjson", "safe metadata is still recorded");
    assert_eq!(stats.copy_timeouts, 0);
    assert!(tf_analyze::replay_blocker(e).is_some_and(|r| r.contains("streaming")));
}

/// R7: a WebSocket works normally and is explicitly flagged as not recorded.
#[tokio::test(flavor = "multi_thread")]
async fn r07_websocket_is_detected_and_flagged() {
    let server = Server::start(4454);
    let s = Session::start("r07", &server).await;
    s.page.eval("(() => { const ws = new WebSocket('ws://' + location.host + '/ws?room=1'); ws.onmessage = m => { window.__ws = m.data; }; return 1; })()").await;
    s.page.wait_for("window.__ws").await;
    let got = s.page.eval("window.__ws").await;
    let flagged = s.wait_event(Duration::from_secs(2), |e| matches!(e, Event::Warning { code: WarningCode::WebSocketNotRecorded, .. })).await.expect("WebSocket was not flagged");
    let (log, _) = s.end().await;
    let Event::Warning { detail, .. } = &flagged.1.event else { unreachable!() };
    println!("R7 WebSocket: page received {got}; flagged as not recorded: {detail}");
    assert_eq!(got, "hello from ws", "the socket itself must work untouched");
    assert!(detail.starts_with("ws://") && detail.contains("/ws?room=1"));
    assert!(log.iter().all(|c| !matches!(&c.event, Event::Exchange(e) if e.res_body.as_deref().is_some_and(|b| b.contains("hello from ws")))), "frames must not be recorded");
}

/// R8: a 100 MB download is streamed to the page and never buffered by the recorder.
#[tokio::test(flavor = "multi_thread")]
async fn r08_large_download_is_not_buffered() {
    let server = Server::start(4455);
    let s = Session::start("r08", &server).await;
    let peak_before = tf_capture::testkit::memory_mb().1;
    let r = s.page.eval("(async () => { const t = performance.now(); const rd = (await fetch('/api/download?mb=100&cause=dl')).body.getReader(); let first = 0, bytes = 0; \
        for (;;) { const { done, value } = await rd.read(); if (done) break; if (!first) first = performance.now() - t; bytes += value.length; } \
        return [first, performance.now() - t, bytes]; })()").await;
    let (first, total, bytes) = (r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_u64().unwrap());
    let grew = tf_capture::testkit::memory_mb().1 - peak_before;
    let (log, stats) = s.end().await;
    let all = api(&log);
    let e = all.iter().find(|e| cause(&e.url) == Some("dl")).expect("download not recorded");
    println!("R8 download: {} MB, first bytes after {first:.0} ms, done after {total:.0} ms; recorder peak memory grew {grew:.1} MB; recorded {:?}", bytes / 1048576, e.body);
    assert_eq!(bytes, 100 * 1048576);
    assert!(first < total / 2.0, "the page saw nothing until the end: the download was held");
    assert!(grew < 40.0, "recorder memory grew {grew:.1} MB during a 100 MB download");
    assert_eq!((e.status, &e.body, e.res_body.as_deref()), (Some(200), &BodyState::SkippedDownload, None));
    assert_eq!(e.res_headers["content-length"], "104857600", "safe metadata is still recorded");
    // The only copies are for the app's own polling calls: none was started for the download.
    assert!(stats.copies_started <= all.iter().filter(|e| cause(&e.url) != Some("dl")).count(), "a copy was attempted for the download");
    assert!(tf_analyze::replay_blocker(e).is_some_and(|r| r.contains("download")));
}

/// R9: navigation while a body copy is active. The navigation is not held up, the copy is cancelled
/// (it does not wait out its 30 s), and recording continues on the new page.
#[tokio::test(flavor = "multi_thread")]
async fn r09_navigation_during_an_active_body_copy() {
    let server = Server::start(4456);
    let s = Session::start("r09", &server).await;
    s.page.eval("void fetch('/api/stall?ms=20000&cause=navcopy'); 1").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(s.h.cdp.pending() >= 1, "precondition: a copy is in flight");
    let t = Instant::now();
    s.after_new_document("location.href = '/page2.html'; 1").await;
    let nav = t.elapsed();
    let closed = s.wait_event(Duration::from_secs(2), |e| matches!(e, Event::Exchange(x) if x.url.contains("cause=navcopy"))).await.expect("the cut-off exchange was not recorded");
    // The browser still answers and the new page is recorded.
    s.page.click("[data-testid=echo]").await;
    s.page.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('echo:')").await;
    let mut pending = usize::MAX;
    for _ in 0..40 {
        pending = s.h.cdp.pending();
        if pending == 0 { break; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (log, stats) = s.end().await;
    let Event::Exchange(e) = &closed.1.event else { unreachable!() };
    println!("R9 navigation during a copy: navigation took {} ms; exchange recorded {:?} / {:?}; calls left waiting {pending}", nav.as_millis(), e.body, e.completion);
    assert!(nav < Duration::from_secs(2), "navigation was held up for {nav:?}");
    assert_eq!(e.completion, Completion::CancelledBeforeResponse);
    assert!(matches!(e.body, BodyState::Unavailable { .. }) && e.res_body.is_none());
    assert_eq!(pending, 0, "the cancelled copy must not keep a call waiting");
    assert_eq!(stats.copy_timeouts, 0, "cancelled, not timed out");
    assert!(api(&log).iter().any(|e| cause(&e.url) == Some("echo") && e.body == BodyState::Captured));
    assert!(tf_analyze::replay_blocker(e).is_none(), "the page never received this response, so replay needs no fixture for it");
}

/// R10: twenty concurrent requests while another response is stalled. None of them waits for it.
#[tokio::test(flavor = "multi_thread")]
async fn r10_concurrent_requests_are_not_blocked_by_a_stalled_one() {
    let server = Server::start(4457);
    let s = Session::start("r10", &server).await;
    s.page.eval("void fetch('/api/stall?cause=stalled'); 1").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = s.page.eval("(async () => { const t = performance.now(); const each = await Promise.all(Array.from({ length: 20 }, async (_, i) => { const t1 = performance.now(); await (await fetch('/api/echo?cause=c' + i)).text(); return performance.now() - t1; })); return [performance.now() - t, Math.max(...each)]; })()").await;
    let (total, slowest) = (r[0].as_f64().unwrap(), r[1].as_f64().unwrap());
    let in_flight = s.h.cdp.pending();
    let (log, stats) = s.end().await;
    let all = api(&log);
    let done = all.iter().filter(|e| cause(&e.url).is_some_and(|c| c.starts_with('c')) && e.body == BodyState::Captured).count();
    let stalled = all.iter().find(|e| cause(&e.url) == Some("stalled")).unwrap();
    println!("R10 concurrent with one stalled: 20 requests in {total:.0} ms, slowest {slowest:.0} ms; stalled one recorded {:?} / {:?}", stalled.body, stalled.completion);
    assert_eq!(done, 20);
    assert!(slowest < 250.0, "a request waited {slowest:.0} ms behind a stalled one");
    assert!(in_flight >= 1, "the stalled copy should still be in flight, bounded by its timeout");
    assert_eq!(stats.copy_timeouts, 0);
    assert!(matches!(stalled.body, BodyState::Unavailable { .. }) && stalled.res_body.is_none() && stalled.completion == Completion::OpenAtSessionEnd);
}

/// R5 / A23: an SSE response with several events is passed straight through and never copied.
#[tokio::test(flavor = "multi_thread")]
async fn r05_sse_stream_is_passed_through() {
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
