//! Redaction spike. The only way to obtain a `Redacted` (the only type the store accepts) is `Redactor::seal`.
use base64::Engine;
use regex::{Captures, Regex};
use serde_json::Value;
use std::collections::HashMap;

/// A serialized record that has been through the redactor. Field is private: cannot be built elsewhere.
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

const MIN_TRACK: usize = 8; // shorter values are replaced in place but not hunted elsewhere (would shred normal text)

pub struct Redactor {
    ids: HashMap<String, usize>,
    known: Vec<(String, String)>, // (literal to hunt, placeholder), longest first
    key_re: Regex,
    token_res: Vec<Regex>,
    param_re: Regex,
    userinfo_re: Regex,
    multipart_re: Regex,
}

impl Redactor {
    pub fn new() -> Self {
        let r = |s: &str| Regex::new(s).unwrap();
        Redactor {
            ids: HashMap::new(),
            known: Vec::new(),
            key_re: r(r"(?i)passw|pwd|secret|token|api[-_]?key|authorization|credential|session[-_]?id|^sid$|cookie|csrf|xsrf|signature|private[-_]?key|ssn|card[-_]?num|cvv|^otp$|^pin$"),
            token_res: vec![
                r(r"eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*"),          // JWT
                r(r"(?i)\b(?:bearer|basic)\s+([A-Za-z0-9._~+/=-]{8,})"),                // auth scheme + credential
                r(r"\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{8,}"),                     // Stripe-style
                r(r"\bgh[pousr]_[A-Za-z0-9]{20,}"),                                     // GitHub
                r(r"\bAKIA[0-9A-Z]{16}\b"),                                             // AWS access key id
                r(r"\bxox[baprs]-[A-Za-z0-9-]{10,}"),                                   // Slack
            ],
            param_re: r(r#"([?&;]|^)([A-Za-z0-9_.\-\[\]%]+)=([^&#;\s"'<>]*)"#),
            userinfo_re: r(r"://([^/\s:@]+):([^/\s@]+)@"),
            multipart_re: r(r#"(?i)(name="([^"]+)"[^\r\n]*(?:\r?\n[^\r\n]+)*\r?\n\r?\n)([^\r\n]*)"#),
        }
    }

    pub fn secrets_seen(&self) -> usize {
        self.ids.len()
    }

    /// Stable placeholder per distinct value; registers the value (and encodings of it) for hunting everywhere else.
    fn ph(&mut self, value: &str) -> String {
        let n = self.ids.len() + 1;
        let id = *self.ids.entry(value.to_string()).or_insert(n);
        let ph = format!("{{{{secret:{id}}}}}");
        if value.len() >= MIN_TRACK && id == n {
            let js = serde_json::to_string(value).unwrap();
            for v in [value.to_string(), pct(value), b64(value), js[1..js.len() - 1].to_string()] {
                if !self.known.iter().any(|(k, _)| *k == v) {
                    self.known.push((v, ph.clone()));
                }
            }
            self.known.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        }
        ph
    }

    fn scrub(&self, s: &str) -> String {
        let mut out = s.to_string();
        for (v, ph) in &self.known {
            if out.contains(v.as_str()) {
                out = out.replace(v.as_str(), ph);
            }
        }
        out
    }

    /// Free text: token shapes, sensitive `name=value` pairs, URL userinfo, then every already-known secret.
    pub fn text(&mut self, s: &str) -> String {
        let mut out = s.to_string();
        for re in self.token_res.clone() {
            let found: Vec<String> = re.captures_iter(&out).map(|c| c.get(1).unwrap_or(c.get(0).unwrap()).as_str().to_string()).collect();
            for f in found {
                let ph = self.ph(&f);
                out = out.replace(&f, &ph);
            }
        }
        let (param_re, key_re, user_re) = (self.param_re.clone(), self.key_re.clone(), self.userinfo_re.clone());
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
        self.scrub(&out)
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
            Value::String(s) => *v = Value::String(self.body("", s)),
            _ => {}
        }
    }

    /// A body or any string that may itself be JSON, a form, multipart, or plain text.
    pub fn body(&mut self, mime: &str, s: &str) -> String {
        let t = s.trim_start();
        if t.starts_with('{') || t.starts_with('[') {
            if let Ok(mut v) = serde_json::from_str::<Value>(s) {
                self.json(&mut v, false);
                return self.scrub(&v.to_string());
            }
        }
        if mime.contains("multipart") || s.contains("Content-Disposition: form-data") {
            let (re, key_re) = (self.multipart_re.clone(), self.key_re.clone());
            let out = re.replace_all(s, |c: &Captures| if key_re.is_match(&c[2]) { format!("{}{}", &c[1], self.ph(&c[3])) } else { c[0].to_string() }).into_owned();
            return self.text(&out);
        }
        self.text(s)
    }

    /// Final gate before disk: hunts every known secret across the whole serialized record,
    /// which also catches a secret learned from a later field of the same record.
    pub fn seal(&mut self, v: Value) -> Redacted {
        Redacted(self.scrub(&v.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const S: &str = "S3cr3t-Value_0123456789abcdef";
    fn clean(out: &str) {
        for v in [S.to_string(), pct(S), b64(S)] {
            assert!(!out.contains(&v), "leaked: {out}");
        }
    }

    #[test] fn bearer_header() { let mut r = Redactor::new(); let o = r.header("Authorization", &format!("Bearer {S}")); clean(&o); assert!(o.starts_with("Bearer {{secret:")); }
    #[test] fn basic_header() { let mut r = Redactor::new(); clean(&r.header("authorization", &format!("Basic {}", b64(&format!("user:{S}"))))); }
    #[test] fn cookie_multi() { let mut r = Redactor::new(); let o = r.header("Cookie", &format!("theme=dark; sid={S}; x=1")); clean(&o); assert!(o.contains("sid={{secret:")); }
    #[test] fn set_cookie_multi_line() { let mut r = Redactor::new(); let o = r.header("Set-Cookie", &format!("a=1; Path=/\nsid={S}; HttpOnly; Path=/")); clean(&o); assert!(o.contains("HttpOnly")); }
    #[test] fn custom_key_header() { let mut r = Redactor::new(); clean(&r.header("X-Api-Key", S)); clean(&r.header("x-csrf-token", S)); clean(&r.header("X-Auth-Token", S)); }
    #[test] fn query_params_any_case() { let mut r = Redactor::new(); clean(&r.url(&format!("https://a.test/x?id=4&Access_Token={S}&q=1"))); clean(&r.url(&format!("https://a.test/x?apiKey={}", pct(S)))); }
    #[test] fn query_param_special_chars() { let mut r = Redactor::new(); let s = "p@ss w0rd!#long"; let o = r.url(&format!("https://a.test/?password={}&z=1", pct(s))); assert!(!o.contains(&pct(s)) && o.contains("z=1"), "{o}"); }
    #[test] fn json_nested_arrays_case() {
        let mut r = Redactor::new();
        let o = r.body("application/json", &json!({"data": [{"user": {"Password": S, "name": "x"}}, {"clientSecret": S}], "refresh_token": S}).to_string());
        clean(&o); assert!(o.contains("\"name\":\"x\""));
    }
    #[test] fn json_sensitive_object_subtree() { let mut r = Redactor::new(); clean(&r.body("", &json!({"credentials": {"a": S, "b": [S]}}).to_string())); }
    #[test] fn numeric_secret_in_place() { let mut r = Redactor::new(); let o = r.body("", r#"{"pin":4921,"otp":"118833","n":4921}"#); assert!(!o.contains("\"pin\":4921") && !o.contains("118833"), "{o}"); }
    #[test] fn jwt_unlabelled() { let mut r = Redactor::new(); let j = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ4In0.c2lnbmF0dXJlMTIz"; let o = r.body("", &json!({"data": j, "msg": format!("tok {j} ok")}).to_string()); assert!(!o.contains(j), "{o}"); }
    #[test] fn vendor_tokens_unlabelled() { let mut r = Redactor::new(); for t in ["ghp_0123456789abcdefghijABCDEFGHIJ", "sk_live_abcdefgh12345678", "AKIAIOSFODNN7EXAMPLE", "xoxb-1234567890-abcdef"] { let o = r.text(&format!("value is {t}.")); assert!(!o.contains(t), "{o}"); } }
    #[test] fn form_body() { let mut r = Redactor::new(); let o = r.body("application/x-www-form-urlencoded", &format!("user=bob&password={}&remember=1", pct(S))); clean(&o); assert!(o.contains("user=bob") && o.contains("remember=1")); }
    #[test] fn multipart_body() { let mut r = Redactor::new(); clean(&r.body("multipart/form-data; boundary=x", &format!("--x\r\nContent-Disposition: form-data; name=\"password\"\r\n\r\n{S}\r\n--x\r\nContent-Disposition: form-data; name=\"n\"\r\n\r\nbob\r\n--x--"))); }
    #[test] fn json_inside_json_string() { let mut r = Redactor::new(); clean(&r.body("", &json!({"payload": json!({"token": S}).to_string()}).to_string())); }
    #[test] fn url_userinfo() { let mut r = Redactor::new(); clean(&r.url(&format!("https://bob:{S}@a.test/x"))); }
    #[test] fn bearer_in_plain_text() { let mut r = Redactor::new(); clean(&r.text(&format!("curl -H 'Authorization: Bearer {S}' https://a.test"))); }
    #[test] fn referer_header_with_token() { let mut r = Redactor::new(); clean(&r.header("Referer", &format!("https://a.test/cb?code=1&access_token={S}"))); }

    // Value tracking: once a secret has been seen under a sensitive name, it is removed everywhere, in any encoding.
    fn learned() -> Redactor { let mut r = Redactor::new(); r.body("", &json!({"token": S}).to_string()); r }
    #[test] fn echo_in_innocuous_field() { let mut r = learned(); clean(&r.body("", &json!({"note": format!("session {S} active")}).to_string())); }
    #[test] fn echo_in_url_path() { let mut r = learned(); clean(&r.url(&format!("https://a.test/session/{S}/detail"))); }
    #[test] fn echo_url_encoded() { let mut r = learned(); let s = "p@ss w0rd!#long"; r.body("", &json!({"password": s}).to_string()); let o = r.text(&format!("x={}", pct(s))); assert!(!o.contains(&pct(s)), "{o}"); }
    #[test] fn echo_base64() { let mut r = learned(); clean(&r.body("", &json!({"debug": b64(S)}).to_string())); }
    #[test] fn echo_in_non_json_body() { let mut r = learned(); clean(&r.body("text/html", &format!("<input value=\"{S}\">"))); }
    #[test] fn secret_with_json_special_chars() {
        let s = r#"qu"ote\back/slash-secret"#; let mut r = Redactor::new();
        r.body("", &json!({"password": s}).to_string());
        let sealed = r.seal(json!({"note": format!("x {s} y")}));
        let escaped = serde_json::to_string(s).unwrap();
        assert!(!sealed.as_str().contains(&escaped[1..escaped.len() - 1]), "{}", sealed.as_str());
        assert!(serde_json::from_str::<Value>(sealed.as_str()).is_ok());
    }
    #[test] fn seal_catches_secret_learned_later_in_same_record() {
        let mut r = Redactor::new();
        let url = r.url(&format!("https://a.test/s/{S}"));          // not yet known: passes through
        let body = r.body("", &json!({"token": S}).to_string());     // now learned
        clean(r.seal(json!({"url": url, "body": body})).as_str());
    }
    #[test] fn placeholders_are_stable() { let mut r = Redactor::new(); let a = r.header("x-api-key", S); let b = r.body("", &json!({"token": S}).to_string()); assert!(b.contains(&a)); }
    #[test] fn sealed_output_is_valid_json() { let mut r = learned(); let s = r.seal(json!({"a": S, "b": [S, {"c": S}]})); assert!(serde_json::from_str::<Value>(s.as_str()).is_ok()); clean(s.as_str()); }
    #[test] fn non_secrets_survive() { let mut r = Redactor::new(); let o = r.body("", r#"{"id":42,"name":"Widget","author":"Jane","items":[1,2]}"#); assert_eq!(o, r#"{"author":"Jane","id":42,"items":[1,2],"name":"Widget"}"#); }

    // KNOWN GAPS. These assert that the leak HAPPENS, so the limits are proven rather than assumed.
    #[test] fn gap_unlabelled_opaque_secret_never_labelled() { let mut r = Redactor::new(); let o = r.body("", &json!({"data": S}).to_string()); assert!(o.contains(S)); }
    #[test] fn gap_first_sighting_unlabelled_is_written_before_it_is_learned() {
        let mut r = Redactor::new();
        let first = r.seal(json!({"note": S}));                       // written to disk here
        r.body("", &json!({"token": S}).to_string());                 // learned only now
        assert!(first.as_str().contains(S));
    }
    #[test] fn gap_transformed_secret() { let mut r = learned(); let hex: String = S.bytes().map(|b| format!("{b:02x}")).collect(); assert!(r.text(&hex).contains(&hex)); }
    #[test] fn gap_short_secret_echoed_elsewhere() { let mut r = Redactor::new(); r.body("", r#"{"pin":"4921"}"#); assert!(r.text("your pin 4921").contains("4921")); }
}
