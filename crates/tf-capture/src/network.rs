//! Network capture state machine (DESIGN.md D13–D15).
//!
//! * Bodies are copied while the response is paused by the Fetch domain. Each copy is its own task with a
//!   timeout and a cancel signal, and it always continues the request, so a stalled body cannot block
//!   the page, other exchanges, or the recorder.
//! * An exchange is closed exactly once and records how: Chrome does not report completion for bodies the
//!   page never reads, nor for requests of a document that was navigated away.
use crate::cdp::{Cdp, CdpError};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use tf_model::*;
use tokio::sync::{mpsc, oneshot};

pub const BODY_TIMEOUT: Duration = Duration::from_secs(2);
pub const MAX_BODY: usize = 2 * 1024 * 1024;
/// A response that has been silent this long without `loadingFinished` was not read by the page.
const UNREAD_SILENCE: Duration = Duration::from_millis(300);

/// An event ready to be redacted and written. Not yet redacted: must not be persisted as is.
#[derive(Debug, Clone)]
pub struct Captured {
    pub wall_ms: f64,
    pub event: Event,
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
    if mime.starts_with("text/event-stream") {
        return Plan::Skip(BodyState::SkippedStreaming);
    }
    if is_binary(&mime) || header("content-disposition").to_ascii_lowercase().starts_with("attachment") {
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
    /// Finished copies waiting for their exchange to close.
    bodies: HashMap<String, (BodyState, Option<String>)>,
    /// Copies in flight: sending on (or dropping) the channel cancels the copy.
    copying: HashMap<String, oneshot::Sender<()>>,
    extra_req: HashMap<String, Headers>,
    extra_res: HashMap<String, Headers>,
    body_tx: mpsc::UnboundedSender<BodyResult>,
    /// The action whose dispatch is in progress, per the browser's event order.
    dispatching: Option<u64>,
    pub stats: Stats,
}

impl Network {
    pub fn new(cdp: Cdp, session: String, body_tx: mpsc::UnboundedSender<BodyResult>) -> Network {
        Network { cdp, session, open: HashMap::new(), bodies: HashMap::new(), copying: HashMap::new(), extra_req: HashMap::new(), extra_res: HashMap::new(), body_tx, dispatching: None, stats: Stats::default() }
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
                    has_response: false, last: Instant::now(), streaming: p["type"] == "EventSource", ended_ms: None,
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
                tokio::spawn(copy_body(self.cdp.clone(), self.session.clone(), fetch_id, network_id, cancel_rx, self.body_tx.clone()));
            }
            other => {
                if let Plan::Skip(state) = other {
                    if state == BodyState::SkippedStreaming {
                        if let Some(o) = self.open.get_mut(&network_id) {
                            o.streaming = true;
                        }
                    }
                    self.bodies.insert(network_id, (state, None));
                }
                let _ = self.cdp.notify("Fetch.continueRequest", json!({"requestId": fetch_id}), Some(&self.session));
            }
        }
    }

    pub fn on_body(&mut self, r: BodyResult, out: &mut Vec<Captured>) {
        self.copying.remove(&r.network_id);
        if matches!(&r.state, BodyState::Unavailable { reason } if reason == "timeout") {
            self.stats.copy_timeouts += 1;
            let url = self.open.get(&r.network_id).map(|o| o.url.clone()).unwrap_or_default();
            out.push(Captured { wall_ms: now_ms(), event: Event::Warning { code: WarningCode::BodyCopyTimeout, detail: url } });
        }
        // If the exchange already closed (navigation, stop), the body has nowhere to go.
        if self.open.contains_key(&r.network_id) {
            self.bodies.insert(r.network_id, (r.state, r.text));
        }
    }

    /// Close responses the page is not going to finish reading. Call on a timer.
    pub fn sweep(&mut self, out: &mut Vec<Captured>) {
        let ids: Vec<String> = self.open.values().filter(|o| o.has_response && !o.streaming && !self.copying.contains_key(&o.id) && o.last.elapsed() > UNREAD_SILENCE).map(|o| o.id.clone()).collect();
        for id in ids {
            if let Some(o) = self.open.remove(&id) {
                self.close(o, Completion::UnreadByPage, out);
            }
        }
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
        let (body, res_body) = if !is_api(&o.rtype) {
            (BodyState::NotRecorded, None)
        } else if let Some(b) = copied {
            b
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
async fn copy_body(cdp: Cdp, session: String, fetch_id: Value, network_id: String, cancel: oneshot::Receiver<()>, done: mpsc::UnboundedSender<BodyResult>) {
    let unavailable = |reason: &str| (BodyState::Unavailable { reason: reason.into() }, None);
    let (state, text) = tokio::select! {
        r = cdp.call_with("Fetch.getResponseBody", json!({"requestId": fetch_id}), Some(&session), BODY_TIMEOUT) => match r {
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
        },
        // Fires on an explicit cancel and also when the sender is dropped.
        _ = cancel => unavailable("cancelled"),
    };
    // Whatever happened above, the page gets its response.
    let _ = cdp.notify("Fetch.continueRequest", json!({"requestId": fetch_id}), Some(&session));
    let _ = done.send(BodyResult { network_id, state, text });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(status: i64, h: &[(&str, &str)]) -> Plan {
        let h: Vec<(String, String)> = h.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        plan(status, &|n: &str| h.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.clone()).unwrap_or_default())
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
        assert_eq!(p(200, &[("content-type", "application/json"), ("content-disposition", "attachment; filename=a.json")]), Plan::Skip(BodyState::SkippedBinary));
        assert_eq!(p(200, &[("content-type", "application/json"), ("content-length", "2097153")]), Plan::Skip(BodyState::TooLarge));
        assert_eq!(p(200, &[("content-type", "application/json"), ("content-length", "2097152")]), Plan::Copy);
        assert_eq!(p(200, &[("content-length", "not a number")]), Plan::Copy);
    }
}
