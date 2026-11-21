//! The capture loop: one browser, one page, a stream of model events.
//!
//! Events leave this module unredacted, in memory only. Redaction and persistence are the caller's job.
use crate::browser::Browser;
use crate::cdp::{Cdp, CdpError, EVENT_QUEUE};
use crate::network::{now_ms, BodyResult, Captured, Network, Stats};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tf_model::*;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

const RECORDER_JS: &str = include_str!("recorder.js");
/// The recorder runs in its own JavaScript world: the page cannot see it, call its binding or change what it sees.
const WORLD: &str = "__tf";
/// Playwright's own in-page selector engine (see scripts/vendor-playwright-engine.mjs).
const ENGINE_JS: &str = include_str!("../vendor/playwright-injected.js");
pub const ENGINE_VERSION: &str = include_str!("../vendor/playwright-injected.version");
/// Evaluated in the recorder's world when it asks for the engine: builds it and hands it over.
static ENGINE_INSTALL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let options = json!({"isUnderTest": false, "sdkLanguage": "javascript", "testIdAttributeName": "data-testid", "stableRafCount": 1,
                         "browserName": "chromium", "shouldPrependErrorPrefix": false, "isUtilityWorld": true, "customEngines": []});
    format!("(() => {{ const module = {{}};\n{ENGINE_JS}\nglobalThis.__tfEngine(() => new (module.exports.InjectedScript())(globalThis, {options})); }})()")
});
const TICK: Duration = Duration::from_millis(50);
const HEARTBEAT_EVERY: Duration = Duration::from_secs(2);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(4);
/// No heartbeat answer for this long: the browser is hung.
pub const UNRESPONSIVE_AFTER: Duration = Duration::from_secs(10);
/// An action waits this long for the page to report the end of its dispatch; after that the evidence is dropped.
const ACTION_END_WAIT: Duration = Duration::from_millis(250);
const MAX_PAGE_MESSAGE: usize = 64 * 1024;

pub struct Options {
    pub chrome: PathBuf,
    pub headless: bool,
    pub url: String,
    pub profiles_root: PathBuf,
    pub limits: Limits,
    pub resolver: Resolver,
}

/// How the page-side locator resolver behaves. The defaults are the ones the evidence in DAY2.md supports;
/// the switches exist so that the evidence can be reproduced.
#[derive(Debug, Clone, Copy)]
pub struct Resolver {
    /// Check an element's locator ahead of the action when the pointer rests on it or focus enters it.
    pub speculate: bool,
    /// How long the pointer must rest on an element before it is checked ahead.
    pub rest_ms: u32,
}
impl Default for Resolver {
    fn default() -> Self {
        Resolver { speculate: true, rest_ms: 40 }
    }
}

/// Bounds on what the recorder holds in memory. Every queue is bounded. A full queue makes the stage before it
/// wait, back to the browser; nothing is dropped. The one thing that is given up, explicitly, is a response
/// body that finds no room within `BODY_TIMEOUT`: it is recorded as unavailable and reported as a replay blocker.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Browser events waiting for the capture loop.
    pub event_queue: usize,
    /// Captured events waiting for the consumer (redaction and disk).
    pub out_queue: usize,
    /// Response body text held at once, from copy to written record.
    pub body_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        // 128 MB: 64 responses of undeclared length can be copied at once before the next one waits.
        Limits { event_queue: EVENT_QUEUE, out_queue: 1024, body_bytes: 128 << 20 }
    }
}

#[derive(Debug)]
pub enum StartError {
    Io(std::io::Error),
    Cdp(CdpError),
}
impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::Io(e) => write!(f, "could not start the browser: {e}"),
            StartError::Cdp(e) => write!(f, "browser did not accept the recording setup: {e}"),
        }
    }
}
impl std::error::Error for StartError {}
impl From<std::io::Error> for StartError {
    fn from(e: std::io::Error) -> Self {
        StartError::Io(e)
    }
}
impl From<CdpError> for StartError {
    fn from(e: CdpError) -> Self {
        StartError::Cdp(e)
    }
}

pub struct Handle {
    pub cdp: Cdp,
    /// CDP session id of the recorded page.
    pub page: String,
    pub browser_pid: u32,
    /// Ends after `SessionEnded`.
    pub events: mpsc::Receiver<Captured>,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<Stats>,
}

impl Handle {
    /// Ask the capture to end. Events keep arriving until `SessionEnded`.
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
    /// Wait for the browser to be gone and its profile deleted.
    pub async fn finished(self) -> Stats {
        self.task.await.unwrap_or_default()
    }
}

pub async fn start(opts: Options) -> Result<Handle, StartError> {
    let mut browser = Browser::launch(&opts.chrome, opts.headless, &opts.profiles_root)?;
    let browser_pid = browser.pid();
    let (cdp, events) = Cdp::connect_with(browser.to_browser.take().expect("fresh browser"), browser.from_browser.take().expect("fresh browser"), opts.limits.event_queue);

    let version = cdp.call("Browser.getVersion", json!({}), None).await?;
    let targets = cdp.call("Target.getTargets", json!({}), None).await?;
    let target = match targets["targetInfos"].as_array().and_then(|a| a.iter().find(|t| t["type"] == "page")) {
        Some(t) => t["targetId"].clone(),
        None => cdp.call("Target.createTarget", json!({"url": "about:blank"}), None).await?["targetId"].clone(),
    };
    let page = cdp.call("Target.attachToTarget", json!({"targetId": target, "flatten": true}), None).await?["sessionId"].as_str().unwrap_or_default().to_string();
    let s = Some(page.as_str());
    for (method, params) in [
        ("Page.enable", json!({})),
        ("Runtime.enable", json!({})),
        ("Inspector.enable", json!({})),
        ("Network.enable", json!({})),
        ("Fetch.enable", json!({"patterns": [
            {"urlPattern": "*", "resourceType": "XHR", "requestStage": "Response"},
            {"urlPattern": "*", "resourceType": "Fetch", "requestStage": "Response"}]})),
        ("Runtime.addBinding", json!({"name": "__tf", "executionContextName": WORLD})),
        ("Page.addScriptToEvaluateOnNewDocument", json!({"source": format!("globalThis.__tfConfig = {};\n{RECORDER_JS}", json!({"speculate": opts.resolver.speculate, "rest_ms": opts.resolver.rest_ms})), "worldName": WORLD})),
    ] {
        cdp.call(method, params, s).await?;
    }
    cdp.call("Target.setDiscoverTargets", json!({"discover": true}), None).await?;

    let (out_tx, out_rx) = mpsc::channel(opts.limits.out_queue.max(1));
    let _ = out_tx.try_send(Captured {
        hold: None,
        wall_ms: now_ms(),
        event: Event::SessionStarted { schema_version: SCHEMA_VERSION, browser: version["product"].as_str().unwrap_or("").into(), target_url: opts.url.clone(), locator_engine: format!("playwright {}", ENGINE_VERSION.trim()) },
    });
    cdp.call("Page.navigate", json!({"url": opts.url}), s).await?;

    let (stop_tx, stop_rx) = oneshot::channel();
    let task = tokio::spawn(run(browser, cdp.clone(), page.clone(), events, out_tx, stop_rx, opts.limits.body_bytes));
    Ok(Handle { cdp, page, browser_pid, events: out_rx, stop: Some(stop_tx), task })
}

/// A message from the injected recorder script. The page controls this channel: treat as untrusted.
#[derive(Deserialize)]
struct PageMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: u64,
    t: f64,
    #[serde(default)]
    locators: Vec<Locator>,
    #[serde(default)]
    secret: bool,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    key: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    top: bool,
    #[serde(default)]
    target: Option<Target>,
    /// `verified`, `unresolved`, or empty: the result follows in a `locators` message.
    #[serde(default)]
    status: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    resolve_ms: f64,
    #[serde(default)]
    queued_ms: f64,
    #[serde(default)]
    ahead: String,
    /// `press`: the check ahead was verified as the page was when the action's press began.
    #[serde(default)]
    at: String,
    #[serde(default)]
    runs: u64,
    #[serde(default)]
    ms: f64,
    #[serde(default)]
    unused: u64,
    #[serde(default)]
    delay_ms: f64,
    #[serde(default)]
    intent_ms: f64,
    #[serde(default)]
    capture_ms: Option<f64>,
}

/// An action whose dispatch the page has not yet reported as finished.
struct PendingAction {
    page_id: u64,
    wall_ms: f64,
    action: Action,
    since: Instant,
    /// Warnings about this action's locator, written right after it.
    notes: Vec<Event>,
}

struct Actions {
    pending: Option<PendingAction>,
    next_id: u64,
    /// The action written out last, as (id in the page, id in the session): its dispatch may be re-opened.
    last: Option<(u64, u64)>,
    /// A re-opened dispatch window: (id in the page, id in the session, since when).
    resumed: Option<(u64, u64, Instant)>,
    /// Actions whose locator result has not arrived: id in the page -> id in the session.
    awaiting: std::collections::BTreeMap<u64, u64>,
}

fn finite(v: f64) -> f64 {
    if v.is_finite() && v >= 0.0 { v } else { 0.0 }
}

/// What the page reported about a locator, checked: the page's word is not taken for `verified`.
fn settle(status: &str, locators: Vec<Locator>, reason: &str, when: ResolvedWhen, resolve_ms: f64, queued_ms: f64) -> (Vec<Locator>, Resolution) {
    if status != "verified" {
        return (vec![], Resolution::Unresolved { reason: reason.chars().take(120).collect() });
    }
    if locators.iter().any(Locator::verified) {
        (locators, Resolution::Verified { when, resolve_ms: finite(resolve_ms) as f32, queued_ms: finite(queued_ms) as f32 })
    } else {
        (vec![], Resolution::Unresolved { reason: "the engine found no locator that matches only the target".into() })
    }
}

/// Count a result and say in the session what a reader must know: unresolved, or slow.
fn report(action: u64, resolution: &Resolution, stats: &mut Stats) -> Vec<Event> {
    let mut notes = Vec::new();
    match resolution {
        Resolution::Verified { when, resolve_ms, queued_ms } => {
            match when {
                ResolvedWhen::BeforeAction => stats.locators_before += 1,
                ResolvedWhen::AtPressStart => stats.locators_at_press += 1,
                ResolvedWhen::AfterAction => stats.locators_after += 1,
            }
            stats.locator_ms_max = stats.locator_ms_max.max(*resolve_ms as f64);
            stats.locator_queue_ms_max = stats.locator_queue_ms_max.max(*queued_ms as f64);
            if *resolve_ms > SLOW_LOCATOR_MS {
                notes.push(Event::Warning { code: WarningCode::LocatorSlow, detail: format!("action {action}: locator resolution took {resolve_ms:.0} ms of the page's thread") });
            }
        }
        Resolution::Unresolved { reason } => {
            stats.locators_unresolved += 1;
            notes.push(Event::Warning { code: WarningCode::LocatorUnverified, detail: format!("action {action}: {reason}") });
        }
        Resolution::Pending => {}
    }
    notes
}
impl Actions {
    /// Write out the pending action. `clean`: its dispatch ended with the page's own "end" message.
    fn finish(&mut self, clean: bool, net: &mut Network, out: &mut Vec<Captured>) {
        self.end_resumed(clean, net);
        if let Some(p) = self.pending.take() {
            net.end_dispatch(p.action.id, clean);
            self.last = Some((p.page_id, p.action.id));
            out.push(Captured { hold: None, wall_ms: p.wall_ms, event: Event::Action(p.action) });
            out.extend(p.notes.into_iter().map(|event| Captured { hold: None, wall_ms: p.wall_ms, event }));
        }
    }
    /// The document is gone or the recording is over: every action still waiting for a locator gets its answer.
    fn abandon(&mut self, reason: &str, net: &mut Network, out: &mut Vec<Captured>) {
        for (_, action) in std::mem::take(&mut self.awaiting) {
            let resolution = Resolution::Unresolved { reason: reason.into() };
            let notes = report(action, &resolution, &mut net.stats);
            out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::LocatorResolved { action_id: action, locators: vec![], resolution } });
            out.extend(notes.into_iter().map(|event| Captured { hold: None, wall_ms: now_ms(), event }));
        }
    }
    fn end_resumed(&mut self, clean: bool, net: &mut Network) {
        if let Some((_, action, _)) = self.resumed.take() {
            net.end_dispatch(action, clean);
        }
    }
    fn finish_if_overdue(&mut self, net: &mut Network, out: &mut Vec<Captured>) {
        if self.pending.as_ref().is_some_and(|p| p.since.elapsed() > ACTION_END_WAIT) {
            self.finish(false, net, out);
        }
        if self.resumed.is_some_and(|r| r.2.elapsed() > ACTION_END_WAIT) {
            self.end_resumed(false, net);
        }
    }
    /// Returns true when the recorder in the page asks for the locator engine.
    fn on_message(&mut self, payload: &str, net: &mut Network, out: &mut Vec<Captured>) -> bool {
        let msg = match serde_json::from_str::<PageMessage>(payload) {
            Ok(m) if payload.len() <= MAX_PAGE_MESSAGE && m.t.is_finite() => m,
            _ => {
                net.stats.rejected_page_messages += 1;
                return false;
            }
        };
        match msg.kind.as_str() {
            "doc" if msg.top => {
                self.finish(false, net, out);
                self.abandon("the page navigated before the target could be verified", net, out);
                out.push(Captured { hold: None, wall_ms: msg.t, event: Event::Navigation { url: msg.url } });
            }
            "doc" => {}
            "engine" => return true,
            "click" | "fill" | "select" | "check" | "uncheck" | "press" => {
                let kind = match msg.kind.as_str() {
                    "fill" => ActionKind::Fill,
                    "select" => ActionKind::Select,
                    "check" => ActionKind::Check,
                    "uncheck" => ActionKind::Uncheck,
                    "press" if msg.key == "Enter" => ActionKind::Press,
                    "click" => ActionKind::Click,
                    _ => {
                        net.stats.rejected_page_messages += 1;
                        return false;
                    }
                };
                self.finish(false, net, out);
                net.stats.actions += 1;
                net.stats.input_delay_ms_max = net.stats.input_delay_ms_max.max(finite(msg.delay_ms));
                net.stats.capture_ms_max = net.stats.capture_ms_max.max(finite(msg.capture_ms.unwrap_or(0.0)));
                net.stats.intent_ms_max = net.stats.intent_ms_max.max(finite(msg.intent_ms));
                // Verified before the action, refused by the page, or still to come.
                let (locators, resolution) = if msg.status.is_empty() {
                    self.awaiting.insert(msg.id, self.next_id + 1);
                    (vec![], Resolution::Pending)
                } else {
                    let when = if msg.at == "press" { ResolvedWhen::AtPressStart } else { ResolvedWhen::BeforeAction };
                    settle(&msg.status, msg.locators, &msg.reason, when, msg.resolve_ms, 0.0)
                };
                let notes = report(self.next_id + 1, &resolution, &mut net.stats);
                self.next_id += 1;
                net.begin_dispatch(self.next_id);
                self.pending = Some(PendingAction {
                    page_id: msg.id, wall_ms: msg.t, since: Instant::now(), notes,
                    action: Action {
                        id: self.next_id,
                        action: kind,
                        target: msg.target, ahead: msg.ahead.chars().take(160).collect(), locators, resolution, capture_ms: msg.capture_ms.map(|v| finite(v) as f32), input_delay_ms: finite(msg.delay_ms) as f32,
                        // Enforced here as well as in the page and the redactor.
                        value: match kind {
                            ActionKind::Fill | ActionKind::Select if !msg.secret => msg.value,
                            ActionKind::Press => Some(msg.key),
                            _ => None,
                        },
                        secret: msg.secret, field_name: msg.name, url: msg.url, top_frame: msg.top,
                    },
                });
            }
            // Accounting of locator checks made ahead of actions.
            "spec" => {
                net.stats.speculative_checks += msg.runs as usize;
                net.stats.speculative_ms += finite(msg.ms);
                net.stats.speculative_unused += msg.unused as usize;
            }
            // The result for an action that was reported without one.
            "locators" => {
                if let Some(action) = self.awaiting.remove(&msg.id) {
                    let (locators, resolution) = settle(&msg.status, msg.locators, &msg.reason, ResolvedWhen::AfterAction, msg.resolve_ms, msg.queued_ms);
                    let notes = report(action, &resolution, &mut net.stats);
                    out.push(Captured { hold: None, wall_ms: msg.t, event: Event::LocatorResolved { action_id: action, locators, resolution } });
                    out.extend(notes.into_iter().map(|event| Captured { hold: None, wall_ms: msg.t, event }));
                }
            }
            "end" => {
                if let Some(p) = self.pending.as_mut().filter(|p| p.page_id == msg.id) {
                    p.action.capture_ms = msg.capture_ms.map(|v| finite(v) as f32);
                    net.stats.capture_ms_max = net.stats.capture_ms_max.max(finite(msg.capture_ms.unwrap_or(0.0)));
                    self.finish(true, net, out);
                } else if self.resumed.is_some_and(|r| r.0 == msg.id) {
                    self.end_resumed(true, net);
                }
            }
            // The browser continues an action it already reported (change after a toggle, submit after a click or
            // Enter). Requests from here to the next "end" were issued by that action.
            "resume" => {
                // Its first window never closed: what ran in the gap is unknown, so that evidence goes.
                self.finish(false, net, out);
                if let Some((page_id, action)) = self.last.filter(|l| l.0 == msg.id) {
                    net.begin_dispatch(action);
                    self.resumed = Some((page_id, action, Instant::now()));
                }
            }
            // Something the user did that is not recorded. Say so; a generated test would silently skip it.
            "unsupported" => out.push(Captured { hold: None, wall_ms: msg.t, event: Event::Warning { code: WarningCode::UnsupportedFeature, detail: msg.name.chars().take(80).collect() } }),
            _ => net.stats.rejected_page_messages += 1,
        }
        false
    }
}

/// Hand events to the consumer in order. A full queue makes the capture wait: nothing is dropped, and the wait
/// is counted. Returns true if it had to wait (the caller then knows it was not listening to the browser).
async fn deliver(out: &mut Vec<Captured>, tx: &mpsc::Sender<Captured>, stats: &mut Stats) -> bool {
    let mut waited = false;
    for c in out.drain(..) {
        if let Err(mpsc::error::TrySendError::Full(c)) = tx.try_send(c) {
            let since = Instant::now();
            let _ = tx.send(c).await; // an error means the consumer is gone: nothing left to deliver to
            stats.backpressure_waits += 1;
            stats.backpressure_ms += since.elapsed().as_millis() as u64;
            waited = true;
        }
    }
    waited
}

async fn run(mut browser: Browser, cdp: Cdp, page: String, mut events: mpsc::Receiver<Value>, out_tx: mpsc::Sender<Captured>, mut stop: oneshot::Receiver<()>, body_bytes: usize) -> Stats {
    // Bounded by the body budget in practice (each result holds its room); the bound here caps the rest.
    let (body_tx, mut body_rx) = mpsc::channel::<BodyResult>(256);
    let mut net = Network::new(cdp.clone(), page.clone(), body_tx, body_bytes);
    let mut actions = Actions { pending: None, next_id: 0, last: None, resumed: None, awaiting: Default::default() };
    let mut out: Vec<Captured> = Vec::new();

    // Heartbeat: a browser that is alive but hung sends no events and closes no pipe.
    let (pong_tx, mut pong_rx) = mpsc::channel::<()>(1);
    let hb = cdp.clone();
    let heartbeat = tokio::spawn(async move {
        loop {
            tokio::time::sleep(HEARTBEAT_EVERY).await;
            match hb.call_with("Browser.getVersion", json!({}), None, HEARTBEAT_TIMEOUT).await {
                Ok(_) => { if matches!(pong_tx.try_send(()), Err(mpsc::error::TrySendError::Closed(()))) { return; } }
                Err(CdpError::Closed) => return,
                Err(_) => {}
            }
        }
    });
    let mut last_pong = Instant::now();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let reason = loop {
        tokio::select! {
            biased;
            // Body results first: a copy that finished must be filed before the event that closes its exchange.
            Some(b) = body_rx.recv() => net.on_body(b, &mut out),
            _ = &mut stop => break EndReason::Stopped,
            _ = tick.tick() => {
                net.sweep(&mut out);
                actions.finish_if_overdue(&mut net, &mut out);
                // Do not rely on the pipe closing: another process started by this one may have inherited
                // the browser's end of it, which keeps the pipe open after the browser is gone.
                if browser.has_exited() {
                    break if browser.exit_code() == Some(0) { EndReason::BrowserClosed } else { EndReason::BrowserCrashed };
                }
                if last_pong.elapsed() > UNRESPONSIVE_AFTER {
                    break EndReason::BrowserUnresponsive;
                }
            }
            Some(()) = pong_rx.recv() => last_pong = Instant::now(),
            ev = events.recv() => match ev {
                // Pipe closed. Exit code 0 means the user closed the browser.
                None => break if browser.exit_code() == Some(0) { EndReason::BrowserClosed } else { EndReason::BrowserCrashed },
                Some(ev) => {
                    last_pong = Instant::now(); // any event proves the browser is alive
                    let (method, p) = (ev["method"].as_str().unwrap_or(""), &ev["params"]);
                    match method {
                        "Runtime.bindingCalled" if p["name"] == "__tf" => {
                            if actions.on_message(p["payload"].as_str().unwrap_or(""), &mut net, &mut out) {
                                // Not awaited: a slow page must not hold the loop. No engine only means unverified locators.
                                let _ = cdp.notify("Runtime.evaluate", json!({"contextId": p["executionContextId"], "expression": ENGINE_INSTALL.as_str()}), Some(&page));
                                net.stats.engine_loads += 1;
                            }
                        }
                        "Page.frameNavigated" if p["frame"]["parentId"].is_null() => {
                            while let Ok(b) = body_rx.try_recv() { net.on_body(b, &mut out); }
                            net.on_navigation(p["frame"]["loaderId"].as_str().unwrap_or(""), &mut out);
                        }
                        // Frames are not recorded and cannot be replayed: say so instead of staying silent.
                        "Network.webSocketCreated" => out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::Warning { code: WarningCode::WebSocketNotRecorded, detail: p["url"].as_str().unwrap_or("").into() } }),
                        "Inspector.targetCrashed" => out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::Warning { code: WarningCode::RendererCrashed, detail: String::new() } }),
                        // A cross-origin frame is a separate target this session does not see: say so.
                        "Target.targetCreated" if p["targetInfo"]["type"] == "iframe" => out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::Warning { code: WarningCode::CrossOriginFrame, detail: p["targetInfo"]["url"].as_str().unwrap_or("").into() } }),
                        _ => net.on_event(method, p, &mut out),
                    }
                }
            },
        }
        if deliver(&mut out, &out_tx, &mut net.stats).await {
            // While it waited for the consumer it was not listening: silence in that time says nothing about the browser.
            last_pong = Instant::now();
        }
    };

    heartbeat.abort();
    // Nothing reads browser events from here on. Closed, so the pipe reader discards them instead of waiting
    // on a full queue, which would also hold back the reply to `Browser.close` below.
    events.close();
    while let Ok(b) = body_rx.try_recv() {
        net.on_body(b, &mut out);
    }
    actions.finish(false, &mut net, &mut out);
    actions.abandon("the recording ended before the target could be verified", &mut net, &mut out);
    net.close_all(&mut out);
    let s = &net.stats;
    if s.backpressure_ms >= 1000 || s.bodies_overloaded > 0 {
        let detail = format!("waited {} ms in total for the writer ({} waits); {} response bodies waited for memory; {} could not be held and are not recorded", s.backpressure_ms, s.backpressure_waits, s.body_budget_waits, s.bodies_overloaded);
        out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::Warning { code: WarningCode::RecorderOverloaded, detail } });
    }
    out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::SessionEnded { reason } });
    // Graceful shutdown: everything already captured is delivered, however long the consumer takes.
    deliver(&mut out, &out_tx, &mut net.stats).await;
    drop(out_tx);

    if reason == EndReason::Stopped {
        let _ = cdp.call_with("Browser.close", json!({}), None, Duration::from_secs(3)).await;
    }
    // Blocking teardown: wait for exit (or kill), then delete the profile.
    let _ = tokio::task::spawn_blocking(move || {
        if reason == EndReason::Stopped {
            browser.wait_or_kill(Duration::from_secs(5));
        }
        drop(browser);
    })
    .await;
    net.stats
}
