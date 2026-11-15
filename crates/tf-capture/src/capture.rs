//! The capture loop: one browser, one page, a stream of model events.
//!
//! Events leave this module unredacted, in memory only. Redaction and persistence are the caller's job.
use crate::browser::Browser;
use crate::cdp::{Cdp, CdpError};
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
    pub events: mpsc::UnboundedReceiver<Captured>,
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
    let (cdp, events) = Cdp::connect(browser.to_browser.take().expect("fresh browser"), browser.from_browser.take().expect("fresh browser"));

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
        ("Page.addScriptToEvaluateOnNewDocument", json!({"source": RECORDER_JS, "worldName": WORLD})),
    ] {
        cdp.call(method, params, s).await?;
    }
    cdp.call("Target.setDiscoverTargets", json!({"discover": true}), None).await?;

    let (out_tx, out_rx) = mpsc::unbounded_channel();
    let _ = out_tx.send(Captured {
        wall_ms: now_ms(),
        event: Event::SessionStarted { schema_version: SCHEMA_VERSION, browser: version["product"].as_str().unwrap_or("").into(), target_url: opts.url.clone(), locator_engine: format!("playwright {}", ENGINE_VERSION.trim()) },
    });
    cdp.call("Page.navigate", json!({"url": opts.url}), s).await?;

    let (stop_tx, stop_rx) = oneshot::channel();
    let task = tokio::spawn(run(browser, cdp.clone(), page.clone(), events, out_tx, stop_rx));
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
    /// Time the page spent generating locators, in ms.
    #[serde(default)]
    gen_ms: f64,
}

/// An action whose dispatch the page has not yet reported as finished.
struct PendingAction {
    page_id: u64,
    wall_ms: f64,
    action: Action,
    since: Instant,
}

struct Actions {
    pending: Option<PendingAction>,
    next_id: u64,
    /// The action written out last, as (id in the page, id in the session): its dispatch may be re-opened.
    last: Option<(u64, u64)>,
    /// A re-opened dispatch window: (id in the page, id in the session, since when).
    resumed: Option<(u64, u64, Instant)>,
}
impl Actions {
    /// Write out the pending action. `clean`: its dispatch ended with the page's own "end" message.
    fn finish(&mut self, clean: bool, net: &mut Network, out: &mut Vec<Captured>) {
        self.end_resumed(clean, net);
        if let Some(p) = self.pending.take() {
            net.end_dispatch(p.action.id, clean);
            self.last = Some((p.page_id, p.action.id));
            let unverified = p.action.locator().is_none().then(|| Event::Warning { code: WarningCode::LocatorUnverified, detail: format!("action {}", p.action.id) });
            out.push(Captured { wall_ms: p.wall_ms, event: Event::Action(p.action) });
            out.extend(unverified.map(|event| Captured { wall_ms: p.wall_ms, event }));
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
                out.push(Captured { wall_ms: msg.t, event: Event::Navigation { url: msg.url } });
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
                if msg.gen_ms.is_finite() { net.stats.locator_ms_max = net.stats.locator_ms_max.max(msg.gen_ms); }
                self.next_id += 1;
                net.begin_dispatch(self.next_id);
                self.pending = Some(PendingAction {
                    page_id: msg.id, wall_ms: msg.t, since: Instant::now(),
                    action: Action {
                        id: self.next_id,
                        action: kind,
                        locators: msg.locators,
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
            "end" => {
                if self.pending.as_ref().is_some_and(|p| p.page_id == msg.id) {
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
            "unsupported" => out.push(Captured { wall_ms: msg.t, event: Event::Warning { code: WarningCode::UnsupportedFeature, detail: msg.name.chars().take(80).collect() } }),
            _ => net.stats.rejected_page_messages += 1,
        }
        false
    }
}

async fn run(mut browser: Browser, cdp: Cdp, page: String, mut events: mpsc::UnboundedReceiver<Value>, out_tx: mpsc::UnboundedSender<Captured>, mut stop: oneshot::Receiver<()>) -> Stats {
    let (body_tx, mut body_rx) = mpsc::unbounded_channel::<BodyResult>();
    let mut net = Network::new(cdp.clone(), page.clone(), body_tx);
    let mut actions = Actions { pending: None, next_id: 0, last: None, resumed: None };
    let mut out: Vec<Captured> = Vec::new();

    // Heartbeat: a browser that is alive but hung sends no events and closes no pipe.
    let (pong_tx, mut pong_rx) = mpsc::unbounded_channel::<()>();
    let hb = cdp.clone();
    let heartbeat = tokio::spawn(async move {
        loop {
            tokio::time::sleep(HEARTBEAT_EVERY).await;
            match hb.call_with("Browser.getVersion", json!({}), None, HEARTBEAT_TIMEOUT).await {
                Ok(_) => { if pong_tx.send(()).is_err() { return; } }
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
                        "Network.webSocketCreated" => out.push(Captured { wall_ms: now_ms(), event: Event::Warning { code: WarningCode::WebSocketNotRecorded, detail: p["url"].as_str().unwrap_or("").into() } }),
                        "Inspector.targetCrashed" => out.push(Captured { wall_ms: now_ms(), event: Event::Warning { code: WarningCode::RendererCrashed, detail: String::new() } }),
                        // A cross-origin frame is a separate target this session does not see: say so.
                        "Target.targetCreated" if p["targetInfo"]["type"] == "iframe" => out.push(Captured { wall_ms: now_ms(), event: Event::Warning { code: WarningCode::CrossOriginFrame, detail: p["targetInfo"]["url"].as_str().unwrap_or("").into() } }),
                        _ => net.on_event(method, p, &mut out),
                    }
                }
            },
        }
        for c in out.drain(..) {
            let _ = out_tx.send(c);
        }
    };

    heartbeat.abort();
    while let Ok(b) = body_rx.try_recv() {
        net.on_body(b, &mut out);
    }
    actions.finish(false, &mut net, &mut out);
    net.close_all(&mut out);
    out.push(Captured { wall_ms: now_ms(), event: Event::SessionEnded { reason } });
    for c in out.drain(..) {
        let _ = out_tx.send(c);
    }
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
