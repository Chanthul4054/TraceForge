//! Redaction (DESIGN.md D7, D17). Pure: no I/O.
//!
//! Three layers:
//! 1. Labelled and pattern rules (sensitive names, auth headers, cookies, token shapes).
//! 2. Unknown high-entropy values are redacted whether labelled or not.
//! 3. `finalize`: a last pass over the whole session with every secret learned during it.
//!
//! The session writer accepts only `Redacted`, which can be built only by `Redactor::seal`.
use aho_corasick::{AhoCorasick, MatchKind};
use base64::Engine;
use regex::{Captures, Regex};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use tf_model::{Action, Event, Exchange, Headers, Locator, Resolution};

/// A serialized record that has passed the redactor. The field is private: there is no other constructor.
pub struct Redacted(String);
impl Redacted {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub fn pct(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 1) && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn b64(s: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(s)
}

/// Shorter secrets are replaced where labelled but not hunted elsewhere: hunting "4921" would shred ordinary text.
const MIN_TRACK: usize = 8;
/// Unknown values: at least this long, containing a letter and a digit, with at least this entropy.
const OPAQUE_MIN_LEN: usize = 20;
const OPAQUE_MIN_ENTROPY: f64 = 3.5;

fn entropy(s: &str) -> f64 {
    let mut counts = [0usize; 256];
    s.bytes().for_each(|b| counts[b as usize] += 1);
    let n = s.len() as f64;
    counts.iter().filter(|&&c| c > 0).map(|&c| { let p = c as f64 / n; -p * p.log2() }).sum()
}

fn looks_opaque(t: &str) -> bool {
    if t.len() < OPAQUE_MIN_LEN || !t.bytes().any(|b| b.is_ascii_digit()) || !t.bytes().any(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    // Hex strings and UUIDs use at most 16 symbols, so their entropy often falls under the threshold
    // even when fully random. Mixed letters and digits in pure hex is enough.
    t.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') || entropy(t) >= OPAQUE_MIN_ENTROPY
}

/// A word written the way names are: lowercase, or capitalised parts of four letters or more (`TraceForge`,
/// `ArticlesList`, `editArticle`). Random letters rarely fall that way: of the random base64url tokens in
/// `random_base64url_tokens_leak_no_more_than_the_ones_without_a_digit`, 1.78% of 24 characters go unredacted (1.54%
/// with lowercase words alone), 0.50% of 32 (0.48%), and 0.12% of 43, as before.
static READABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[a-z]+|[a-z]*(?:[A-Z][a-z]{3,})+)$").unwrap());

/// The part of a candidate that could be a random value: without the readable words in front of it.
/// `notification-mark-read-8NnQy36xaMtB` is a label and a 12-character record id, and a 12-character id is
/// below the threshold wherever else it appears (the same id stands unredacted in its URL). So are the slug of a
/// title, `TraceForge-reference-article-3f1f6b6a`, and a bundler's chunk name, `EditArticle-DVv3WbXa`. Only
/// READABLE words at the front are set aside, and none at all if they name something sensitive (`api-key-...`).
fn unlabelled<'a>(t: &'a str, key_re: &Regex) -> &'a str {
    let mut rest = t;
    while let Some(i) = rest.find(['-', '_']) {
        if i == 0 || !READABLE.is_match(&rest[..i]) {
            break;
        }
        rest = &rest[i + 1..];
    }
    if key_re.is_match(&t[..t.len() - rest.len()]) { t } else { rest }
}

pub struct Redactor {
    ids: HashMap<String, usize>,
    known: Vec<(String, String)>, // (literal to hunt, placeholder)
    hunted: HashSet<String>,      // the literals in `known`, so a duplicate check does not scan the list
    /// A secret was learned from a name or a shape, so text written earlier may hold it in the clear.
    backlog: bool,
    /// One-pass matcher over `known[..indexed]`. The newest few literals (`known[indexed..]`) are searched
    /// one by one and folded into the matcher in batches, so neither many secrets (a per-secret search made
    /// a 30-minute session cost most of a CPU core and 400 s to finalise) nor a steady trickle of new ones
    /// (rebuilding per secret is quadratic) is expensive.
    matcher: Option<AhoCorasick>,
    indexed: usize,
    // Shared, never cloned: a cloned `Regex` starts with empty search caches and rebuilds them on first use, which
    // per string of a body was 95% of the time on a body of 5,000 tokens. `text_rules` takes these by `Arc`.
    key_re: Arc<Regex>,
    token_res: Vec<Arc<Regex>>,
    param_re: Arc<Regex>,
    userinfo_re: Arc<Regex>,
    multipart_re: Arc<Regex>,
    opaque_re: Arc<Regex>,
}

impl Default for Redactor {
    fn default() -> Self {
        Self::new()
    }
}

impl Redactor {
    pub fn new() -> Self {
        let r = |s: &str| Arc::new(Regex::new(s).unwrap());
        Redactor {
            ids: HashMap::new(),
            known: Vec::new(),
            hunted: HashSet::new(),
            backlog: false,
            matcher: None,
            indexed: 0,
            key_re: r(r"(?i)passw|pwd|secret|token|api[-_]?key|authorization|credential|session[-_]?id|^sid$|cookie|csrf|xsrf|signature|private[-_]?key|ssn|card[-_]?num|cvv|^otp$|^pin$"),
            token_res: vec![
                r(r"eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*"), // JWT
                r(r"(?i)\b(?:bearer|basic)\s+([A-Za-z0-9._~+/=-]{8,})"),       // auth scheme + credential
                r(r"\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{8,}"),            // Stripe-style
                r(r"\bgh[pousr]_[A-Za-z0-9]{20,}"),                            // GitHub
                r(r"\bAKIA[0-9A-Z]{16}\b"),                                    // AWS access key id
                r(r"\bxox[baprs]-[A-Za-z0-9-]{10,}"),                          // Slack
            ],
            param_re: r(r#"([?&;]|^)([A-Za-z0-9_.\-\[\]%]+)=([^&#;\s"'<>]*)"#),
            userinfo_re: r(r"://([^/\s:@]+):([^/\s@]+)@"),
            multipart_re: r(r#"(?i)(name="([^"]+)"[^\r\n]*(?:\r?\n[^\r\n]+)*\r?\n\r?\n)([^\r\n]*)"#),
            // No '/', '.', ':' in the class, so URLs, hostnames, paths and timestamps split into short pieces.
            opaque_re: r(r"[A-Za-z0-9_\-]{20,}={0,2}"),
        }
    }

    /// True once after a secret was learned that earlier output may contain in the clear.
    pub fn take_backlog(&mut self) -> bool {
        std::mem::take(&mut self.backlog)
    }
    pub fn has_backlog(&self) -> bool {
        self.backlog
    }

    /// Rule-based redaction of one event, whatever its kind.
    pub fn event(&mut self, event: &mut Event) {
        match event {
            Event::Exchange(e) => self.exchange(e),
            Event::Action(a) => self.action(a),
            Event::LocatorResolved { locators, resolution, .. } => self.locators(locators, resolution),
            Event::Navigation { url } => *url = self.url(url),
            Event::SessionStarted { target_url, .. } => *target_url = self.url(target_url),
            Event::Warning { detail, .. } => *detail = self.text(detail),
            Event::SessionEnded { .. } => {}
        }
    }

    pub fn secrets_seen(&self) -> usize {
        self.ids.len()
    }

    /// Stable placeholder per distinct value; registers the value and its encodings for hunting everywhere else.
    fn ph(&mut self, value: &str) -> String {
        let n = self.ids.len() + 1;
        let id = *self.ids.entry(value.to_string()).or_insert(n);
        let ph = format!("{{{{secret:{id}}}}}");
        if value.len() >= MIN_TRACK && id == n {
            self.backlog = true;
            let js = serde_json::to_string(value).unwrap();
            for v in [value.to_string(), pct(value), b64(value), js[1..js.len() - 1].to_string()] {
                if !self.hunted.insert(v.clone()) {
                    continue;
                }
                // The newest literals are replaced before the indexed ones. That order is wrong only if a new
                // literal sits INSIDE an older one (the older, longer one would be left in pieces), so in that
                // rare case everything is re-indexed and the matcher's longest-match rule decides.
                if self.known[..self.indexed].iter().any(|(k, _)| k.contains(v.as_str())) {
                    self.indexed = 0;
                    self.matcher = None;
                }
                self.known.push((v, ph.clone()));
            }
        }
        ph
    }

    fn scrub(&mut self, s: &str) -> String {
        const BATCH: usize = 64;
        if self.known.len() - self.indexed > BATCH || (self.matcher.is_none() && self.known.len() > BATCH) {
            // Longest match wins, so a secret that contains another is replaced whole.
            self.matcher = AhoCorasick::builder().match_kind(MatchKind::LeftmostLongest).build(self.known.iter().map(|(v, _)| v.as_str())).ok();
            self.indexed = if self.matcher.is_some() { self.known.len() } else { 0 };
        }
        let mut out = s.to_string();
        let mut recent: Vec<&(String, String)> = self.known[self.indexed..].iter().collect();
        recent.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        for (v, ph) in recent {
            if out.contains(v.as_str()) {
                out = out.replace(v.as_str(), ph);
            }
        }
        match &self.matcher {
            Some(m) if self.indexed > 0 => {
                let placeholders: Vec<&str> = self.known[..self.indexed].iter().map(|(_, ph)| ph.as_str()).collect();
                m.replace_all(&out, &placeholders)
            }
            _ => out,
        }
    }

    /// Free text: token shapes, sensitive `name=value` pairs, URL userinfo, unknown high-entropy values,
    /// then every secret already known.
    pub fn text(&mut self, s: &str) -> String {
        let out = self.text_rules(s);
        self.scrub(&out)
    }

    /// The rules of `text` without the final hunt for known secrets. Used inside JSON, where the hunt
    /// runs once over the whole body instead of once per string.
    fn text_rules(&mut self, s: &str) -> String {
        let mut out = s.to_string();
        for re in self.token_res.clone() {
            let found: Vec<String> = re.captures_iter(&out).map(|c| c.get(1).unwrap_or(c.get(0).unwrap()).as_str().to_string()).collect();
            for f in found {
                let ph = self.ph(&f);
                out = out.replace(&f, &ph);
            }
        }
        let (param_re, key_re, user_re, opaque_re) = (self.param_re.clone(), self.key_re.clone(), self.userinfo_re.clone(), self.opaque_re.clone());
        out = param_re
            .replace_all(&out, |c: &Captures| {
                if key_re.is_match(&unpct(&c[2])) && !c[3].is_empty() && !c[3].starts_with("{{secret:") {
                    let ph = self.ph(&unpct(&c[3]));
                    self.ph(&c[3]);
                    format!("{}{}={}", &c[1], &c[2], ph)
                } else {
                    c[0].to_string()
                }
            })
            .into_owned();
        out = user_re.replace_all(&out, |c: &Captures| format!("://{}:{}@", &c[1], self.ph(&c[2]))).into_owned();
        // Layer 2: conservative default for values nothing above recognised.
        // A value recognised by its look alone was recognised the same way wherever it appeared before:
        // it does not, by itself, call for rewriting what is already on disk.
        let backlog = self.backlog;
        let out = opaque_re.replace_all(&out, |c: &Captures| if looks_opaque(unlabelled(&c[0], &key_re)) { self.ph(&c[0]) } else { c[0].to_string() }).into_owned();
        self.backlog = backlog;
        out
    }

    pub fn url(&mut self, u: &str) -> String {
        self.text(u)
    }

    pub fn header(&mut self, name: &str, value: &str) -> String {
        let n = name.to_ascii_lowercase();
        match n.as_str() {
            "authorization" | "proxy-authorization" => {
                let (scheme, cred) = value.split_once(' ').unwrap_or(("", value));
                self.ph(value);
                let ph = self.ph(cred.trim());
                if scheme.is_empty() { ph } else { format!("{scheme} {ph}") }
            }
            "cookie" => value.split(';').map(|kv| self.cookie_pair(kv)).collect::<Vec<_>>().join(";"),
            // CDP joins multiple Set-Cookie headers with newlines.
            "set-cookie" => value
                .split('\n')
                .map(|line| {
                    let mut parts = line.splitn(2, ';');
                    let first = self.cookie_pair(parts.next().unwrap_or(""));
                    match parts.next() { Some(attrs) => format!("{first};{attrs}"), None => first }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            // A CORS flag, not a credential: its value is `true`. Redacted, a recorded cross-origin response is
            // refused by the browser at replay and the page never sees it (found on cypress-realworld-app).
            "access-control-allow-credentials" => self.text(value),
            _ if self.key_re.is_match(&n) => self.ph(value),
            _ => self.text(value),
        }
    }

    fn cookie_pair(&mut self, kv: &str) -> String {
        match kv.split_once('=') {
            Some((k, v)) if !v.is_empty() => format!("{}={}", k, self.ph(v)),
            _ => kv.to_string(),
        }
    }

    fn headers(&mut self, h: &Headers) -> Headers {
        h.iter().map(|(k, v)| (k.to_ascii_lowercase(), self.header(k, v))).collect()
    }

    pub fn json(&mut self, v: &mut Value, force: bool) {
        match v {
            Value::Object(m) => {
                for (k, val) in m.iter_mut() {
                    let sens = force || self.key_re.is_match(k);
                    match val {
                        Value::String(s) if sens => *val = Value::String(self.ph(s)),
                        Value::Number(n) if sens => *val = Value::String(self.ph(&n.to_string())),
                        _ => self.json(val, sens),
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.json(x, force)),
            Value::String(s) if force => *v = Value::String(self.ph(s)),
            Value::String(s) => *v = Value::String(self.body_rules("", s)),
            _ => {}
        }
    }

    /// A body, or any string that may itself be JSON, a form, multipart, or plain text.
    pub fn body(&mut self, mime: &str, s: &str) -> String {
        let out = self.body_rules(mime, s);
        self.scrub(&out)
    }

    fn body_rules(&mut self, mime: &str, s: &str) -> String {
        let t = s.trim_start();
        if t.starts_with('{') || t.starts_with('[') {
            if let Ok(mut v) = serde_json::from_str::<Value>(s) {
                self.json(&mut v, false);
                return v.to_string();
            }
        }
        if mime.contains("multipart") || s.contains("Content-Disposition: form-data") {
            let (re, key_re) = (self.multipart_re.clone(), self.key_re.clone());
            let out = re.replace_all(s, |c: &Captures| if key_re.is_match(&c[2]) { format!("{}{}", &c[1], self.ph(&c[3])) } else { c[0].to_string() }).into_owned();
            return self.text_rules(&out);
        }
        self.text_rules(s)
    }

    /// Redact every field of an exchange in place. Response first: that is where most secrets are first named.
    pub fn exchange(&mut self, e: &mut Exchange) {
        let mime = e.mime.clone();
        e.res_body = e.res_body.take().map(|b| self.body(&mime, &b));
        e.res_headers = self.headers(&e.res_headers);
        let ct = e.req_headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map(|(_, v)| v.clone()).unwrap_or_default();
        e.req_headers = self.headers(&e.req_headers);
        e.req_body = e.req_body.take().map(|b| self.body(&ct, &b));
        e.url = self.url(&e.url);
    }

    /// Redact an action in place. A secret field never carries a value, whatever the page sent.
    pub fn action(&mut self, a: &mut Action) {
        a.value = if a.secret { None } else { a.value.take().map(|v| self.text(&v)) };
        a.url = self.url(&a.url);
        a.ahead = self.text(&a.ahead); // may name an element of the page
        if let Some(t) = &mut a.target {
            t.text = self.text(&t.text);
            for v in t.attrs.values_mut() {
                *v = self.text(v);
            }
        }
        self.locators(&mut a.locators, &mut a.resolution);
    }

    /// Locators quote text from the page. If that text is a secret, the locator is redacted and can no longer
    /// find anything, so it is marked unverified, and a resolution left without a usable locator becomes
    /// unresolved: a missing step is reported, a secret is not kept.
    fn locators(&mut self, list: &mut [Locator], resolution: &mut Resolution) {
        for l in list.iter_mut() {
            let selector = self.text(&l.selector);
            if selector != l.selector {
                (l.selector, l.code, l.matches, l.hits_target) = (selector, self.text(&l.code), 0, false);
            }
        }
        if let Resolution::Unresolved { reason } = resolution {
            *reason = self.text(reason);
        }
        if matches!(resolution, Resolution::Verified { .. }) && !list.iter().any(Locator::verified) {
            *resolution = Resolution::Unresolved { reason: "the locator quoted a secret and was redacted".into() };
        }
    }

    // Record field names and enum discriminants belong to the wire format. Header and
    // attribute maps, on the other hand, contain names supplied by the application.
    fn scrub_fields(&mut self, value: &mut Value, parent: Option<&str>) {
        match value {
            Value::Object(fields) if matches!(parent, Some("req_headers" | "res_headers" | "attrs")) => {
                for (key, mut data) in std::mem::take(fields) {
                    self.scrub_fields(&mut data, None);
                    fields.insert(self.scrub(&key), data);
                }
            }
            Value::Object(fields) => {
                let event = fields.get("kind").and_then(Value::as_str);
                let ended = parent == Some("record") && event == Some("session_ended");
                let warning = parent == Some("record") && event == Some("warning");
                for (key, data) in fields {
                    let discriminator = matches!((parent, key.as_str()),
                        (Some("record"), "kind" | "action") | (Some("locators"), "kind")
                        | (Some("resolution"), "status" | "when") | (Some("body"), "state")
                        | (Some("completion"), "how") | (Some("attribution"), "outcome" | "basis"))
                        || (ended && key == "reason") || (warning && key == "code");
                    if !discriminator {
                        self.scrub_fields(data, parent.map(|_| key.as_str()));
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.scrub_fields(item, parent)),
            Value::String(s) => *s = self.scrub(s),
            _ => {}
        }
    }

    fn scrub_json(&mut self, value: &mut Value) {
        let is_record = value.get("seq").is_some() && value.get("wall_ms").is_some() && value.get("kind").is_some();
        self.scrub_fields(value, is_record.then_some("record"));
    }

    /// Seal a record with every secret learned so far, preserving the session schema.
    pub fn seal<T: Serialize>(&mut self, record: &T) -> Redacted {
        if self.known.is_empty() {
            return Redacted(serde_json::to_string(record).expect("record serializes"));
        }
        let mut value = serde_json::to_value(record).expect("record serializes");
        self.scrub_json(&mut value);
        Redacted(value.to_string())
    }

    /// Layer 3: rewrite a whole session with every secret learned during it. Run before a session is
    /// finalised or exported. Closes the case where a secret was written before it was first labelled.
    pub fn finalize(&mut self, session_text: &str) -> String {
        if !session_text.trim_start().starts_with('{') {
            return self.scrub(session_text);
        }
        session_text.split_inclusive('\n').map(|line| {
            match serde_json::from_str::<Value>(line) {
                Ok(mut value) if value.is_object() => {
                    self.scrub_json(&mut value);
                    let mut out = value.to_string();
                    if line.ends_with('\n') { out.push('\n'); }
                    out
                }
                _ => self.scrub(line),
            }
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tf_model::*;

    /// High-entropy secret: caught by name, by echo, and on its own.
    const S: &str = "S3cr3t-Value_0123456789abcdef";
    /// Low-entropy secret: caught only when labelled (or later, by `finalize`).
    const LOW: &str = "correct horse battery staple";

    fn clean(out: &str) {
        for v in [S.to_string(), pct(S), b64(S)] {
            assert!(!out.contains(&v), "leaked: {out}");
        }
    }
    fn learned() -> Redactor {
        let mut r = Redactor::new();
        r.body("", &json!({"token": S}).to_string());
        r
    }

    // ── Layer 1: labelled and pattern rules ──
    #[test] fn bearer_header() { let mut r = Redactor::new(); let o = r.header("Authorization", &format!("Bearer {S}")); clean(&o); assert!(o.starts_with("Bearer {{secret:")); }
    #[test] fn basic_header() { let mut r = Redactor::new(); clean(&r.header("authorization", &format!("Basic {}", b64(&format!("user:{S}"))))); }
    #[test] fn cookie_multi() { let mut r = Redactor::new(); let o = r.header("Cookie", &format!("theme=dark; sid={S}; x=1")); clean(&o); assert!(o.contains("sid={{secret:")); }
    #[test] fn set_cookie_multi_line() { let mut r = Redactor::new(); let o = r.header("Set-Cookie", &format!("a=1; Path=/\nsid={S}; HttpOnly; Path=/")); clean(&o); assert!(o.contains("HttpOnly")); }
    #[test] fn cors_credentials_flag_is_kept_and_credential_headers_are_not() {
        let mut r = Redactor::new();
        assert_eq!((r.header("Access-Control-Allow-Credentials", "true"), r.secrets_seen()), ("true".to_string(), 0));
        clean(&r.header("Access-Control-Allow-Credentials", S)); // whatever else stands there is still judged by its look
        clean(&r.header("X-Credential", S));
        assert!(r.header("X-User-Credentials", "true").starts_with("{{secret:"));
    }
    #[test] fn custom_key_header() { let mut r = Redactor::new(); clean(&r.header("X-Api-Key", S)); clean(&r.header("x-csrf-token", S)); clean(&r.header("X-Auth-Token", S)); }
    #[test] fn query_params_any_case() { let mut r = Redactor::new(); clean(&r.url(&format!("https://a.test/x?id=4&Access_Token={S}&q=1"))); clean(&r.url(&format!("https://a.test/x?apiKey={}", pct(S)))); }
    #[test] fn query_param_special_chars() { let mut r = Redactor::new(); let s = "p@ss w0rd!#long"; let o = r.url(&format!("https://a.test/?password={}&z=1", pct(s))); assert!(!o.contains(&pct(s)) && o.contains("z=1"), "{o}"); }
    #[test] fn json_nested_arrays_case() {
        let mut r = Redactor::new();
        let o = r.body("application/json", &json!({"data": [{"user": {"Password": LOW, "name": "x"}}, {"clientSecret": S}], "refresh_token": S}).to_string());
        clean(&o);
        assert!(!o.contains(LOW) && o.contains("\"name\":\"x\""), "{o}");
    }
    #[test] fn json_sensitive_object_subtree() { let mut r = Redactor::new(); clean(&r.body("", &json!({"credentials": {"a": S, "b": [S]}}).to_string())); }
    #[test] fn numeric_secret_in_place() { let mut r = Redactor::new(); let o = r.body("", r#"{"pin":4921,"otp":"118833","n":4921}"#); assert!(!o.contains("\"pin\":4921") && !o.contains("118833"), "{o}"); }
    #[test] fn jwt_unlabelled() { let mut r = Redactor::new(); let j = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ4In0.c2lnbmF0dXJlMTIz"; let o = r.body("", &json!({"data": j, "msg": format!("tok {j} ok")}).to_string()); assert!(!o.contains(j), "{o}"); }
    #[test] fn vendor_tokens_unlabelled() { let mut r = Redactor::new(); for t in ["ghp_0123456789abcdefghijABCDEFGHIJ", "sk_live_abcdefgh12345678", "AKIAIOSFODNN7EXAMPLE", "xoxb-1234567890-abcdef"] { let o = r.text(&format!("value is {t}.")); assert!(!o.contains(t), "{o}"); } }
    #[test] fn form_body() { let mut r = Redactor::new(); let o = r.body("application/x-www-form-urlencoded", &format!("user=bob&password={}&remember=1", pct(LOW))); assert!(!o.contains(&pct(LOW)) && o.contains("user=bob") && o.contains("remember=1"), "{o}"); }
    #[test] fn multipart_body() { let mut r = Redactor::new(); let o = r.body("multipart/form-data; boundary=x", &format!("--x\r\nContent-Disposition: form-data; name=\"password\"\r\n\r\n{LOW}\r\n--x\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\nbob\r\n--x--")); assert!(!o.contains(LOW) && o.contains("bob"), "{o}"); }
    #[test] fn json_inside_json_string() { let mut r = Redactor::new(); let o = r.body("", &json!({"payload": json!({"token": LOW}).to_string()}).to_string()); assert!(!o.contains(LOW), "{o}"); }
    #[test] fn url_userinfo() { let mut r = Redactor::new(); let o = r.url("https://bob:hunter2@a.test/x"); assert!(!o.contains("hunter2"), "{o}"); }
    #[test] fn bearer_in_plain_text() { let mut r = Redactor::new(); clean(&r.text(&format!("curl -H 'Authorization: Bearer {S}' https://a.test"))); }
    #[test] fn referer_header_with_token() { let mut r = Redactor::new(); clean(&r.header("Referer", &format!("https://a.test/cb?code=1&access_token={S}"))); }

    // ── Value tracking: once seen under a sensitive name, removed everywhere, in any encoding ──
    fn learned_low() -> Redactor { let mut r = Redactor::new(); r.body("", &json!({"password": LOW}).to_string()); r }
    #[test] fn echo_in_innocuous_field() { let mut r = learned_low(); let o = r.body("", &json!({"note": format!("you typed {LOW} ok")}).to_string()); assert!(!o.contains(LOW), "{o}"); }
    #[test] fn echo_in_url_path() { let mut r = learned(); clean(&r.url(&format!("https://a.test/session/{S}/detail"))); }
    #[test] fn echo_url_encoded() { let mut r = learned_low(); let o = r.text(&format!("x={}", pct(LOW))); assert!(!o.contains(&pct(LOW)), "{o}"); }
    #[test] fn echo_base64() { let mut r = learned_low(); let o = r.body("", &json!({"debug": b64(LOW)}).to_string()); assert!(!o.contains(&b64(LOW)), "{o}"); }
    #[test] fn echo_in_non_json_body() { let mut r = learned_low(); let o = r.body("text/html", &format!("<input value=\"{LOW}\">")); assert!(!o.contains(LOW), "{o}"); }
    #[test] fn secret_with_json_special_chars() {
        let s = r#"qu"ote\back/slash secret"#;
        let mut r = Redactor::new();
        r.body("", &json!({"password": s}).to_string());
        let sealed = r.seal(&json!({"note": format!("x {s} y")}));
        let escaped = serde_json::to_string(s).unwrap();
        assert!(!sealed.as_str().contains(&escaped[1..escaped.len() - 1]), "{}", sealed.as_str());
        assert!(serde_json::from_str::<Value>(sealed.as_str()).is_ok());
    }
    #[test] fn seal_catches_secret_learned_later_in_same_record() {
        let mut r = Redactor::new();
        let note = r.text(&format!("hello {LOW}"));                      // not yet known: passes through
        let body = r.body("", &json!({"password": LOW}).to_string());    // now learned
        assert!(note.contains(LOW));
        assert!(!r.seal(&json!({"note": note, "body": body})).as_str().contains(LOW));
    }
    #[test] fn a_secret_containing_another_is_replaced_whole() {
        let mut r = Redactor::new();
        let (short, long) = ("abcdefgh-inner", "PREFIX-abcdefgh-inner-SUFFIX");
        r.body("", &json!({"token": short}).to_string());
        r.body("", &json!({"password": long}).to_string());
        let out = r.seal(&json!({"note": format!("{long} and {short}")}));
        assert!(!out.as_str().contains("abcdefgh") && !out.as_str().contains("PREFIX") && !out.as_str().contains("SUFFIX"), "{}", out.as_str());
    }
    #[test] fn new_secret_inside_an_older_indexed_one_does_not_leave_the_older_one_in_pieces() {
        let mut r = Redactor::new();
        let outer = "OUTER-left-abcdefgh-inner-right-OUTER";
        r.body("", &json!({"password": outer}).to_string());
        for i in 0..200 { r.body("", &json!({"password": format!("filler secret number {i:04}")}).to_string()); } // push `outer` into the indexed set
        r.body("", &json!({"token": "abcdefgh-inner"}).to_string()); // newer, and inside `outer`
        let out = r.seal(&json!({"note": format!("x {outer} y abcdefgh-inner z")}));
        assert!(!out.as_str().contains("OUTER") && !out.as_str().contains("left") && !out.as_str().contains("abcdefgh"), "{}", out.as_str());
    }
    #[test] fn one_body_with_thousands_of_new_tokens_is_fast() {
        let ids: Vec<String> = tokens(HEX, 32, 5000, false);
        let body = json!({"items": ids}).to_string();
        let mut r = Redactor::new();
        let started = std::time::Instant::now();
        let out = r.body("application/json", &body);
        let took = started.elapsed();
        assert_eq!(out.matches("{{secret:").count(), ids.len());
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    }
    #[test] fn thousands_of_known_secrets_are_all_still_removed() {
        let mut r = Redactor::new();
        let secrets: Vec<String> = (0..3000).map(|i| format!("low entropy secret number {i:05}")).collect();
        for s in &secrets { r.body("", &json!({"password": s}).to_string()); }
        let text = secrets.iter().map(|s| format!("note {s} end")).collect::<Vec<_>>().join("\n");
        let started = std::time::Instant::now();
        let out = r.finalize(&text);
        assert!(secrets.iter().all(|s| !out.contains(s.as_str())));
        assert_eq!(out.matches("{{secret:").count(), 3000);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "scrubbing must not slow down with the number of secrets: {:?}", started.elapsed());
    }
    #[test] fn locator_quoting_a_secret_is_redacted_and_unverified() {
        let mut r = Redactor::new();
        let loc = |text: &str| Locator { kind: LocatorKind::Preferred, selector: format!("internal:text=\"{text}\"i"), code: format!("getByText('{text}')"), matches: 1, hits_target: true };
        let verified = Resolution::Verified { when: ResolvedWhen::BeforeAction, resolve_ms: 1.0, queued_ms: 0.0 };
        let target = Target { tag: "button".into(), attrs: [("aria-label".to_string(), S.to_string())].into(), text: format!("copy {S}"), path: vec![0] };
        let mut a = Action { id: 1, locators: vec![loc(S), loc("Save")], resolution: verified.clone(), target: Some(target), url: "http://a.test/".into(), top_frame: true, ..Default::default() };
        r.action(&mut a);
        clean(&serde_json::to_string(&a).unwrap());
        assert!(!a.locators[0].verified(), "a redacted locator must not be offered for generation");
        assert_eq!((&a.locators[1], &a.resolution), (&loc("Save"), &verified), "an ordinary locator is untouched");

        // The only locator quoted the secret: the action is unresolved, whichever record carried the result.
        let mut a = Action { id: 2, locators: vec![loc(S)], resolution: verified.clone(), ..Default::default() };
        r.action(&mut a);
        assert!(matches!(a.resolution, Resolution::Unresolved { .. }) && a.locator().is_none());
        let mut late = Event::LocatorResolved { action_id: 3, locators: vec![loc(S)], resolution: verified };
        r.event(&mut late);
        clean(&serde_json::to_string(&late).unwrap());
        assert!(matches!(late, Event::LocatorResolved { resolution: Resolution::Unresolved { .. }, .. }));
    }
    #[test] fn backlog_is_raised_by_named_secrets_only() {
        let mut r = Redactor::new();
        r.body("application/json", &json!({"id": "3f2a9c1e-77aa-4b1c-9d0e-5a6b7c8d9e0f", "note": "hello"}).to_string());
        assert!(!r.take_backlog(), "a value caught by its look was caught everywhere it appeared");
        r.body("application/json", &json!({"password": LOW}).to_string());
        assert!(r.take_backlog(), "a value learned from its name may sit unredacted in earlier output");
        assert!(!r.take_backlog(), "reported once");
        r.body("application/json", &json!({"password": LOW}).to_string());
        assert!(!r.take_backlog(), "a secret already known is not news");
    }
    #[test] fn placeholders_are_stable() { let mut r = Redactor::new(); let a = r.header("x-api-key", S); let b = r.body("", &json!({"token": S}).to_string()); assert!(b.contains(&a)); }
    #[test] fn sealed_output_is_valid_json() { let mut r = learned(); let s = r.seal(&json!({"a": S, "b": [S, {"c": S}]})); assert!(serde_json::from_str::<Value>(s.as_str()).is_ok()); clean(s.as_str()); }

    // ── Layer 2: unknown values, no label, no known shape (A27) ──
    #[test] fn opaque_in_innocuous_json_field() { let mut r = Redactor::new(); clean(&r.body("", &json!({"data": S}).to_string())); }
    #[test] fn opaque_in_url_path_and_query() { let mut r = Redactor::new(); clean(&r.url(&format!("https://a.test/v1/{S}/items?ref={S}"))); }
    #[test] fn opaque_in_unknown_header() { let mut r = Redactor::new(); clean(&r.header("X-Request-Context", S)); }
    #[test] fn opaque_in_plain_text() { let mut r = Redactor::new(); clean(&r.body("text/plain", &format!("ok {S} done"))); }
    #[test] fn opaque_first_sighting_is_never_written() {
        let mut r = Redactor::new();
        let note = r.text(S);
        let first = r.seal(&json!({"note": note}));
        clean(first.as_str());
    }
    #[test] fn opaque_hex_and_uuid() {
        let mut r = Redactor::new();
        for t in ["9f86d081884c7d659a2feaa0c55ad015a3bf4f1b", "3f2a9c1e-7b4d-4e8a-9c2f-1a5b7d3e9f60"] { let o = r.text(&format!("id {t} end")); assert!(!o.contains(t), "{o}"); }
    }
    /// A readable label joined to a short generated id is an identifier of the page, not a credential
    /// (found on cypress-realworld-app: `data-test="notification-mark-read-8NnQy36xaMtB"`).
    #[test] fn labelled_short_ids_are_not_secrets_and_labelled_secrets_still_are() {
        let loc = |text: &str| Locator { kind: LocatorKind::Preferred, selector: format!("[data-test=\"{text}\"]"), code: format!("locator('[data-test=\"{text}\"]')"), matches: 1, hits_target: true };
        let verified = Resolution::Verified { when: ResolvedWhen::BeforeAction, resolve_ms: 1.0, queued_ms: 0.0 };
        for id in ["notification-mark-read-8NnQy36xaMtB", "notification-mark-read-mq-7Xnl-74JR", "bankaccount-list-item-jwWXygo22", "transaction_item_183VHWyuQMS", "user-settings-form-step2-field",
                   // Reference flow C1: an article's slug (its title keeps its capitals) and two of the frontend's chunk names.
                   "TraceForge-reference-article-3f1f6b6a", "ArticlesList-cVoAh3NE", "EditArticle-DVv3WbXa"] {
            let mut r = Redactor::new();
            let mut a = Action { id: 1, locators: vec![loc(id)], resolution: verified.clone(), ..Default::default() };
            r.action(&mut a);
            assert_eq!((&a.locators[0], &a.resolution, r.secrets_seen()), (&loc(id), &verified, 0), "{id}");
            // The same id is kept where it stands alone, so the locator and the request agree.
            let url = format!("http://a.test/notifications/{}", id.rsplit('-').next().unwrap());
            assert_eq!(r.url(&url), url);
        }
        // Where C1 met the slug: in the answer that created the article, then in the URLs that read it.
        let mut r = Redactor::new();
        let created = r#"{"article":{"slug":"TraceForge-reference-article-3f1f6b6a","title":"TraceForge reference article"}}"#;
        assert_eq!((r.body("application/json", created).as_str(), r.url("http://a.test/api/articles/TraceForge-reference-article-3f1f6b6a/comments").as_str(), r.secrets_seen()),
                   (created, "http://a.test/api/articles/TraceForge-reference-article-3f1f6b6a/comments", 0));
        // Still secrets: a long random part behind the words (lowercase or capitalised), words that name a secret,
        // letters in random case in front, no words at all, known shapes.
        for secret in ["session-8NnQy36xaMtB8NnQy36xaMtB", "Session-8NnQy36xaMtB8NnQy36xaMtB", "prod-key-3f2a9c1e7b4d4e8a9c2f1a5b7d3e9f60", "api-key-8NnQy36xaMtB1234", "ApiKey-8NnQy36xaMtB0123abcd",
                       "auth_token_8NnQy36xaMtB1234", "AuthToken_8NnQy36xaMtB1234", "user-secret-8NnQy36xaMtB1234", "xKqWzPvR-8NnQy36xaMtB", S,
                       "8NnQy36xaMtB-W0NefbvUhE5h", "3f2a9c1e-7b4d-4e8a-9c2f-1a5b7d3e9f60", "ghp_0123456789abcdefghijABCDEFGHIJ", "sk_live_abcdefgh12345678"] {
            let mut r = Redactor::new();
            let mut a = Action { id: 1, locators: vec![loc(secret)], resolution: verified.clone(), ..Default::default() };
            r.action(&mut a);
            assert!(!serde_json::to_string(&a).unwrap().contains(secret) && matches!(a.resolution, Resolution::Unresolved { .. }), "{secret}");
            assert!(!r.text(&format!("value {secret} here")).contains(secret), "{secret}");
        }
    }
    /// KNOWN GAP, unchanged in kind: a random part under 20 characters is not recognised by its look. Behind
    /// neutral words it used to be caught by the accident of the words making it long enough; alone it never was.
    #[test] fn gap_a_short_random_value_is_not_recognised_with_or_without_neutral_words_in_front() {
        let mut r = Redactor::new();
        for t in ["8NnQy36xaMtB1234", "myapp-live-8NnQy36xaMtB1234"] { assert!(r.text(&format!("v {t} end")).contains(t), "{t}"); }
    }
    /// Setting words aside must not open a hole for random tokens that happen to begin with a run of letters and a dash.
    #[test] fn random_base64url_tokens_leak_no_more_than_the_ones_without_a_digit() {
        const B64URL: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-_";
        for (len, limit) in [(24, 2.5), (32, 0.6), (43, 0.2)] {
            let t = tokens(B64URL, len, 5000, false);
            let no_digit = t.iter().filter(|t| !t.bytes().any(|b| b.is_ascii_digit())).count();
            let rate = 100.0 * leaked(&t) as f64 / t.len() as f64;
            println!("unlabelled random base64url tokens of {len} not redacted: {rate:.2}% ({:.2}% have no digit)", 100.0 * no_digit as f64 / t.len() as f64);
            assert!(rate < limit, "{len}: {rate}");
        }
    }
    /// Deterministic pseudo-random tokens, so the measured leak rates are reproducible.
    fn tokens(alphabet: &[u8], len: usize, n: usize, uuid: bool) -> Vec<String> {
        let mut x: u64 = 0x9E3779B97F4A7C15;
        (0..n).map(|_| (0..len).map(|i| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let c = alphabet[((x >> 33) % alphabet.len() as u64) as usize] as char;
            if uuid && [8, 13, 18, 23].contains(&i) { '-' } else { c }
        }).collect()).collect()
    }
    fn leaked(ts: &[String]) -> usize {
        let mut r = Redactor::new();
        ts.iter().filter(|t| r.body("", &json!({"data": t}).to_string()).contains(t.as_str())).count()
    }
    const HEX: &[u8] = b"0123456789abcdef";
    const B62: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    #[test] fn opaque_random_hex_and_uuids_never_leak() {
        // A hex string with no letter at all, or no digit at all, is not recognisable as a token; skip those.
        let mixed = |v: Vec<String>| v.into_iter().filter(|t| t.bytes().any(|b| b.is_ascii_digit()) && t.bytes().any(|b| b.is_ascii_alphabetic())).collect::<Vec<_>>();
        assert_eq!(leaked(&tokens(HEX, 36, 2000, true)), 0, "UUIDs");
        for len in [20, 24, 32, 40, 64] {
            assert_eq!(leaked(&mixed(tokens(HEX, len, 2000, false))), 0, "hex {len}");
        }
    }
    /// KNOWN GAP, measured: a random token with no digit in it is not recognised.
    #[test] fn gap_random_token_without_a_digit_leak_rate_is_measured() {
        let rate = |len| { let t = tokens(B62, len, 5000, false); 100.0 * leaked(&t) as f64 / t.len() as f64 };
        let (r20, r24, r32) = (rate(20), rate(24), rate(32));
        println!("unlabelled random base62 tokens not redacted: 20 chars {r20:.2}%, 24 chars {r24:.2}%, 32 chars {r32:.2}%");
        // The ones that slip are exactly those that happen to contain no digit: (52/62)^length.
        assert!(r20 > 0.0 && r20 < 4.0 && r24 < 2.5 && r32 < 1.0, "{r20} {r24} {r32}");
    }
    #[test] fn opaque_value_keeps_one_placeholder_everywhere() {
        let mut r = Redactor::new();
        let a = r.url(&format!("https://a.test/orders/{S}"));
        let b = r.body("", &json!({"order": S}).to_string());
        let ph = &a[a.rfind("{{").unwrap()..];
        assert!(b.contains(ph), "{a} / {b}"); // replay stays consistent: same id in the URL and in the body
    }

    // ── Ordinary data must survive ──
    #[test] fn non_secrets_survive() {
        let mut r = Redactor::new();
        let src = r#"{"author":"Jane","created":"2026-11-14T14:33:59.811Z","id":42,"items":[1,2],"name":"Widget","note":"The quick brown fox jumps over the lazy dog","ts":1794666839811,"url":"https://cdn.example.com/static/js/main/chunk/vendors/app.js"}"#;
        assert_eq!(r.body("", src), src);
        assert_eq!(r.secrets_seen(), 0);
    }
    #[test] fn ordinary_headers_survive() {
        let mut r = Redactor::new();
        for (k, v) in [("user-agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/157.0.0.0 Safari/537.36"),
                       ("accept", "application/json, text/plain, */*"), ("content-type", "application/json; charset=utf-8"),
                       ("referer", "http://localhost:4417/page2.html"), ("date", "Sat, 14 Nov 2026 14:33:59 GMT")] {
            assert_eq!(r.header(k, v), v);
        }
    }
    #[test] fn api_paths_survive() { let mut r = Redactor::new(); let u = "http://localhost:4417/api/v2/users/1234/orders/5678/line-items?cause=add&page=2"; assert_eq!(r.url(u), u); }

    // ── Layer 3: final scrub (A25) ──
    #[test] fn finalize_removes_secret_written_before_it_was_labelled() {
        let mut r = Redactor::new();
        let note = r.text(&format!("hello {LOW}"));
        let first = r.seal(&json!({"note": note}));
        assert!(first.as_str().contains(LOW), "precondition: low-entropy, unlabelled, so it was written");
        let body = r.body("", &json!({"password": LOW}).to_string());
        let second = r.seal(&json!({"body": body}));
        let session = format!("{}\n{}\n", first.as_str(), second.as_str());
        let done = r.finalize(&session);
        assert!(!done.contains(LOW), "{done}");
        assert!(done.lines().all(|l| serde_json::from_str::<Value>(l).is_ok()));
    }

    // ── Typed records ──
    #[test] fn exchange_is_redacted_in_every_field() {
        let mut r = Redactor::new();
        let mut e = Exchange {
            request_id: "1".into(), resource_type: "Fetch".into(), method: "POST".into(), url: format!("http://a.test/api/login?api_key={S}"),
            req_headers: Headers::from([("Content-Type".into(), "application/json".into()), ("Cookie".into(), format!("sid={S}"))]),
            req_body: Some(json!({"username": "demo", "password": LOW}).to_string()), status: Some(200),
            res_headers: Headers::from([("Set-Cookie".into(), format!("sid={S}; HttpOnly")), ("X-CSRF-Token".into(), S.into())]),
            mime: "application/json".into(), res_body: Some(json!({"token": S, "user": {"name": "demo"}}).to_string()),
            body: BodyState::Captured, completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: None, issued_by: None,
        };
        r.exchange(&mut e);
        let sealed = r.seal(&Record { seq: 1, wall_ms: 1.0, event: Event::Exchange(e) });
        clean(sealed.as_str());
        assert!(!sealed.as_str().contains(LOW), "{}", sealed.as_str());
        let back: Record = serde_json::from_str(sealed.as_str()).expect("redacted record still parses as a Record");
        let Event::Exchange(e) = back.event else { panic!("not an exchange") };
        assert!(e.req_body.unwrap().contains("\"username\":\"demo\""), "non-secret data must survive");
        assert_eq!(e.res_headers["set-cookie"], "sid={{secret:1}}; HttpOnly", "one placeholder per distinct secret");
    }
    #[test] fn secret_action_never_carries_a_value() {
        let mut r = Redactor::new();
        // Hostile or buggy page: marks the field secret but sends the value anyway.
        let mut a = Action { action: ActionKind::Fill, locators: vec![], value: Some(LOW.into()), secret: true, field_name: "password".into(), url: "http://a.test/".into(), top_frame: true, id: 1, ..Default::default() };
        r.action(&mut a);
        assert_eq!(a.value, None);
    }

    // ── KNOWN GAPS. These assert that the leak HAPPENS, so the limits are proven rather than assumed. ──
    #[test] fn gap_low_entropy_secret_never_labelled() { let mut r = Redactor::new(); let o = r.body("", &json!({"comment": LOW}).to_string()); assert!(o.contains(LOW)); }
    #[test] fn gap_low_entropy_first_sighting_is_on_disk_until_finalize() {
        let mut r = Redactor::new();
        let first = r.seal(&json!({"note": LOW}));
        r.body("", &json!({"password": LOW}).to_string());
        assert!(first.as_str().contains(LOW)); // closed by finalize(); stays open if the recorder dies first
    }
    // Was a demonstrated gap until mixed hex strings were treated as random tokens; kept as a protection test.
    #[test] fn hex_encoded_copy_of_known_secret_is_caught() { let mut r = learned(); let hex: String = S.bytes().map(|b| format!("{b:02x}")).collect(); assert!(!r.text(&hex).contains(&hex)); }
    #[test] fn gap_short_secret_echoed_elsewhere() { let mut r = Redactor::new(); r.body("", r#"{"pin":"4921"}"#); assert!(r.text("your pin 4921").contains("4921")); }
    #[test] fn gap_unlabelled_token_shorter_than_20() { let mut r = Redactor::new(); assert!(r.text("code Xk9mQ2vL7pR4 end").contains("Xk9mQ2vL7pR4")); }

}
