//! Network capture state machine (DESIGN.md D13–D15).
//!
//! * Bodies are copied while the response is paused by the Fetch domain. Each copy is its own task with a
//!   timeout and a cancel signal, and it always continues the request, so a stalled body cannot block
//!   the page, other exchanges, or the recorder.
//! * Bodies held in memory are bounded by a byte budget: a copy waits for room before it starts, and gives the
//!   room back when the consumer has dealt with the record that carries the body.
//! * An exchange is closed exactly once and records how: Chrome does not report completion for bodies the
//!   page never reads, nor for requests of a document that was navigated away.
use crate::cdp::{Cdp, CdpError};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use tf_model::*;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, OwnedSemaphorePermit, Semaphore};

/// How long one body copy may take. Past this the body is recorded as unavailable. The page is not
/// affected either way: Chrome hands it the response when the body is complete (see `copy_body`).
pub const BODY_TIMEOUT: Duration = Duration::from_secs(30);
pub const MAX_BODY: usize = 2 * 1024 * 1024;
/// A response that has been silent this long without `loadingFinished` was not read by the page.
const UNREAD_SILENCE: Duration = Duration::from_millis(300);
/// How long a finished body copy waits for its exchange to be announced before it is discarded.
const ORPHAN_BODY_TTL: Duration = Duration::from_secs(60);
/// Reason recorded for a body that found no room in the body budget within `BODY_TIMEOUT`.
pub const OVERLOADED: &str = "recorder overloaded: no room to hold the body";
/// The body budget is counted in KiB so that it fits the semaphore's 32-bit permits.
fn kib(bytes: usize) -> u32 {
    bytes.div_ceil(1024).clamp(1, u32::MAX as usize) as u32
}

/// An event ready to be redacted and written. Not yet redacted: must not be persisted as is.
#[derive(Debug)]
pub struct Captured {
    pub wall_ms: f64,
    pub event: Event,
    /// Room in the body budget, held for as long as this value lives. The consumer gives it back simply by
    /// dropping the value once the record is written.
    #[allow(dead_code)] // never read: it works by being dropped
    pub(crate) hold: Option<OwnedSemaphorePermit>,
}
impl Clone for Captured {
    /// A copy does not hold budget: only the original stands for the memory that was reserved.
    fn clone(&self) -> Self {
        Captured { wall_ms: self.wall_ms, event: self.event.clone(), hold: None }
    }
}

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

pub fn is_api(resource_type: &str) -> bool {
    matches!(resource_type, "Fetch" | "XHR")
}

fn is_binary(mime: &str) -> bool {
    ["image/", "video/", "audio/", "font/", "application/octet-stream", "application/pdf", "application/zip"].iter().any(|m| mime.starts_with(m))
}

/// Content types that are delivered piece by piece. Copying one would hold every piece until the end.
const STREAMING: [&str; 5] = ["text/event-stream", "application/x-ndjson", "application/stream+json", "application/jsonl", "multipart/x-mixed-replace"];

/// What to do with a paused response.
#[derive(Debug, PartialEq)]
pub enum Plan {
    /// Copy the body, then continue.
    Copy,
    /// Continue at once and record why there is no body.
    Skip(BodyState),
    /// Continue at once; there is no body to speak of (redirect).
    Pass,
}

pub fn plan(status: i64, header: &dyn Fn(&str) -> String) -> Plan {
    if (300..400).contains(&status) {
        return Plan::Pass;
    }
    let mime = header("content-type").to_ascii_lowercase();
    // Never hold a stream: the page would see nothing until it ended.
    if STREAMING.iter().any(|m| mime.starts_with(m)) {
        return Plan::Skip(BodyState::SkippedStreaming);
    }
    if header("content-disposition").to_ascii_lowercase().starts_with("attachment") {
        return Plan::Skip(BodyState::SkippedDownload);
    }
    if is_binary(&mime) {
        return Plan::Skip(BodyState::SkippedBinary);
    }
    if header("content-length").trim().parse::<usize>().is_ok_and(|n| n > MAX_BODY) {
        return Plan::Skip(BodyState::TooLarge);
    }
    Plan::Copy
}

/// Result of one body-copy task.
#[derive(Debug)]
pub struct BodyResult {
    pub network_id: String,
    pub state: BodyState,
    pub text: Option<String>,
    /// Room reserved for `text` in the body budget.
    pub hold: Option<OwnedSemaphorePermit>,
    /// The copy had to wait for room before it could start.
    pub waited: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub requests: usize,
    pub api_closed: usize,
    pub body_states: BTreeMap<String, usize>,
    pub completions: BTreeMap<String, usize>,
    pub copies_started: usize,
    pub copy_timeouts: usize,
    pub actions: usize,
    pub rejected_page_messages: usize,
    /// Documents that asked for and were sent the locator engine.
    pub engine_loads: usize,
    /// Times the capture had to wait because the consumer's queue was full, and for how long in total.
    pub backpressure_waits: usize,
    pub backpressure_ms: u64,
    /// Body copies that had to wait for room in the body budget, and those that never got it.
    pub body_budget_waits: usize,
    pub bodies_overloaded: usize,
    /// Actions whose locator was verified before the action, at the start of the action's press, after it, and not at all.
    pub locators_before: usize,
    pub locators_at_press: usize,
    pub locators_after: usize,
    pub locators_unresolved: usize,
    /// Slowest locator resolution (engine time on the page's thread) and longest wait in the resolver's queue, in ms.
    pub locator_ms_max: f64,
    pub locator_queue_ms_max: f64,
    /// Locator checks made ahead of an action, their total cost on the page's thread in ms, and how many were
    /// thrown away without serving any action (the page changed first).
    pub speculative_checks: usize,
    pub speculative_ms: f64,
    pub speculative_unused: usize,
    /// Slowest recorder event handler: the one that captures an action, and the ones that only note intent. In ms.
    pub capture_ms_max: f64,
    pub intent_ms_max: f64,
    /// Longest wait of an input event for the page's thread before the recorder's handler ran, in ms.
    pub input_delay_ms_max: f64,
}

fn tag(v: &impl serde::Serialize, key: &str) -> String {
    serde_json::to_value(v).ok().and_then(|v| v[key].as_str().map(String::from)).unwrap_or_default()
}

fn headers(v: &Value) -> Headers {
    v.as_object().map(|m| m.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
}

struct Open {
    id: String,
    method: String,
    url: String,
    rtype: String,
    wall_ms: f64,
    /// wall clock minus Chrome's monotonic clock, in seconds.
    offset: f64,
    req_headers: Headers,
    post: Option<String>,
    status: Option<u16>,
    res_headers: Headers,
    mime: String,
    loader: String,
    has_response: bool,
    last: Instant,
    streaming: bool,
    ended_ms: Option<f64>,
    /// Action being dispatched when this request was reported, and whether that dispatch then ended cleanly.
    issued_by: Option<u64>,
    issued_confirmed: bool,
}

pub struct Network {
    cdp: Cdp,
    session: String,
    open: HashMap<String, Open>,
    /// Finished copies waiting for their exchange to close, with the time they arrived.
    /// A copy can finish BEFORE `requestWillBeSent` for the same request has been seen: the two come from
    /// different Chrome processes and their order is not guaranteed. So an unknown id is kept, not dropped.
    bodies: HashMap<String, (BodyState, Option<String>, Instant, Option<OwnedSemaphorePermit>)>,
    /// Copies in flight: sending on (or dropping) the channel cancels the copy.
    copying: HashMap<String, oneshot::Sender<()>>,
    extra_req: HashMap<String, Headers>,
    extra_res: HashMap<String, Headers>,
    body_tx: mpsc::Sender<BodyResult>,
    budget: Arc<Semaphore>,
    /// The action whose dispatch is in progress, per the browser's event order.
    dispatching: Option<u64>,
    pub stats: Stats,
}

impl Network {
    /// `body_bytes`: how much response body text the recorder may hold at once, from copy to written record.
    pub fn new(cdp: Cdp, session: String, body_tx: mpsc::Sender<BodyResult>, body_bytes: usize) -> Network {
        // Never smaller than one body, or a copy could wait for room that cannot exist.
        let budget = Arc::new(Semaphore::new(kib(body_bytes.max(MAX_BODY)) as usize));
        Network { cdp, session, open: HashMap::new(), bodies: HashMap::new(), copying: HashMap::new(), extra_req: HashMap::new(), extra_res: HashMap::new(), body_tx, budget, dispatching: None, stats: Stats::default() }
    }

    /// The browser reported that an action started dispatching. Requests reported from now until
    /// `end_dispatch` were issued by it: nothing else runs on the page's thread in between.
    pub fn begin_dispatch(&mut self, action: u64) {
        self.dispatching = Some(action);
    }

    /// `clean`: the page reported the end of this dispatch. If it did not (a handler stopped propagation,
    /// the page navigated), the window's end is unknown and the evidence is discarded.
    pub fn end_dispatch(&mut self, action: u64, clean: bool) {
        if self.dispatching == Some(action) {
            self.dispatching = None;
        }
        for o in self.open.values_mut().filter(|o| o.issued_by == Some(action) && !o.issued_confirmed) {
            if clean { o.issued_confirmed = true } else { o.issued_by = None }
        }
    }

    pub fn copies_in_flight(&self) -> usize {
        self.copying.len()
    }

    pub fn on_event(&mut self, method: &str, p: &Value, out: &mut Vec<Captured>) {
        let id = p["requestId"].as_str().unwrap_or("").to_string();
        match method {
            "Network.requestWillBeSent" => {
                let mut inherited = (self.dispatching, false);
                if let (Some(rr), Some(mut prev)) = (p.get("redirectResponse"), self.open.remove(&id)) {
                    inherited = (prev.issued_by, prev.issued_confirmed); // a redirect hop belongs to its first request
                    prev.status = rr["status"].as_u64().map(|s| s as u16);
                    prev.res_headers = headers(&rr["headers"]);
                    self.close(prev, Completion::Redirect, out);
                }
                let r = &p["request"];
                let (wall, mono) = (p["wallTime"].as_f64().unwrap_or(0.0), p["timestamp"].as_f64().unwrap_or(0.0));
                self.stats.requests += 1;
                self.open.insert(id.clone(), Open {
                    id, method: r["method"].as_str().unwrap_or("").into(), url: r["url"].as_str().unwrap_or("").into(),
                    rtype: p["type"].as_str().unwrap_or("").into(), wall_ms: wall * 1000.0, offset: wall - mono,
                    req_headers: headers(&r["headers"]), post: r["postData"].as_str().map(String::from), status: None,
                    res_headers: Headers::new(), mime: String::new(), loader: p["loaderId"].as_str().unwrap_or("").into(),
                    has_response: false, last: Instant::now(), ended_ms: None,
                    // If the paused response was seen first and is being passed through, only Chrome's signals close it.
                    streaming: p["type"] == "EventSource" || self.bodies.get(p["requestId"].as_str().unwrap_or("")).is_some_and(|b| b.1.is_none() && b.0 != BodyState::Captured),
                    issued_by: inherited.0, issued_confirmed: inherited.1,
                });
            }
            // ExtraInfo carries the real Cookie and Set-Cookie headers.
            "Network.requestWillBeSentExtraInfo" => self.keep_extra(true, id, headers(&p["headers"])),
            "Network.responseReceivedExtraInfo" => self.keep_extra(false, id, headers(&p["headers"])),
            "Network.responseReceived" => {
                if let Some(o) = self.open.get_mut(&id) {
                    let r = &p["response"];
                    o.status = r["status"].as_u64().map(|s| s as u16);
                    o.res_headers = headers(&r["headers"]);
                    o.mime = r["mimeType"].as_str().unwrap_or("").into();
                    o.has_response = true;
                    o.last = Instant::now();
                }
            }
            "Network.dataReceived" => {
                if let Some(o) = self.open.get_mut(&id) {
                    o.last = Instant::now();
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                if let Some(mut o) = self.open.remove(&id) {
                    o.ended_ms = p["timestamp"].as_f64().map(|t| (t + o.offset) * 1000.0);
                    let completion = if method.ends_with("Finished") { Completion::Finished } else { Completion::Failed { error: p["errorText"].as_str().unwrap_or("").into() } };
                    self.close(o, completion, out);
                }
            }
            "Fetch.requestPaused" => self.on_paused(p),
            _ => {}
        }
    }

    fn keep_extra(&mut self, request: bool, id: String, h: Headers) {
        let map = if request { &mut self.extra_req } else { &mut self.extra_res };
        // shortcut: ExtraInfo that arrives after its exchange closed is never claimed; drop the lot if it piles up.
        if map.len() > 10_000 {
            map.clear();
        }
        map.insert(id, h);
    }

    /// The response is held by the browser until this request is continued.
    fn on_paused(&mut self, p: &Value) {
        let fetch_id = p["requestId"].clone();
        let network_id = p["networkId"].as_str().unwrap_or("").to_string();
        let decision = match p["responseStatusCode"].as_i64() {
            Some(status) if !network_id.is_empty() => {
                let header = |name: &str| p["responseHeaders"].as_array().and_then(|a| a.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))).and_then(|h| h["value"].as_str()).unwrap_or("").to_string();
                if let Some(o) = self.open.get_mut(&network_id) {
                    o.status = Some(status as u16);
                }
                plan(status, &header)
            }
            _ => Plan::Pass, // request stage, failed request, or no id to file the body under
        };
        match decision {
            Plan::Copy => {
                let (cancel_tx, cancel_rx) = oneshot::channel();
                self.copying.insert(network_id.clone(), cancel_tx);
                self.stats.copies_started += 1;
                // Reserve what the response declares. Without a declared length (chunked responses, which are
                // common) reserve the most a body may be: reserving less and asking for the rest later either
                // deadlocks (copies wait on one another) or lets bodies pile up outside the budget. Both were
                // tried and measured. The reservation shrinks to the real size as soon as the body is here.
                let declared = p["responseHeaders"].as_array().and_then(|a| a.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("content-length")))).and_then(|h| h["value"].as_str()).and_then(|v| v.trim().parse::<usize>().ok());
                let need = kib(declared.unwrap_or(MAX_BODY).min(MAX_BODY));
                tokio::spawn(copy_body(self.cdp.clone(), self.session.clone(), fetch_id, network_id, need, self.budget.clone(), cancel_rx, self.body_tx.clone()));
            }
            other => {
                if let Plan::Skip(state) = other {
                    // Passed through: it may run long with pauses, so only Chrome's own signals close it.
                    if let Some(o) = self.open.get_mut(&network_id) {
                        o.streaming = true;
                    }
                    self.bodies.insert(network_id, (state, None, Instant::now(), None));
                }
                let _ = self.cdp.notify("Fetch.continueRequest", json!({"requestId": fetch_id}), Some(&self.session));
            }
        }
    }

    pub fn on_body(&mut self, r: BodyResult, out: &mut Vec<Captured>) {
        self.copying.remove(&r.network_id);
        self.stats.body_budget_waits += r.waited as usize;
        self.stats.bodies_overloaded += matches!(&r.state, BodyState::Unavailable { reason } if reason == OVERLOADED) as usize;
        if matches!(&r.state, BodyState::Unavailable { reason } if reason == "timeout") {
            self.stats.copy_timeouts += 1;
            let url = self.open.get(&r.network_id).map(|o| o.url.clone()).unwrap_or_default();
            out.push(Captured { hold: None, wall_ms: now_ms(), event: Event::Warning { code: WarningCode::BodyCopyTimeout, detail: url } });
        }
        // Kept even if the exchange is not open: it may not have been announced yet (see `bodies`).
        // If it already closed, `sweep` discards the leftover.
        self.bodies.insert(r.network_id, (r.state, r.text, Instant::now(), r.hold));
    }

    /// Close responses the page is not going to finish reading. Call on a timer.
    pub fn sweep(&mut self, out: &mut Vec<Captured>) {
        let ids: Vec<String> = self.open.values().filter(|o| o.has_response && !o.streaming && !self.copying.contains_key(&o.id) && o.last.elapsed() > UNREAD_SILENCE).map(|o| o.id.clone()).collect();
        for id in ids {
            if let Some(o) = self.open.remove(&id) {
                self.close(o, Completion::UnreadByPage, out);
            }
        }
        // Bodies whose exchange closed before the copy finished, or never appeared: nothing will claim them.
        let open = &self.open;
        self.bodies.retain(|id, b| open.contains_key(id) || b.2.elapsed() < ORPHAN_BODY_TTL);
    }

    /// The main frame committed a new document: Chrome reports nothing more for the old one's requests.
    pub fn on_navigation(&mut self, loader: &str, out: &mut Vec<Captured>) {
        let ids: Vec<String> = self.open.values().filter(|o| o.loader != loader).map(|o| o.id.clone()).collect();
        for id in ids {
            if let Some(o) = self.open.remove(&id) {
                // `status` may be known from the paused response even though the page never received it.
                let completion = if o.has_response { Completion::CutOffByNavigation } else { Completion::CancelledBeforeResponse };
                self.close(o, completion, out);
            }
        }
    }

    /// Session end: persist whatever is still open and cancel every copy.
    pub fn close_all(&mut self, out: &mut Vec<Captured>) {
        let ids: Vec<String> = self.open.keys().cloned().collect();
        for id in ids {
            if let Some(o) = self.open.remove(&id) {
                self.close(o, Completion::OpenAtSessionEnd, out);
            }
        }
        self.copying.clear(); // dropping the senders cancels the tasks; each still continues its request
    }

    fn close(&mut self, mut o: Open, completion: Completion, out: &mut Vec<Captured>) {
        if let Some(h) = self.extra_req.remove(&o.id) {
            o.req_headers.extend(h);
        }
        if let Some(h) = self.extra_res.remove(&o.id) {
            o.res_headers.extend(h);
        }
        let copied = self.bodies.remove(&o.id);
        let mut hold = None;
        let (body, res_body) = if !is_api(&o.rtype) {
            (BodyState::NotRecorded, None)
        } else if let Some((state, text, _, room)) = copied {
            hold = room;
            (state, text)
        } else if let Some(cancel) = self.copying.remove(&o.id) {
            let _ = cancel.send(());
            (BodyState::Unavailable { reason: "exchange closed before the copy finished".into() }, None)
        } else if o.status.is_none() {
            (BodyState::NoResponse, None)
        } else if completion == Completion::Redirect {
            (BodyState::NotRecorded, None)
        } else {
            (BodyState::Unavailable { reason: "response was not intercepted".into() }, None)
        };
        if is_api(&o.rtype) {
            self.stats.api_closed += 1;
            *self.stats.body_states.entry(tag(&body, "state")).or_default() += 1;
            *self.stats.completions.entry(tag(&completion, "how")).or_default() += 1;
        }
        out.push(Captured {
            hold,
            wall_ms: o.wall_ms,
            event: Event::Exchange(Exchange {
                request_id: o.id, resource_type: o.rtype, method: o.method, url: o.url, req_headers: o.req_headers, req_body: o.post,
                status: o.status, res_headers: o.res_headers, mime: o.mime, res_body, body, completion,
                attribution: Attribution::Unanalyzed, ended_ms: o.ended_ms,
                issued_by: o.issued_by.filter(|_| o.issued_confirmed),
            }),
        });
    }
}

/// Copy one paused response body. Bounded by `BODY_TIMEOUT`, cancellable, and it always continues the request.
///
/// Known limit (measured, see tests/capture.rs): once Chrome has been asked for the body, it delivers the
/// response to the page only when the whole body has arrived, even after this task gives up and continues.
/// The timeout therefore protects the recorder, not the page.
async fn copy_body(cdp: Cdp, session: String, fetch_id: Value, network_id: String, need: u32, budget: Arc<Semaphore>, cancel: oneshot::Receiver<()>, done: mpsc::Sender<BodyResult>) {
    let unavailable = |reason: &str| (BodyState::Unavailable { reason: reason.into() }, None);
    let (mut hold, mut waited) = (None, false);
    let copy = async {
        // Room first. While this waits the response stays paused, so the page waits too: that is the
        // backpressure. It is bounded like the copy itself; past the bound the body is given up, explicitly.
        let mut room = match budget.clone().try_acquire_many_owned(need) {
            Ok(room) => room,
            Err(_) => {
                waited = true;
                match tokio::time::timeout(BODY_TIMEOUT, budget.acquire_many_owned(need)).await {
                    Ok(Ok(room)) => room,
                    _ => return unavailable(OVERLOADED),
                }
            }
        };
        let (state, text) = match cdp.call_with("Fetch.getResponseBody", json!({"requestId": fetch_id}), Some(&session), BODY_TIMEOUT).await {
            Ok(v) => {
                let raw = v["body"].as_str().unwrap_or("");
                let text = if v["base64Encoded"] == true {
                    base64::engine::general_purpose::STANDARD.decode(raw).ok().and_then(|b| String::from_utf8(b).ok())
                } else {
                    Some(raw.to_string())
                };
                match text {
                    Some(t) if t.len() > MAX_BODY => (BodyState::TooLarge, None),
                    Some(t) => (BodyState::Captured, Some(t)),
                    None => (BodyState::SkippedBinary, None),
                }
            }
            Err(CdpError::Timeout { .. }) => unavailable("timeout"),
            Err(CdpError::Closed) => unavailable("browser closed"),
            Err(CdpError::Protocol { message, .. }) => unavailable(&message),
        };
        // Now the size is known: keep exactly the room the body takes (never more than was reserved, because
        // a body over `MAX_BODY` is not kept at all).
        let Some(t) = &text else { return (state, None) };
        let actual = kib(t.len()).min(need);
        hold = Some(room.split(actual as usize).unwrap_or(room));
        (state, text)
    };
    let (state, text) = tokio::select! {
        r = copy => r,
        // Fires on an explicit cancel and also when the sender is dropped.
        _ = cancel => unavailable("cancelled"),
    };
    // Whatever happened above, the page gets its response.
    let _ = cdp.notify("Fetch.continueRequest", json!({"requestId": fetch_id}), Some(&session));
    let _ = done.send(BodyResult { network_id, state, text, hold, waited }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(status: i64, h: &[(&str, &str)]) -> Plan {
        let h: Vec<(String, String)> = h.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        plan(status, &|n: &str| h.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.clone()).unwrap_or_default())
    }

    fn network() -> Network {
        // A client connected to nothing: these tests never make a call.
        let dir = std::env::temp_dir().join(format!("tf-net-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (w, r) = (std::fs::File::create(dir.join("w")).unwrap(), std::fs::File::open(dir.join("w")).unwrap());
        let (cdp, _) = Cdp::connect(w, r);
        Network::new(cdp, "s".into(), mpsc::channel(1).0, 64 << 20)
    }
    fn will_be_sent(id: &str) -> Value {
        json!({"requestId": id, "type": "Fetch", "wallTime": 1000.0, "timestamp": 5.0, "loaderId": "L", "request": {"method": "GET", "url": "http://a.test/api/x", "headers": {}}})
    }
    fn exchange(out: &[Captured]) -> &Exchange {
        out.iter().find_map(|c| match &c.event { Event::Exchange(e) => Some(e), _ => None }).expect("an exchange")
    }

    /// Regression for the 30-minute soak: 3 of 72,040 bodies were lost because the copy finished before
    /// `requestWillBeSent` had been processed and the body was dropped as belonging to no exchange.
    #[test]
    fn body_that_arrives_before_its_request_is_announced_is_kept() {
        let (mut net, mut out) = (network(), Vec::new());
        net.on_body(BodyResult { network_id: "r1".into(), state: BodyState::Captured, text: Some("{\"ok\":1}".into()), hold: None, waited: false }, &mut out);
        net.sweep(&mut out); // must not discard it
        net.on_event("Network.requestWillBeSent", &will_be_sent("r1"), &mut out);
        net.on_event("Network.responseReceived", &json!({"requestId": "r1", "response": {"status": 200, "headers": {}, "mimeType": "application/json"}}), &mut out);
        net.on_event("Network.loadingFinished", &json!({"requestId": "r1", "timestamp": 5.01}), &mut out);
        let e = exchange(&out);
        assert_eq!((&e.body, e.res_body.as_deref(), &e.completion), (&BodyState::Captured, Some("{\"ok\":1}"), &Completion::Finished));
        assert!(net.bodies.is_empty(), "the body must be consumed, not left behind");
    }

    /// The room a body takes in the budget is held until the consumer drops the record, and by nothing else.
    #[test]
    fn body_budget_is_held_until_the_record_is_dropped() {
        let (mut net, mut out) = (network(), Vec::new());
        let all = net.budget.available_permits();
        let room = net.budget.clone().try_acquire_many_owned(100).unwrap();
        net.on_event("Network.requestWillBeSent", &will_be_sent("r1"), &mut out);
        net.on_body(BodyResult { network_id: "r1".into(), state: BodyState::Captured, text: Some("x".repeat(100 * 1024)), hold: Some(room), waited: true }, &mut out);
        net.on_event("Network.loadingFinished", &json!({"requestId": "r1", "timestamp": 5.01}), &mut out);
        assert_eq!((net.budget.available_permits(), net.stats.body_budget_waits), (all - 100, 1), "held while the record waits for the consumer");
        let copy = out[0].clone();
        drop(out);
        assert_eq!(net.budget.available_permits(), all, "given back when the consumer is done with the record");
        drop(copy); // a copy never held any

        // A body nobody claims gives its room back when it is discarded.
        let room = net.budget.clone().try_acquire_many_owned(100).unwrap();
        net.bodies.insert("gone".into(), (BodyState::Captured, Some("x".into()), Instant::now() - ORPHAN_BODY_TTL - Duration::from_secs(1), Some(room)));
        net.sweep(&mut Vec::new());
        assert_eq!(net.budget.available_permits(), all);
    }

    #[test]
    fn body_in_the_usual_order_is_attached() {
        let (mut net, mut out) = (network(), Vec::new());
        net.on_event("Network.requestWillBeSent", &will_be_sent("r1"), &mut out);
        net.on_body(BodyResult { network_id: "r1".into(), state: BodyState::Captured, text: Some("x".into()), hold: None, waited: false }, &mut out);
        net.on_event("Network.loadingFinished", &json!({"requestId": "r1", "timestamp": 5.01}), &mut out);
        assert_eq!(exchange(&out).res_body.as_deref(), Some("x"));
    }

    #[test]
    fn passed_through_response_seen_before_its_request_is_not_closed_by_the_silence_rule() {
        let (mut net, mut out) = (network(), Vec::new());
        net.bodies.insert("r1".into(), (BodyState::SkippedStreaming, None, Instant::now(), None));
        net.on_event("Network.requestWillBeSent", &will_be_sent("r1"), &mut out);
        net.on_event("Network.responseReceived", &json!({"requestId": "r1", "response": {"status": 200, "headers": {}, "mimeType": "text/event-stream"}}), &mut out);
        net.open.get_mut("r1").unwrap().last = Instant::now() - Duration::from_secs(5);
        net.sweep(&mut out);
        assert!(out.is_empty(), "a quiet stream is still a stream");
        net.close_all(&mut out);
        assert_eq!((&exchange(&out).body, &exchange(&out).completion), (&BodyState::SkippedStreaming, &Completion::OpenAtSessionEnd));
    }

    #[test]
    fn body_whose_exchange_never_appears_is_discarded_after_a_while() {
        let (mut net, mut out) = (network(), Vec::new());
        net.bodies.insert("gone".into(), (BodyState::Captured, Some("x".into()), Instant::now() - ORPHAN_BODY_TTL - Duration::from_secs(1), None));
        net.bodies.insert("fresh".into(), (BodyState::Captured, Some("y".into()), Instant::now(), None));
        net.sweep(&mut out);
        assert_eq!(net.bodies.keys().collect::<Vec<_>>(), vec!["fresh"]);
    }

    #[test]
    fn plan_for_paused_responses() {
        assert_eq!(p(200, &[("Content-Type", "application/json")]), Plan::Copy);
        assert_eq!(p(204, &[]), Plan::Copy);
        assert_eq!(p(500, &[("content-type", "text/html")]), Plan::Copy);
        assert_eq!(p(302, &[("location", "/x")]), Plan::Pass);
        assert_eq!(p(200, &[("content-type", "text/event-stream; charset=utf-8")]), Plan::Skip(BodyState::SkippedStreaming));
        assert_eq!(p(200, &[("Content-Type", "TEXT/EVENT-STREAM")]), Plan::Skip(BodyState::SkippedStreaming));
        assert_eq!(p(200, &[("content-type", "image/png")]), Plan::Skip(BodyState::SkippedBinary));
        assert_eq!(p(200, &[("content-type", "application/json"), ("content-disposition", "attachment; filename=a.json")]), Plan::Skip(BodyState::SkippedDownload));
        assert_eq!(p(200, &[("content-type", "application/octet-stream"), ("content-disposition", "Attachment")]), Plan::Skip(BodyState::SkippedDownload));
        for mime in ["application/x-ndjson", "application/stream+json; charset=utf-8", "application/jsonl", "multipart/x-mixed-replace; boundary=x"] {
            assert_eq!(p(200, &[("content-type", mime)]), Plan::Skip(BodyState::SkippedStreaming), "{mime}");
        }
        assert_eq!(p(200, &[("content-type", "application/json; charset=utf-8")]), Plan::Copy, "ordinary JSON must still be copied");
        assert_eq!(p(200, &[("content-type", "application/json"), ("content-length", "2097153")]), Plan::Skip(BodyState::TooLarge));
        assert_eq!(p(200, &[("content-type", "application/json"), ("content-length", "2097152")]), Plan::Copy);
        assert_eq!(p(200, &[("content-length", "not a number")]), Plan::Copy);
    }
}
