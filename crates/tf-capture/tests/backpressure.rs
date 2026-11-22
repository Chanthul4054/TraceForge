//! Day 2 increment 4: every queue is bounded. A full queue makes the stage before it wait; nothing is dropped.
//! The one thing given up is a body that finds no room within the copy limit, and that is recorded explicitly.
//! Each test compares what the server sent with what was recorded: zero silent loss.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tf_capture::browser::chrome_path;
use tf_capture::capture::{start, Handle, Limits, Options};
use tf_capture::network::{Stats, MAX_BODY, OVERLOADED};
use tf_capture::testkit::{memory_mb, temp_root, Page, Server};
use tf_model::*;
use tokio::task::JoinHandle;

static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// A recording whose consumer the test controls: it can be paused (a stuck disk) or slowed (a slow one).
struct Rig {
    h: Handle,
    page: Page,
    paused: Arc<AtomicBool>,
    delay_ms: Arc<AtomicU64>,
    /// Events in arrival order. Bodies are dropped after their length is noted, as a writer would.
    log: Arc<Mutex<Vec<(Event, usize)>>>,
    consumer: JoinHandle<()>,
    _gate: tokio::sync::SemaphorePermit<'static>,
}

impl Rig {
    async fn start(name: &str, server: &Server, limits: Limits) -> Rig {
        let _gate = GATE.acquire().await.unwrap();
        let mut h = start(Options { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", profiles_root: temp_root(name), limits, resolver: Default::default() }).await.unwrap();
        let (_, closed) = tokio::sync::mpsc::channel(1);
        let mut events = std::mem::replace(&mut h.events, closed);
        let (paused, delay_ms, log) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), Arc::new(Mutex::new(Vec::new())));
        let (p, d, l) = (paused.clone(), delay_ms.clone(), log.clone());
        let consumer = tokio::spawn(async move {
            loop {
                let Some(mut c) = events.recv().await else { break };
                // Stuck with the event in hand: nothing is finished, so nothing gives its room back.
                while p.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                tokio::time::sleep(Duration::from_millis(d.load(Ordering::SeqCst))).await; // the "write"
                let len = match &mut c.event {
                    Event::Exchange(e) => e.res_body.take().map_or(0, |b| b.len()),
                    _ => 0,
                };
                l.lock().unwrap().push((c.event.clone(), len));
                // `c` is dropped here: only now does its body's room go back to the budget.
            }
        });
        let page = Page { cdp: h.cdp.clone(), session: h.page.clone() };
        page.wait_for("location.pathname==='/' && document.readyState==='complete'").await;
        // `go(n, size)`: n parallel requests of `size` bytes each, every body read to the end.
        page.eval("window.go = (n, size, tag) => { window.__done = false; const t0 = performance.now(); return Promise.all(Array.from({length: n}, (_, i) => fetch(`/api/blob?i=${i}&size=${size}&tag=${tag || ''}`).then(r => r.text()).then(t => t.length))).then(l => { window.__lens = l; window.__took = performance.now() - t0; window.__done = true; }); }; 1").await;
        Rig { h, page, paused, delay_ms, log, consumer, _gate }
    }
    fn go(&self, n: usize, size: usize) -> String {
        format!("window.go({n}, {size}); 1")
    }
    async fn done(&self) {
        self.page.wait_for("window.__done === true").await;
    }
    async fn end(mut self) -> (Vec<(Event, usize)>, Stats) {
        self.h.stop();
        self.paused.store(false, Ordering::SeqCst);
        self.consumer.await.unwrap();
        let stats = self.h.finished().await;
        let log = std::mem::take(&mut *self.log.lock().unwrap());
        (log, stats)
    }
}

fn blob_hits(server: &Server) -> u64 {
    serde_json::from_str::<serde_json::Value>(&server.get("/__hits").unwrap()).unwrap()["blobHits"].as_u64().unwrap()
}
fn blobs(log: &[(Event, usize)]) -> Vec<(&Exchange, usize)> {
    log.iter().filter_map(|(e, len)| match e { Event::Exchange(x) if x.url.contains("/api/blob") => Some((x, *len)), _ => None }).collect()
}
fn captured(log: &[(Event, usize)]) -> usize {
    blobs(log).iter().filter(|(e, len)| e.body == BodyState::Captured && *len > 0).count()
}
fn ended(log: &[(Event, usize)]) -> Option<EndReason> {
    match log.last() {
        Some((Event::SessionEnded { reason }, _)) => Some(*reason),
        _ => None,
    }
}
fn overload_warning(log: &[(Event, usize)]) -> Option<&str> {
    log.iter().find_map(|(e, _)| match e { Event::Warning { code: WarningCode::RecorderOverloaded, detail } => Some(detail.as_str()), _ => None })
}

/// Bursty traffic through queues far smaller than a burst.
#[tokio::test(flavor = "multi_thread")]
async fn bursts_through_tiny_queues_lose_nothing() {
    let server = Server::start(4480);
    let r = Rig::start("bp-burst", &server, Limits { event_queue: 16, out_queue: 2, ..Default::default() }).await;
    r.delay_ms.store(1, Ordering::SeqCst);
    for _ in 0..10 {
        r.page.eval(&r.go(40, 20_000)).await;
        r.done().await;
    }
    let (log, stats) = r.end().await;
    println!("bursts: server sent {}, recorded with body {}; the capture waited {} times, {} ms in total; {} copies waited for memory", blob_hits(&server), captured(&log), stats.backpressure_waits, stats.backpressure_ms, stats.body_budget_waits);
    assert_eq!((blob_hits(&server), captured(&log)), (400, 400));
    assert!(stats.backpressure_waits > 0, "the queues never filled: this test did not exercise backpressure");
    assert_eq!((stats.bodies_overloaded, stats.copy_timeouts, ended(&log)), (0, 0, Some(EndReason::Stopped)));
}

/// The consumer stops completely for a while (a stuck disk) with traffic in full flow, then comes back.
#[tokio::test(flavor = "multi_thread")]
async fn full_queues_make_the_browser_wait_and_lose_nothing() {
    let server = Server::start(4481);
    let r = Rig::start("bp-full", &server, Limits { event_queue: 16, out_queue: 2, ..Default::default() }).await;
    r.paused.store(true, Ordering::SeqCst);
    r.page.eval(&r.go(200, 20_000)).await;
    // No call into the page while the consumer is stuck: with every queue full the pipe is not being read,
    // so a call would only get its reply afterwards.
    let seen_before = r.log.lock().unwrap().len();
    tokio::time::sleep(Duration::from_secs(4)).await;
    let seen_while_stuck = r.log.lock().unwrap().len() - seen_before;
    r.paused.store(false, Ordering::SeqCst);
    r.done().await;
    let page_took = r.page.eval("window.__took").await.as_f64().unwrap();
    let (log, stats) = r.end().await;
    println!("full queues: consumer stuck 4 s ({seen_while_stuck} events consumed meanwhile); the page's 200 requests took {page_took:.0} ms; server sent {}, recorded with body {}; waited {} ms; warning: {:?}", blob_hits(&server), captured(&log), stats.backpressure_ms, overload_warning(&log));
    assert_eq!(seen_while_stuck, 0, "precondition: the consumer really was stuck");
    assert!(page_took >= 3500.0, "with every queue full the page's requests must wait, not vanish: {page_took:.0} ms");
    assert_eq!((blob_hits(&server), captured(&log)), (200, 200));
    assert!(stats.backpressure_ms >= 3000, "{}", stats.backpressure_ms);
    assert_eq!(ended(&log), Some(EndReason::Stopped), "a recorder that fell behind must not mistake itself for a hung browser");
    assert!(overload_warning(&log).is_some(), "falling behind is reported in the session");
}

/// More body bytes in flight than the budget allows: copies wait their turn, memory stays bounded.
#[tokio::test(flavor = "multi_thread")]
async fn large_bodies_wait_for_room_and_are_all_recorded() {
    let server = Server::start(4482);
    let r = Rig::start("bp-large", &server, Limits { body_bytes: 4 << 20, ..Default::default() }).await;
    r.delay_ms.store(20, Ordering::SeqCst);
    let before = memory_mb().1;
    r.page.eval(&r.go(40, 1_500_000)).await; // 60 MB at once against a 4 MB budget
    r.done().await;
    let lens = r.page.eval("window.__lens.every(l => l > 1500000)").await;
    let (log, stats) = r.end().await;
    let grew = memory_mb().1 - before;
    println!("large bodies: 40 x 1.5 MB against a 4 MB budget; recorded with body {}; {} copies waited for room; recorder peak memory grew {grew:.1} MB", captured(&log), stats.body_budget_waits);
    assert_eq!(lens, true, "the page received every body whole");
    assert_eq!((blob_hits(&server), captured(&log), stats.bodies_overloaded), (40, 40, 0));
    assert!(blobs(&log).iter().all(|(_, len)| *len > 1_500_000));
    assert!(stats.body_budget_waits > 0, "the budget never filled: this test did not exercise it");
    assert!(grew < 45.0, "60 MB of bodies must not be held at once: peak grew {grew:.1} MB");
}

/// Explicit overflow: the consumer is stuck for longer than a copy may wait for room. The body that found no
/// room is recorded as unavailable with the reason, listed as a replay blocker, and the page still gets it.
#[tokio::test(flavor = "multi_thread")]
async fn body_that_finds_no_room_is_marked_not_dropped() {
    let server = Server::start(4483);
    let r = Rig::start("bp-overflow", &server, Limits { body_bytes: MAX_BODY, ..Default::default() }).await;
    r.paused.store(true, Ordering::SeqCst);
    r.page.eval("window.first = fetch('/api/blob?i=1&size=1500000&tag=first').then(r => r.text()).then(t => t.length); 1").await;
    assert!(r.page.eval("window.first").await.as_u64().unwrap() > 1_500_000);
    tokio::time::sleep(Duration::from_millis(600)).await; // its record is now queued, holding its room
    let asked = Instant::now();
    r.page.eval("window.second = fetch('/api/blob?i=2&size=1500000&tag=second').then(r => r.text()).then(t => t.length); 1").await;
    // The page waits for the copy limit by design: wait as long as the bound asserted below, not the default budget.
    let got = r.page.eval_within("window.second", Duration::from_secs(40)).await.as_u64().unwrap();
    let waited = asked.elapsed();
    let (log, stats) = r.end().await;
    let find = |tag: &str| blobs(&log).into_iter().find(|(e, _)| e.url.contains(tag)).unwrap();
    let (first, second) = (find("tag=first"), find("tag=second"));
    println!("overflow: page got the second body ({got} bytes) after {:.1} s; recorded {:?}; blocker: {:?}; warning: {:?}", waited.as_secs_f64(), second.0.body, tf_analyze::replay_blocker(second.0), overload_warning(&log));
    assert!(first.0.body == BodyState::Captured && first.1 > 1_500_000);
    assert_eq!(second.0.body, BodyState::Unavailable { reason: OVERLOADED.into() });
    assert!(got > 1_500_000, "the page must still receive the response");
    assert!(waited >= Duration::from_secs(29) && waited < Duration::from_secs(40), "{waited:?}");
    assert!(tf_analyze::replay_blocker(second.0).is_some_and(|why| why.contains("overloaded")), "a generated test must not silently lack this fixture");
    assert_eq!(stats.bodies_overloaded, 1);
    assert!(overload_warning(&log).is_some_and(|d| d.contains("1 could not be held")));
}

/// Stop while requests are in flight and the consumer is slow.
#[tokio::test(flavor = "multi_thread")]
async fn cancellation_during_active_recording_is_clean() {
    let server = Server::start(4484);
    let r = Rig::start("bp-cancel", &server, Limits { event_queue: 64, out_queue: 8, ..Default::default() }).await;
    r.delay_ms.store(3, Ordering::SeqCst);
    r.page.eval(&r.go(400, 20_000)).await;
    let waiting = Instant::now();
    while blob_hits(&server) < 120 {
        assert!(waiting.elapsed() < Duration::from_secs(20), "traffic never started");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let cdp = r.h.cdp.clone();
    let stopping = Instant::now();
    let (log, stats) = r.end().await;
    let took = stopping.elapsed();
    let sent = blob_hits(&server);
    let all = blobs(&log);
    let by_state = |want: fn(&Exchange) -> bool| all.iter().filter(|(e, _)| want(e)).count();
    println!("cancel: stopped with traffic in flight; server received {sent}, recorded {}: {} with body, {} explicitly without; shutdown took {} ms; waits {}", all.len(), captured(&log), all.len() - captured(&log), took.as_millis(), stats.backpressure_waits);
    assert_eq!(ended(&log), Some(EndReason::Stopped), "the end marker is the last record");
    assert!(all.len() as u64 >= sent, "every request the server received is recorded: {} < {sent}", all.len());
    assert_eq!(by_state(|e| e.completion == Completion::Finished && e.body != BodyState::Captured), 0, "a response the page finished reading has its body");
    assert_eq!(by_state(|e| e.body == BodyState::Captured && e.res_body.is_some()), 0, "(bodies were taken by the consumer)");
    assert!(all.iter().all(|(e, len)| (e.body == BodyState::Captured) == (*len > 0)), "body state and body always agree");
    assert_eq!(cdp.pending(), 0, "no call left waiting");
    assert!(took < Duration::from_secs(20), "{took:?}");
}

/// Stop while the consumer is stuck with a queue full of finished work: all of it is delivered, then the end.
#[tokio::test(flavor = "multi_thread")]
async fn graceful_shutdown_delivers_every_pending_event() {
    let server = Server::start(4485);
    let mut r = Rig::start("bp-drain", &server, Limits::default()).await;
    r.paused.store(true, Ordering::SeqCst);
    r.page.eval(&r.go(100, 20_000)).await;
    r.done().await;
    tokio::time::sleep(Duration::from_millis(600)).await; // exchanges closed and queued
    let before = r.log.lock().unwrap().len();
    r.h.stop();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(r.log.lock().unwrap().len(), before, "precondition: the consumer really was stuck during the stop");
    let (log, _) = r.end().await;
    println!("drain: {} events were pending at stop; server sent {}, recorded with body {}", log.len() - before, blob_hits(&server), captured(&log));
    assert_eq!((blob_hits(&server), captured(&log)), (100, 100));
    assert_eq!(ended(&log), Some(EndReason::Stopped));
    assert_eq!(log.iter().filter(|(e, _)| matches!(e, Event::SessionEnded { .. })).count(), 1);
}
