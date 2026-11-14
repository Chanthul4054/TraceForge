//! Capture pipeline spike: CDP events -> redactor -> append-only NDJSON. Plus a small page driver for tests.
use crate::cdp::{Cdp, CdpErr};
use crate::redact::{Redacted, Redactor};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type R<T = ()> = Result<T, CdpErr>;
pub const RECORDER_JS: &str = include_str!("../recorder.js");
const MAX_BODY: f64 = 2.0 * 1024.0 * 1024.0;

pub fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}
pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0
}

pub struct Store {
    f: File,
    pub path: PathBuf,
    pub lines: usize,
}
impl Store {
    pub fn create(dir: &Path) -> Store {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("session.ndjson");
        Store { f: File::create(&path).unwrap(), path, lines: 0 }
    }
    /// Accepts only `Redacted`. One unbuffered write per record, so a killed process loses at most the record in flight.
    pub fn append(&mut self, r: &Redacted) {
        let mut line = r.as_str().as_bytes().to_vec();
        line.push(b'\n');
        self.f.write_all(&line).unwrap();
        self.lines += 1;
    }
}

#[derive(Default)]
struct Ex {
    id: String,
    method: String,
    url: String,
    rtype: String,
    wall: f64,
    req_headers: Map<String, Value>,
    post: Option<String>,
    status: i64,
    res_headers: Map<String, Value>,
    mime: String,
    body: Option<String>,
    body_state: String,
    loader: String,
    has_response: bool,
    last: Option<Instant>,
    note: String,
}

#[derive(Default)]
pub struct Stats {
    pub requests: usize,
    pub api_finished: usize,
    pub failed: usize,
    pub redirects: usize,
    pub body: HashMap<String, usize>,
    pub body_errors: Vec<String>,
    pub actions: usize,
}

pub struct Capture {
    pub red: Redactor,
    pub store: Store,
    ex: HashMap<String, Ex>,
    extra_req: HashMap<String, Value>,
    extra_res: HashMap<String, Value>,
    pub inflight: HashSet<String>,
    pub last_activity: Instant,
    pub stats: Stats,
    /// Test only: seeded secrets, to prove the raw stream really contained them.
    pub seeds: Vec<(String, String)>,
    pub raw_sightings: HashMap<String, usize>,
    pub raw_actions: Vec<Value>,
    pub crashed: bool,
    /// Bodies copied at the Fetch interception point, keyed by network request id. Err = why there is none.
    bodies: HashMap<String, Result<String, String>>,
}

fn is_binary(mime: &str) -> bool {
    ["image/", "video/", "audio/", "font/", "application/octet-stream"].iter().any(|m| mime.starts_with(m))
}
/// "fetch" (default): copy bodies while the response is paused. "network": ask after the fact (original design).
pub fn fetch_mode() -> bool {
    std::env::var("TF_BODY").map(|v| v != "network").unwrap_or(true)
}

fn hdrs(red: &mut Redactor, m: &Map<String, Value>) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.to_lowercase(), Value::String(red.header(k, v.as_str().unwrap_or(""))))).collect())
}
fn merge(into: &mut Map<String, Value>, extra: Option<Value>) {
    if let Some(Value::Object(m)) = extra {
        let lower: Map<String, Value> = std::mem::take(into).into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
        *into = lower;
        for (k, v) in m {
            into.insert(k.to_lowercase(), v);
        }
    }
}

impl Capture {
    pub fn new(dir: &Path, seeds: Vec<(String, String)>) -> Capture {
        Capture {
            red: Redactor::new(), store: Store::create(dir), ex: HashMap::new(), extra_req: HashMap::new(), extra_res: HashMap::new(),
            inflight: HashSet::new(), last_activity: Instant::now(), stats: Stats::default(), seeds, raw_sightings: HashMap::new(),
            raw_actions: Vec::new(), crashed: false, bodies: HashMap::new(),
        }
    }

    /// Write a harness-originated record (navigation, text snapshot, warning). Goes through the same gate.
    pub fn emit(&mut self, mut v: Value) {
        v["wall_ms"] = json!(now_ms());
        let sealed = self.red.seal(v);
        self.store.append(&sealed);
    }

    fn sight(&mut self, raw: &str) {
        for (label, v) in &self.seeds {
            if raw.contains(v.as_str()) {
                *self.raw_sightings.entry(label.clone()).or_default() += 1;
            }
        }
    }

    /// A response exists: fetch its body (API calls only) and persist.
    fn complete(&mut self, s: &mut Sess, mut e: Ex, encoded_len: f64) -> R {
        let api = e.rtype == "Fetch" || e.rtype == "XHR";
        let binary = is_binary(&e.mime);
        e.body_state = if !api {
            "not_captured".into()
        } else if let Some(b) = self.bodies.remove(&e.id) {
            match b { Ok(text) => { e.body = Some(text); "ok".into() } Err(state) => state }
        } else if binary {
            "skipped_binary".into()
        } else if encoded_len > MAX_BODY {
            "too_large".into()
        } else {
            match s.call("Network.getResponseBody", json!({"requestId": e.id})) {
                Ok(b) if b["base64Encoded"] == true => "binary".into(),
                Ok(b) => { e.body = b["body"].as_str().map(String::from); self.sight(e.body.as_deref().unwrap_or("")); "ok".into() }
                Err(CdpErr::Closed) => return Err(CdpErr::Closed),
                Err(err) => { self.stats.body_errors.push(format!("{} {} [{}] -> {:?}", e.method, e.url, e.note, err)); "unavailable".into() }
            }
        };
        if api {
            self.stats.api_finished += 1;
            *self.stats.body.entry(e.body_state.clone()).or_default() += 1;
        }
        self.finish(e);
        Ok(())
    }

    /// Finalise exchanges that will never get loadingFinished.
    /// `keep_loader = None`: responses silent for 400 ms (page never read the body).
    /// `keep_loader = Some(l)`: everything not belonging to document `l` (navigation, or "" at session end).
    pub fn sweep(&mut self, s: &mut Sess, keep_loader: Option<&str>) -> R {
        let ids: Vec<String> = self.ex.iter().filter(|(_, e)| match keep_loader {
            Some(l) => e.loader != l,
            None => e.has_response && e.last.map(|t| t.elapsed() > Duration::from_millis(400)).unwrap_or(false),
        }).map(|(k, _)| k.clone()).collect();
        for id in ids {
            self.inflight.remove(&id);
            let mut e = self.ex.remove(&id).unwrap();
            if e.has_response {
                e.note = if keep_loader.is_some() { "finalised at navigation".into() } else { "no loadingFinished: page did not read the body".into() };
                self.complete(s, e, 0.0)?;
            } else {
                e.body_state = "cancelled".into();
                e.note = "no response before navigation".into();
                self.stats.failed += 1;
                self.finish(e);
            }
        }
        Ok(())
    }

    fn finish(&mut self, mut e: Ex) {
        merge(&mut e.req_headers, self.extra_req.remove(&e.id));
        merge(&mut e.res_headers, self.extra_res.remove(&e.id));
        let red = &mut self.red;
        // Response first: that is where most secrets are first named.
        let res_body = e.body.as_deref().map(|b| red.body(&e.mime, b));
        let res_headers = hdrs(red, &e.res_headers);
        let req_headers = hdrs(red, &e.req_headers);
        let ct = e.req_headers.get("content-type").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let req_body = e.post.as_deref().map(|b| red.body(&ct, b));
        let rec = json!({
            "kind": "exchange", "wall_ms": e.wall, "type": e.rtype, "method": e.method, "url": red.url(&e.url),
            "req_headers": req_headers, "req_body": req_body, "status": e.status, "res_headers": res_headers,
            "mime": e.mime, "res_body": res_body, "body_state": e.body_state, "note": e.note,
        });
        let sealed = red.seal(rec);
        self.store.append(&sealed);
    }

    pub fn handle(&mut self, s: &mut Sess, ev: &Value) -> R {
        let method = ev["method"].as_str().unwrap_or("");
        let p = &ev["params"];
        let id = p["requestId"].as_str().unwrap_or("").to_string();
        if method.starts_with("Network.") || method == "Runtime.bindingCalled" || method == "Fetch.requestPaused" {
            self.last_activity = Instant::now();
            self.sight(&ev.to_string());
        }
        if std::env::var("TF_DEBUG").is_ok() && method.starts_with("Network.") {
            eprintln!("{method} {id} {} {}", p["request"]["url"].as_str().or(p["response"]["url"].as_str()).unwrap_or(""), p["errorText"].as_str().unwrap_or(""));
        }
        match method {
            "Network.requestWillBeSent" => {
                if let (Some(rr), Some(mut old)) = (p.get("redirectResponse"), self.ex.remove(&id)) {
                    old.status = rr["status"].as_i64().unwrap_or(0);
                    old.res_headers = rr["headers"].as_object().cloned().unwrap_or_default();
                    old.body_state = "redirect".into();
                    self.stats.redirects += 1;
                    self.finish(old);
                }
                let r = &p["request"];
                self.stats.requests += 1;
                self.inflight.insert(id.clone());
                self.ex.insert(id.clone(), Ex {
                    id, method: r["method"].as_str().unwrap_or("").into(), url: r["url"].as_str().unwrap_or("").into(),
                    rtype: p["type"].as_str().unwrap_or("").into(), wall: p["wallTime"].as_f64().unwrap_or(0.0) * 1000.0,
                    req_headers: r["headers"].as_object().cloned().unwrap_or_default(),
                    post: r["postData"].as_str().map(String::from), body_state: "pending".into(),
                    loader: p["loaderId"].as_str().unwrap_or("").into(), last: Some(Instant::now()), ..Default::default()
                });
            }
            // ExtraInfo carries the real Cookie / Set-Cookie headers.
            "Network.requestWillBeSentExtraInfo" => { self.extra_req.insert(id, p["headers"].clone()); }
            "Network.responseReceivedExtraInfo" => { self.extra_res.insert(id, p["headers"].clone()); }
            "Network.responseReceived" => {
                if let Some(e) = self.ex.get_mut(&id) {
                    let r = &p["response"];
                    e.status = r["status"].as_i64().unwrap_or(0);
                    e.res_headers = r["headers"].as_object().cloned().unwrap_or_default();
                    e.mime = r["mimeType"].as_str().unwrap_or("").into();
                    e.has_response = true;
                    e.last = Some(Instant::now());
                }
            }
            // Response is held here until we have a copy of the body; the page sees it only after continueRequest.
            "Fetch.requestPaused" => {
                let fid = p["requestId"].clone();
                if let Some(status) = p["responseStatusCode"].as_i64() {
                    let hdr = |n: &str| p["responseHeaders"].as_array().and_then(|a| a.iter().find(|h| h["name"].as_str().unwrap_or("").eq_ignore_ascii_case(n))).and_then(|h| h["value"].as_str()).unwrap_or("").to_string();
                    let nid = p["networkId"].as_str().unwrap_or("").to_string();
                    let got = if (300..400).contains(&status) {
                        None
                    } else if is_binary(&hdr("content-type")) {
                        Some(Err("skipped_binary".to_string()))
                    } else if hdr("content-length").parse::<f64>().unwrap_or(0.0) > MAX_BODY {
                        Some(Err("too_large".to_string()))
                    } else {
                        match s.call("Fetch.getResponseBody", json!({"requestId": fid})) {
                            Ok(b) => {
                                let raw = b["body"].as_str().unwrap_or("");
                                let text = if b["base64Encoded"] == true {
                                    use base64::Engine;
                                    base64::engine::general_purpose::STANDARD.decode(raw).ok().and_then(|d| String::from_utf8(d).ok())
                                } else { Some(raw.to_string()) };
                                match text { Some(t) => { self.sight(&t); Some(Ok(t)) } None => Some(Err("binary".to_string())) }
                            }
                            Err(CdpErr::Closed) => return Err(CdpErr::Closed),
                            Err(err) => { self.stats.body_errors.push(format!("{} [paused] -> {:?}", p["request"]["url"].as_str().unwrap_or(""), err)); Some(Err("unavailable".to_string())) }
                        }
                    };
                    if let (Some(g), false) = (got, nid.is_empty()) { self.bodies.insert(nid, g); }
                }
                match s.call("Fetch.continueRequest", json!({"requestId": fid})) {
                    Err(CdpErr::Closed) => return Err(CdpErr::Closed),
                    _ => {} // request already gone (navigation): nothing to continue
                }
            }
            "Network.dataReceived" => { if let Some(e) = self.ex.get_mut(&id) { e.last = Some(Instant::now()); } }
            // A new main-frame document: Chrome sends no further events for requests of the old one.
            "Page.frameNavigated" if p["frame"]["parentId"].is_null() => {
                let loader = p["frame"]["loaderId"].as_str().unwrap_or("").to_string();
                self.sweep(s, Some(&loader))?;
            }
            "Network.loadingFinished" => {
                self.inflight.remove(&id);
                if let Some(e) = self.ex.remove(&id) {
                    self.complete(s, e, p["encodedDataLength"].as_f64().unwrap_or(0.0))?;
                }
            }
            "Network.loadingFailed" => {
                self.inflight.remove(&id);
                if let Some(mut e) = self.ex.remove(&id) {
                    e.body_state = format!("failed: {}", p["errorText"].as_str().unwrap_or(""));
                    self.stats.failed += 1;
                    self.finish(e);
                }
            }
            "Runtime.bindingCalled" if p["name"] == "__tf" => {
                // Untrusted input: the page controls this context.
                let payload = p["payload"].as_str().unwrap_or("");
                if payload.len() > 64 * 1024 { return Ok(()); }
                if let Ok(a) = serde_json::from_str::<Value>(payload) {
                    self.raw_actions.push(a.clone());
                    self.stats.actions += 1;
                    let value = a["value"].as_str().map(|v| self.red.text(v));
                    let rec = json!({
                        "kind": "action", "wall_ms": a["t"], "type": a["type"], "locators": a["locators"], "secret": a["secret"],
                        "value": value, "name": a["name"], "url": self.red.url(a["url"].as_str().unwrap_or("")), "top": a["top"],
                    });
                    let sealed = self.red.seal(rec);
                    self.store.append(&sealed);
                }
            }
            "Inspector.targetCrashed" => {
                self.crashed = true;
                self.emit(json!({"kind": "warning", "what": "renderer_crashed"}));
            }
            _ => {}
        }
        Ok(())
    }
}

pub struct Sess {
    pub cdp: Cdp,
    pub sid: String,
}
impl Sess {
    pub fn call(&mut self, m: &str, p: Value) -> R<Value> {
        let sid = self.sid.clone();
        self.cdp.call(m, p, Some(&sid))
    }
}

/// Drives a page the way a user would, while feeding events to the capture pipeline (if any).
pub struct Drv {
    pub s: Sess,
    pub cap: Option<Capture>,
    mark: u64,
}

impl Drv {
    pub fn new(mut cdp: Cdp, cap: Option<Capture>) -> R<Drv> {
        let sid = cdp.attach_page()?;
        let mut d = Drv { s: Sess { cdp, sid }, cap, mark: 0 };
        d.s.call("Page.enable", json!({}))?;
        d.s.call("Runtime.enable", json!({}))?;
        d.s.call("Inspector.enable", json!({}))?;
        if d.cap.is_some() {
            d.s.call("Network.enable", json!({"maxTotalBufferSize": 200_000_000, "maxResourceBufferSize": 20_000_000}))?;
            if fetch_mode() {
                d.s.call("Fetch.enable", json!({"patterns": [
                    {"urlPattern": "*", "resourceType": "XHR", "requestStage": "Response"},
                    {"urlPattern": "*", "resourceType": "Fetch", "requestStage": "Response"}]}))?;
            }
            d.s.call("Runtime.addBinding", json!({"name": "__tf"}))?;
            d.s.call("Page.addScriptToEvaluateOnNewDocument", json!({"source": RECORDER_JS}))?;
        }
        Ok(d)
    }

    pub fn pump(&mut self, dur: Duration) -> R {
        let end = Instant::now() + dur;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if let Some(ev) = self.s.cdp.event(left.min(Duration::from_millis(20)))? {
                if let Some(c) = self.cap.as_mut() {
                    c.handle(&mut self.s, &ev)?;
                }
            }
            if let Some(c) = self.cap.as_mut() {
                c.sweep(&mut self.s, None)?;
            }
            if Instant::now() >= end {
                return Ok(());
            }
        }
    }

    /// Wait until no request is in flight and the network has been quiet for 300 ms.
    pub fn idle(&mut self) -> R {
        let start = Instant::now();
        loop {
            self.pump(Duration::from_millis(30))?;
            let quiet = match &self.cap {
                Some(c) => c.inflight.is_empty() && c.last_activity.elapsed() >= Duration::from_millis(300),
                None => start.elapsed() >= Duration::from_millis(300),
            };
            if quiet || start.elapsed() > Duration::from_secs(15) {
                return Ok(());
            }
        }
    }

    /// Session end: persist whatever is still open.
    pub fn flush(&mut self) -> R {
        self.idle()?;
        match self.cap.as_mut() { Some(c) => c.sweep(&mut self.s, Some("")), None => Ok(()) }
    }

    pub fn eval(&mut self, expr: &str) -> R<Value> {
        let mut last = CdpErr::Timeout("eval".into());
        for _ in 0..40 {
            match self.s.call("Runtime.evaluate", json!({"expression": expr, "returnByValue": true, "awaitPromise": true})) {
                Ok(r) if r.get("exceptionDetails").is_none() => return Ok(r["result"]["value"].clone()),
                Ok(r) => last = CdpErr::Protocol(r["exceptionDetails"].to_string()),
                Err(CdpErr::Closed) => return Err(CdpErr::Closed),
                Err(e) => last = e, // context destroyed mid-navigation: retry
            }
            self.pump(Duration::from_millis(50))?;
        }
        Err(last)
    }

    pub fn click_at(&mut self, x: f64, y: f64) -> R {
        for t in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let (button, n) = if t == "mouseMoved" { ("none", 0) } else { ("left", 1) };
            self.s.call("Input.dispatchMouseEvent", json!({"type": t, "x": x, "y": y, "button": button, "clickCount": n}))?;
        }
        Ok(())
    }

    /// Real (trusted) mouse click at the element's centre.
    pub fn click(&mut self, sel: &str) -> R {
        let expr = "(()=>{const e=document.querySelector(SEL);if(!e)return null;e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()".replace("SEL", &js(sel));
        let v = self.eval(&expr)?;
        let (x, y) = (v[0].as_f64().ok_or(CdpErr::Protocol(format!("no element {sel}")))?, v[1].as_f64().unwrap_or(0.0));
        self.click_at(x, y)
    }

    pub fn type_into(&mut self, sel: &str, text: &str) -> R {
        self.click(sel)?;
        self.s.call("Input.insertText", json!({"text": text}))?;
        Ok(())
    }

    /// Tag the current document so `wait_fresh` can tell when a different one is showing.
    pub fn mark(&mut self) -> R {
        self.mark += 1;
        self.eval(&format!("window.__mark={}", self.mark)).map(|_| ())
    }
    pub fn wait_fresh(&mut self) -> R {
        let expr = format!("window.__mark!=={} && document.readyState==='complete'", self.mark);
        for _ in 0..300 {
            self.pump(Duration::from_millis(50))?;
            if self.eval(&expr)? == true {
                return self.idle();
            }
        }
        Err(CdpErr::Timeout("wait_fresh".into()))
    }

    pub fn nav(&mut self, url: &str) -> R {
        self.mark()?;
        if let Some(c) = self.cap.as_mut() {
            c.emit(json!({"kind": "nav", "url": url}));
        }
        self.s.call("Page.navigate", json!({"url": url}))?;
        self.wait_fresh()
    }

    /// Record the visible result text after a step (used as the step's assertion).
    pub fn snapshot(&mut self) -> R {
        self.idle()?;
        let t = self.eval("document.querySelector('[data-testid=out]')?.innerText ?? null")?;
        if let (Some(c), Some(t)) = (self.cap.as_mut(), t.as_str()) {
            c.emit(json!({"kind": "assert", "testid": "out", "text": t}));
        }
        Ok(())
    }
}
