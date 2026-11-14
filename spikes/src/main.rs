//! TraceForge validation spikes. Throwaway code: proves or disproves the architecture, nothing more.
//! Usage: tf-spikes spike1 | spike2 | spike3 | perf
mod capture;
mod cdp;
mod gen;
mod redact;

use capture::*;
use cdp::*;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const PORT: u16 = 4417;
const MS: fn(u64) -> Duration = Duration::from_millis;

struct Ctx {
    root: PathBuf,
    chrome: String,
    pw: Option<String>,
    seeds: Vec<(String, String)>,
    base: String,
    job_ok: bool,
}
impl Ctx {
    fn seed(&self, k: &str) -> String {
        self.seeds.iter().find(|(l, _)| l == k).unwrap().1.clone()
    }
}

fn http_get(path: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", PORT)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(s, "GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n").ok()?;
    let mut b = String::new();
    s.read_to_string(&mut b).ok()?;
    b.split_once("\r\n\r\n").map(|x| x.1.to_string())
}
fn hits() -> Value {
    http_get("/__hits").and_then(|b| serde_json::from_str(&b).ok()).unwrap_or(Value::Null)
}

struct Server(Child);
impl Server {
    fn start(ctx: &Ctx, static_only: bool) -> Server {
        let mut c = Command::new("node");
        c.arg(ctx.root.join("app/server.js")).arg(PORT.to_string());
        if static_only {
            c.arg("--static");
        }
        let ch = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("node not found");
        for _ in 0..100 {
            if http_get("/__hits").is_some() { break; }
            sleep(MS(50));
        }
        Server(ch)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Report {
    name: String,
    checks: Vec<Value>,
    data: Map<String, Value>,
}
impl Report {
    fn new(name: &str) -> Report {
        println!("\n===== {name} =====");
        Report { name: name.into(), checks: vec![], data: Map::new() }
    }
    fn check(&mut self, name: &str, pass: bool, detail: impl Into<String>) {
        let detail = detail.into();
        println!("[{}] {} — {}", if pass { "PASS" } else { "FAIL" }, name, detail);
        self.checks.push(json!({"check": name, "pass": pass, "detail": detail}));
    }
    fn note(&mut self, k: &str, v: Value) {
        println!("       {k}: {v}");
        self.data.insert(k.into(), v);
    }
    fn save(&self, ctx: &Ctx) {
        let failed = self.checks.iter().filter(|c| c["pass"] == false).count();
        println!("----- {}: {} checks, {} failed -----", self.name, self.checks.len(), failed);
        let out = json!({"spike": self.name, "checks": self.checks, "data": self.data});
        std::fs::write(ctx.root.join(format!("results/{}.json", self.name)), serde_json::to_string_pretty(&out).unwrap()).unwrap();
    }
}

fn ps(cmd: &str) -> String {
    let o = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", cmd]).output().expect("powershell");
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}
/// pid plus every descendant process id.
fn descendants(pid: u32) -> Vec<u32> {
    let s = ps(&format!("$all=Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId; $q=@({pid}); $r=@({pid}); while($q.Count){{ $n=@($all | Where-Object {{ $q -contains $_.ParentProcessId }} | ForEach-Object {{ $_.ProcessId }}); $r+=$n; $q=$n }}; $r -join ','"));
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}
fn alive(pids: &[u32]) -> usize {
    let list = pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
    ps(&format!("@(Get-Process -Id {list} -ErrorAction SilentlyContinue | Where-Object {{ $_.ProcessName -match 'chrome' }}).Count")).parse().unwrap_or(999)
}
fn wait_exit(c: &mut Child, max: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < max {
        if let Ok(Some(_)) = c.try_wait() { return true; }
        sleep(MS(20));
    }
    false
}
fn profile(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join("tf-spike").join(name);
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}
/// Delete a profile directory, retrying while Chromium's children release their locks. Returns ms taken.
fn remove_retry(p: &Path) -> Option<u128> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if std::fs::remove_dir_all(p).is_ok() || !p.exists() { return Some(t.elapsed().as_millis()); }
        sleep(MS(100));
    }
    None
}
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { files(&p, out) } else { out.push(p) }
    }
}
/// Every file under `dir` that contains a seeded secret, raw or URL-encoded or base64 or UTF-16.
fn scan(dir: &Path, seeds: &[(String, String)]) -> (usize, Vec<String>) {
    let mut fs = Vec::new();
    files(dir, &mut fs);
    let mut found = Vec::new();
    for f in &fs {
        let Ok(bytes) = std::fs::read(f) else { continue };
        for (label, v) in seeds {
            let utf16: Vec<u8> = v.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            for (enc, needle) in [("raw", v.as_bytes().to_vec()), ("url-encoded", redact::pct(v).into_bytes()), ("base64", redact::b64(v).into_bytes()), ("utf16", utf16)] {
                if bytes.windows(needle.len()).any(|w| w == needle.as_slice()) {
                    found.push(format!("{} in {} ({enc})", label, f.strip_prefix(dir).unwrap_or(f).display()));
                }
            }
        }
    }
    found.dedup();
    (fs.len(), found)
}

fn browser(ctx: &Ctx, name: &str, cap: bool) -> R<(Drv, PathBuf)> {
    let prof = profile(name);
    let cdp = Cdp::launch(&ctx.chrome, true, &prof).map_err(|e| CdpErr::Protocol(e.to_string()))?;
    let cap = cap.then(|| Capture::new(&ctx.root.join("out").join(name), ctx.seeds.clone()));
    Ok((Drv::new(cdp, cap)?, prof))
}
fn login(d: &mut Drv, ctx: &Ctx) -> R {
    d.type_into("#username", "demo")?;
    d.type_into("#password", &ctx.seed("password"))?;
    d.click("[data-testid=signin]")?;
    d.idle()
}
fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if s.is_empty() { 0.0 } else { s[s.len() / 2] }
}
fn p95(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if s.is_empty() { 0.0 } else { s[((s.len() as f64 * 0.95) as usize).min(s.len() - 1)] }
}
fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

// ───────────────────────── Spike 1: launch, CDP pipe, process management, crashes ─────────────────────────

fn launch_case(exe: &str, headless: bool, dir: &str) -> Result<String, String> {
    let prof = profile(dir);
    let t0 = Instant::now();
    let mut cdp = Cdp::launch(exe, headless, &prof).map_err(|e| format!("spawn failed: {e}"))?;
    let v = cdp.call("Browser.getVersion", json!({}), None).map_err(|e| format!("no CDP answer over pipe: {e:?}"))?;
    let launch = t0.elapsed().as_millis();
    let tree = descendants(cdp.child.id());
    let t1 = Instant::now();
    let _ = cdp.send("Browser.close", json!({}), None);
    if !wait_exit(&mut cdp.child, Duration::from_secs(10)) { return Err("browser did not exit within 10 s of Browser.close".into()); }
    let close = t1.elapsed().as_millis();
    sleep(MS(500));
    let left = alive(&tree);
    let rm = remove_retry(&prof).ok_or("profile directory could not be deleted within 10 s")?;
    if left > 0 { return Err(format!("{left} of {} processes still alive after close", tree.len())); }
    Ok(format!("{}; first CDP reply {launch} ms; {} processes; clean exit {close} ms; 0 left; profile deleted in {rm} ms", v["product"].as_str().unwrap_or("?"), tree.len()))
}

fn spike1(ctx: &Ctx) {
    let mut r = Report::new("spike1");
    r.check("harness is in a kill-on-close job object", ctx.job_ok, "set before any child is spawned");
    let _srv = Server::start(ctx, false);

    let mut cases = vec![("launch + pipe + clean shutdown: system Chrome, headless", ctx.chrome.clone(), true, "s1-a"),
                         ("launch + pipe + clean shutdown: system Chrome, headed", ctx.chrome.clone(), false, "s1-b"),
                         ("launch with space and non-ASCII in profile path", ctx.chrome.clone(), true, "s1 é c")];
    if let Some(p) = &ctx.pw { cases.push(("launch + pipe + clean shutdown: Playwright Chromium, headless", p.clone(), true, "s1-d")); }
    for (label, exe, headless, dir) in cases {
        match launch_case(&exe, headless, dir) { Ok(d) => r.check(label, true, d), Err(e) => r.check(label, false, e) }
    }

    // Network events over the pipe.
    let res = (|| -> R<String> {
        let (mut d, _) = browser(ctx, "s1-net", true)?;
        d.nav(&ctx.base)?;
        d.pump(MS(2500))?;
        let c = d.cap.as_ref().unwrap();
        Ok(format!("{} requests observed, {} records written", c.stats.requests, c.store.lines))
    })();
    r.check("Network events arrive over the pipe", res.is_ok(), format!("{res:?}"));

    // Browser process killed mid-recording.
    let res = (|| -> R<String> {
        let (mut d, _) = browser(ctx, "s1-kill", true)?;
        d.nav(&ctx.base)?;
        let tree = descendants(d.s.cdp.child.id());
        let _ = d.s.cdp.child.kill();
        let t = Instant::now();
        let detected = loop {
            match d.pump(MS(20)) { Err(CdpErr::Closed) => break true, _ if t.elapsed() > Duration::from_secs(5) => break false, _ => {} }
        };
        let ms = t.elapsed().as_millis();
        sleep(MS(1500));
        let left = alive(&tree);
        let (recs, bad) = gen::load(&ctx.root.join("out/s1-kill/session.ndjson"));
        if !detected || left > 0 || bad > 0 { return Err(CdpErr::Protocol(format!("detected={detected} left={left} bad_lines={bad}"))); }
        Ok(format!("pipe EOF detected in {ms} ms; {} child processes, 0 left; session file intact with {} records", tree.len(), recs.len()))
    })();
    r.check("Chromium killed mid-recording is detected and leaves a readable session", res.is_ok(), format!("{res:?}"));

    // Renderer crash: browser survives, recording is flagged, a new tab works.
    let res = (|| -> R<String> {
        let (mut d, _) = browser(ctx, "s1-crash", true)?;
        d.nav(&ctx.base)?;
        let sid = d.s.sid.clone();
        d.s.cdp.send("Page.navigate", json!({"url": "chrome://crash"}), Some(&sid))?;
        let t = Instant::now();
        while !d.cap.as_ref().unwrap().crashed && t.elapsed() < Duration::from_secs(8) { let _ = d.pump(MS(50)); }
        let ms = t.elapsed().as_millis();
        if !d.cap.as_ref().unwrap().crashed { return Err(CdpErr::Protocol("no Inspector.targetCrashed event".into())); }
        d.s.cdp.call("Browser.getVersion", json!({}), None)?;
        let t2 = d.s.cdp.call("Target.createTarget", json!({"url": ctx.base}), None)?;
        let s2 = d.s.cdp.call("Target.attachToTarget", json!({"targetId": t2["targetId"], "flatten": true}), None)?;
        let v = d.s.cdp.call("Runtime.evaluate", json!({"expression": "1+1", "returnByValue": true}), s2["sessionId"].as_str())?;
        let (recs, _) = gen::load(&ctx.root.join("out/s1-crash/session.ndjson"));
        let flagged = recs.iter().any(|x| x["what"] == "renderer_crashed");
        if v["result"]["value"] != 2 || !flagged { return Err(CdpErr::Protocol(format!("recover={} flagged={flagged}", v["result"]["value"]))); }
        Ok(format!("crash event after {ms} ms; browser still answers; new tab usable; warning record written"))
    })();
    r.check("Renderer crash is reported, flagged in the session, and recoverable", res.is_ok(), format!("{res:?}"));

    // The recorder process itself is killed: no orphan browsers, session file readable.
    let res = (|| -> Result<String, String> {
        let mut child = Command::new(std::env::current_exe().unwrap()).arg("hold").stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).map_err(|e| e.to_string())?;
        let pid: u32 = line.trim().strip_prefix("READY ").and_then(|p| p.parse().ok()).ok_or(format!("hold did not start: {line:?}"))?;
        sleep(MS(3000));
        let tree = descendants(pid);
        child.kill().map_err(|e| e.to_string())?;
        let _ = child.wait();
        sleep(MS(1500));
        let left = alive(&tree);
        let (recs, bad) = gen::load(&ctx.root.join("out/hold/session.ndjson"));
        if left > 0 || bad > 1 || recs.is_empty() { return Err(format!("left={left} records={} unparsable_lines={bad}", recs.len())); }
        Ok(format!("{} browser processes before kill, 0 after; {} records readable, {bad} torn line(s)", tree.len(), recs.len()))
    })();
    r.check("Recorder killed with TerminateProcess: no orphan Chromium, session readable", res.is_ok(), format!("{res:?}"));
    r.save(ctx);
}

fn hold(ctx: &Ctx) {
    let (mut d, _) = browser(ctx, "hold", true).expect("launch");
    d.nav(&ctx.base).expect("nav");
    println!("READY {}", d.s.cdp.child.id());
    std::io::stdout().flush().unwrap();
    loop {
        if d.pump(MS(500)).is_err() { return; }
    }
}

// ───────────────────────── Spike 2: recorder binding + redaction before disk ─────────────────────────

fn spike2(ctx: &Ctx) {
    let mut r = Report::new("spike2");
    let _srv = Server::start(ctx, false);
    let cross = format!("http://127.0.0.1:{PORT}");
    let mut oopif = false;
    let res = (|| -> R<(Drv, PathBuf)> {
        let (mut d, prof) = browser(ctx, "s2", true)?;
        d.nav(&ctx.base)?;
        login(&mut d, ctx)?;
        d.click("[data-testid=load]")?; d.idle()?;
        d.mark()?; d.click("#to2")?; d.wait_fresh()?;                                   // link navigation
        d.click("[data-testid=echo]")?; d.idle()?;
        d.eval("document.querySelector('#same').contentDocument.querySelector('button').click()")?; d.idle()?;
        let v = d.eval("(()=>{const r=document.querySelector('#cross').getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()")?;
        d.click_at(v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0))?; d.idle()?; // cross-origin iframe
        let t = d.s.cdp.call("Target.getTargets", json!({}), None)?;
        oopif = t["targetInfos"].as_array().map(|a| a.iter().any(|x| x["type"] == "iframe" && x["url"].as_str().unwrap_or("").contains("127.0.0.1"))).unwrap_or(false);
        d.mark()?; d.s.call("Page.reload", json!({}))?; d.wait_fresh()?;                // reload
        d.click("[data-testid=echo]")?; d.idle()?;
        d.mark()?; d.eval("history.back()")?; d.wait_fresh()?;                          // history back
        d.click("[data-testid=load]")?; d.idle()?;
        d.flush()?;
        Ok((d, prof))
    })();
    let (mut d, prof) = match res { Ok(x) => x, Err(e) => { r.check("scripted flow ran", false, format!("{e:?}")); return r.save(ctx); } };
    let cap = d.cap.take().unwrap();

    // Binding delivery.
    let got: Vec<String> = cap.raw_actions.iter().map(|a| {
        let l = &a["locators"][0];
        format!("{}:{}@{}", a["type"].as_str().unwrap_or(""), l["value"].as_str().or(l["name"].as_str()).unwrap_or("?"), a["url"].as_str().unwrap_or(""))
    }).collect();
    let b = &ctx.base;
    let expected = [
        (format!("fill:Username@{b}/"), "typing, top document"), (format!("fill:Password@{b}/"), "password field"),
        (format!("click:signin@{b}/"), "click"), (format!("click:load@{b}/"), "click"),
        (format!("click:Go to page 2@{b}/"), "link click that navigates"), (format!("click:echo@{b}/page2.html"), "after navigation"),
        (format!("click:framebtn@{b}/frame.html"), "same-origin iframe"), (format!("click:framebtn@{cross}/frame.html"), "CROSS-ORIGIN iframe"),
        (format!("click:echo@{b}/page2.html"), "after reload"), (format!("click:load@{b}/"), "after history.back"),
    ];
    let mut pos = 0;
    for (want, what) in &expected {
        let found = got[pos.min(got.len())..].iter().position(|g| g == want);
        if let Some(i) = found { pos += i + 1; }
        if what.starts_with("CROSS") {
            // Known limit of a single page session: a cross-origin frame is a separate target. It must at least be detectable.
            r.note("cross_origin_iframe_action_delivered", json!(found.is_some()));
            r.check("cross-origin iframe is detectable so the recording can be flagged", oopif, format!("action delivered: {}; separate iframe target visible: {oopif}", found.is_some()));
            continue;
        }
        r.check(&format!("action delivered: {what}"), found.is_some(), want.clone());
    }
    r.note("actions_received_in_order", json!(got));

    // The password must never leave the page, even before redaction.
    let pw = ctx.seed("password");
    let raw = serde_json::to_string(&cap.raw_actions).unwrap();
    let pw_action = cap.raw_actions.iter().find(|a| a["name"] == "password");
    r.check("recorder never sends the typed password", !raw.contains(&pw) && pw_action.map(|a| a["secret"] == true && a["value"].is_null()).unwrap_or(false),
        "raw binding payloads contain no password; fill is marked secret with a null value");

    // Proof the test is meaningful: the raw CDP stream did contain every seeded secret.
    let missing: Vec<&String> = ctx.seeds.iter().map(|s| &s.0).filter(|l| !cap.raw_sightings.contains_key(*l)).collect();
    r.check("raw CDP stream contained every seeded secret (test is not vacuous)", missing.is_empty(), format!("sightings per secret: {:?}", cap.raw_sightings));

    // Disk scan of everything TraceForge wrote.
    let dir = ctx.root.join("out/s2");
    let (n, found) = scan(&dir, &ctx.seeds);
    r.check("0 seeded secrets in persisted session data (raw, URL-encoded, base64, UTF-16)", found.is_empty(), format!("{n} file(s), {} records scanned; hits: {found:?}", cap.store.lines));
    let (recs, bad) = gen::load(&dir.join("session.ndjson"));
    let text = std::fs::read_to_string(dir.join("session.ndjson")).unwrap_or_default();
    r.check("every persisted record is valid JSON after redaction", bad == 0 && recs.len() == cap.store.lines, format!("{} records", recs.len()));
    r.note("distinct_secret_values_replaced", json!(cap.red.secrets_seen()));
    r.note("placeholder_occurrences_on_disk", json!(text.matches("{{secret:").count()));
    let login = recs.iter().find(|x| x["url"].as_str().unwrap_or("").contains("/api/login"));
    r.note("sample_redacted_login_exchange", login.cloned().unwrap_or(Value::Null));

    // What Chromium itself wrote. Not our write path, but it is on the user's disk.
    let _ = d.s.cdp.send("Browser.close", json!({}), None);
    wait_exit(&mut d.s.cdp.child, Duration::from_secs(10));
    sleep(MS(500));
    let (pn, pfound) = scan(&prof, &ctx.seeds);
    r.note("chromium_profile_scan", json!({"files": pn, "secrets_found": pfound}));
    let rm = remove_retry(&prof);
    r.check("Chromium profile (which holds real cookies/storage) is deleted at session end", rm.is_some() && !prof.exists(), format!("deleted in {rm:?} ms; before deletion it held {} seeded-secret hit(s)", pfound.len()));
    r.save(ctx);
}

// ───────────────────────── Spike 3: body capture, attribution, offline deterministic replay ─────────────────────────

fn run_pw(ctx: &Ctx, args: &[&str], env: &[(&str, &str)]) -> Value {
    let t = Instant::now();
    let mut c = Command::new("cmd");
    c.args(["/c", "npx", "playwright", "test", "--reporter=json"]).args(args).current_dir(ctx.root.join("replay")).env("TF_BASE", &ctx.base);
    for (k, v) in env { c.env(k, v); }
    let o = c.output().expect("npx");
    let wall = t.elapsed().as_millis() as u64;
    let out = String::from_utf8_lossy(&o.stdout);
    let j: Value = out.find('{').and_then(|i| serde_json::from_str(&out[i..]).ok()).unwrap_or(Value::Null);
    fn walk(v: &Value, d: &mut Vec<f64>, errs: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if m.contains_key("workerIndex") && m.contains_key("duration") {
                    d.push(m["duration"].as_f64().unwrap_or(0.0));
                    if let Some(e) = m.get("error").and_then(|e| e["message"].as_str()) { errs.push(e.chars().take(300).collect()); }
                }
                m.values().for_each(|x| walk(x, d, errs));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, d, errs)),
            _ => {}
        }
    }
    let (mut d, mut errs) = (Vec::new(), Vec::new());
    walk(&j, &mut d, &mut errs);
    errs.dedup();
    json!({"passed": j["stats"]["expected"], "failed": j["stats"]["unexpected"], "flaky": j["stats"]["flaky"], "runs": d.len(),
           "test_ms_median": r1(median(&d)), "test_ms_p95": r1(p95(&d)), "wall_ms": wall, "first_error": errs.first(),
           "stderr": if j.is_null() { String::from_utf8_lossy(&o.stderr).chars().take(500).collect::<String>() } else { String::new() }})
}

fn spike3(ctx: &Ctx) {
    let mut r = Report::new(if fetch_mode() { "spike3" } else { "spike3-network-mode" });

    // A. Response-body capture under stress: bursts, redirects, 204, 3 MB, binary, navigation and reload mid-flight.
    {
        let _srv = Server::start(ctx, false);
        let res = (|| -> R<Drv> {
            let (mut d, _) = browser(ctx, "s3a", true)?;
            d.nav(&ctx.base)?;
            login(&mut d, ctx)?;
            for _ in 0..3 {
                d.click("[data-testid=burst]")?; d.idle()?;
                d.click("[data-testid=misc]")?; d.idle()?;
                d.mark()?; d.click("[data-testid=burstnav]")?; d.wait_fresh()?;   // 20 requests racing a navigation
                d.click("[data-testid=echo]")?; d.idle()?;
                d.mark()?; d.click("#back")?; d.wait_fresh()?;
                d.click("[data-testid=burst]")?; d.mark()?; d.s.call("Page.reload", json!({}))?; d.wait_fresh()?; // reload mid-burst
            }
            d.flush()?;
            Ok(d)
        })();
        match res {
            Err(e) => r.check("A. body-capture scenario ran", false, format!("{e:?}")),
            Ok(d) => {
                let c = d.cap.as_ref().unwrap();
                let (recs, _) = gen::load(&c.store.path);
                let api = recs.iter().filter(|x| x["kind"] == "exchange" && x["url"].as_str().unwrap_or("").contains("/api/")).count();
                let server = hits()["apiHits"].as_u64().unwrap_or(0) as usize;
                let unavailable = *c.stats.body.get("unavailable").unwrap_or(&0);
                let rate = 100.0 * (c.stats.api_finished - unavailable) as f64 / c.stats.api_finished.max(1) as f64;
                r.check("A. every API request the server received was captured", api >= server && server >= 200, format!("server received {server}; captured {api} (the surplus are requests cancelled by navigation before reaching the server)"));
                r.check("A. response body retrieved or deliberately skipped for >= 98% of completed API responses", rate >= 98.0,
                    format!("{:.2}% of {} responses; states {:?}; {} cancelled before any response; {} redirect hops", rate, c.stats.api_finished, c.stats.body, c.stats.failed, c.stats.redirects));
                let notes = |n: &str| recs.iter().filter(|x| x["note"].as_str().unwrap_or("").starts_with(n)).count();
                r.note("finalised_without_loadingFinished", json!({"body_not_read_by_page": notes("no loadingFinished"), "cut_off_by_navigation_with_response": notes("finalised at navigation"), "cut_off_by_navigation_no_response": notes("no response")}));
                r.note("body_errors", json!(c.stats.body_errors.iter().take(5).collect::<Vec<_>>()));
            }
        }
    }

    // B. Attribution of requests to actions, including a deliberately hard case (delayed request, polling).
    {
        let _srv = Server::start(ctx, false);
        let res = (|| -> R<PathBuf> {
            let (mut d, _) = browser(ctx, "s3b", true)?;
            d.nav(&ctx.base)?;
            login(&mut d, ctx)?;
            d.click("[data-testid=slow]")?; d.pump(MS(200))?;       // fires its request 1.2 s later...
            d.click("[data-testid=load]")?; d.idle()?; d.pump(MS(1800))?; // ...after the user has clicked something else
            d.type_into("#item", "Widget")?; d.click("[data-testid=add]")?; d.idle()?;
            d.click("[data-testid=burst]")?; d.idle()?;
            d.pump(MS(3000))?;
            d.flush()?;
            Ok(d.cap.as_ref().unwrap().store.path.clone())
        })();
        match res {
            Err(e) => r.check("B. attribution scenario ran", false, format!("{e:?}")),
            Ok(path) => {
                let (mut recs, _) = gen::load(&path);
                let a = gen::attribute(&mut recs);
                let (n, ok) = (a["labelled_requests"].as_u64().unwrap_or(0), a["correct"].as_u64().unwrap_or(0));
                r.check("B. time-window attribution >= 90% on labelled requests", n > 0 && ok * 100 >= n * 90, format!("{ok}/{n} correct; classes {}", a["counts"]));
                r.note("misattributed", a["wrong"].clone());
            }
        }
    }

    // C. Record a flow, generate test + fixtures from the on-disk session, replay with the API switched off.
    let recorded = {
        let _srv = Server::start(ctx, false);
        (|| -> R<(PathBuf, u128)> {
            let (mut d, _) = browser(ctx, "s3c", true)?;
            let t = Instant::now();
            d.nav(&ctx.base)?;
            d.type_into("#username", "demo")?;
            d.type_into("#password", &ctx.seed("password"))?;
            d.click("[data-testid=signin]")?; d.snapshot()?;
            d.click("[data-testid=load]")?; d.snapshot()?;
            d.type_into("#item", "Widget")?;
            d.click("[data-testid=add]")?; d.snapshot()?;
            d.mark()?; d.click("#to2")?; d.wait_fresh()?; d.snapshot()?;
            d.click("[data-testid=echo]")?; d.snapshot()?;
            d.flush()?;
            Ok((d.cap.as_ref().unwrap().store.path.clone(), t.elapsed().as_millis()))
        })()
    };
    let replay = ctx.root.join("replay");
    match recorded {
        Err(e) => r.check("C. golden flow recorded", false, format!("{e:?}")),
        Ok((path, rec_ms)) => {
            let (mut recs, _) = gen::load(&path);
            gen::attribute(&mut recs);
            match gen::generate(&recs, &replay) {
                Err(e) => r.check("C. test and fixtures generated", false, e),
                Ok(sum) => {
                    r.check("C. test and fixtures generated from the redacted on-disk session", true, format!("{sum}; recording took {rec_ms} ms"));
                    let gen_files = profile("s3c-generated");
                    for f in ["flow.spec.ts", "flow.fixtures.json"] { let _ = std::fs::copy(replay.join(f), gen_files.join(f)); }
                    let (_, found) = scan(&gen_files, &ctx.seeds);
                    r.check("C. generated test and fixtures contain 0 seeded secrets", found.is_empty(), format!("hits: {found:?}"));

                    let _static = Server::start(ctx, true); // frontend only; every /api/* call would be counted and get a 503
                    let par = run_pw(ctx, &["--repeat-each=10"], &[]);
                    r.check("C. offline replay, 10 runs in parallel: all pass", par["passed"] == 10 && par["failed"] == 0 && par["flaky"] == 0, par.to_string());
                    let ser = run_pw(ctx, &["--repeat-each=10", "--workers=1"], &[]);
                    r.check("C. offline replay, 10 runs serial: all pass", ser["passed"] == 10 && ser["failed"] == 0 && ser["flaky"] == 0, ser.to_string());
                    let api_hits = hits()["apiHits"].as_u64();
                    r.check("C. backend received 0 API calls during 20 replays", api_hits == Some(0), format!("apiHits = {api_hits:?}"));
                    let neg = run_pw(ctx, &["--repeat-each=1"], &[("TF_NO_CLOCK", "1")]);
                    r.check("C. negative control: without the frozen clock the same test fails", neg["failed"] == 1, neg.to_string());
                    r.note("replay_vs_recording", json!({"recording_ms": rec_ms as u64, "replay_test_ms_median": ser["test_ms_median"]}));
                }
            }
        }
    }

    // Fixture generation must fail loudly, not emit a broken test.
    let empty = gen::generate(&[json!({"kind": "nav", "url": "/"})], &profile("s3-empty"));
    r.check("fixture generation refuses an unusable recording with a reason", empty.is_err(), format!("{empty:?}"));
    r.save(ctx);
}

// ───────────────────────── Performance ─────────────────────────

fn measure(d: &mut Drv, base: &str, n: usize) -> R<(Vec<f64>, Vec<f64>)> {
    let (mut loads, mut bursts) = (Vec::new(), Vec::new());
    for i in 0..n + 3 {
        d.nav(base)?;
        let load = d.eval("(()=>{const n=performance.getEntriesByType('navigation')[0];return n.loadEventEnd-n.startTime})()")?.as_f64().unwrap_or(0.0);
        d.eval("document.querySelector('[data-testid=burst]').click()")?;
        let burst = loop {
            d.pump(MS(5))?;
            if let Some(v) = d.eval("window.__burstMs ?? null")?.as_f64() { break v; }
        };
        if i >= 3 { loads.push(load); bursts.push(burst); } // first 3 are warm-up
    }
    Ok((loads, bursts))
}
const CLICKS: &str = "(()=>{const b=document.querySelector('[data-testid=noop]');const t=performance.now();for(let i=0;i<2000;i++)b.click();return performance.now()-t})()";

fn perf(ctx: &Ctx) {
    let mut r = Report::new(if fetch_mode() { "perf" } else { "perf-network-mode" });
    let _srv = Server::start(ctx, false);
    let res = (|| -> R {
        // Alternate baseline / capture twice so drift does not favour either.
        let (mut bl, mut bb, mut cl, mut cb, mut bc, mut cc) = (vec![], vec![], vec![], vec![], vec![], vec![]);
        for round in 0..2 {
            let (mut d, _) = browser(ctx, &format!("perf-base{round}"), false)?;
            let (l, b) = measure(&mut d, &ctx.base, 15)?;
            bl.extend(l); bb.extend(b);
            bc.push(d.eval(CLICKS)?.as_f64().unwrap_or(0.0) / 2000.0);
            drop(d);
            let (mut d, _) = browser(ctx, &format!("perf-cap{round}"), true)?;
            let (l, b) = measure(&mut d, &ctx.base, 15)?;
            cl.extend(l); cb.extend(b);
            cc.push(d.eval(CLICKS)?.as_f64().unwrap_or(0.0) / 2000.0);
            d.idle()?;
        }
        let pct = |a: f64, b: f64| r1(100.0 * (b - a) / a);
        r.note("page_load_ms", json!({"runs_each": bl.len(), "baseline_median": r1(median(&bl)), "capture_median": r1(median(&cl)), "baseline_p95": r1(p95(&bl)), "capture_p95": r1(p95(&cl)), "median_overhead_pct": pct(median(&bl), median(&cl))}));
        r.note("burst_40_requests_2.2MB_ms", json!({"baseline_median": r1(median(&bb)), "capture_median": r1(median(&cb)), "baseline_p95": r1(p95(&bb)), "capture_p95": r1(p95(&cb)), "median_overhead_pct": pct(median(&bb), median(&cb))}));
        let per = median(&cc) - median(&bc);
        r.note("recorder_cost_per_click_ms", json!({"baseline": (median(&bc) * 1000.0).round() / 1000.0, "with_recorder": (median(&cc) * 1000.0).round() / 1000.0, "added": (per * 1000.0).round() / 1000.0}));
        r.check("recorder adds < 2 ms per action", per < 2.0, format!("{per:.3} ms added per click (2000 clicks x 2 rounds)"));

        // Soak: 5,000 API requests of ~2 KB through the full pipeline.
        let (mut d, _) = browser(ctx, "soak", true)?;
        d.nav(&ctx.base)?;
        d.eval("window.__burstSize=2000")?;
        let before = hits()["blobHits"].as_u64().unwrap_or(0);
        let t = Instant::now();
        for _ in 0..125 {
            d.eval("document.querySelector('[data-testid=burst]').click()")?;
            loop {
                d.pump(MS(5))?;
                if d.eval("window.__burstMs ?? null")?.as_f64().is_some() { break; }
            }
        }
        d.idle()?;
        let secs = t.elapsed().as_secs_f64();
        let sent = hits()["blobHits"].as_u64().unwrap_or(0) - before;
        let c = d.cap.as_ref().unwrap();
        let (recs, bad) = gen::load(&c.store.path);
        let got = recs.iter().filter(|x| x["url"].as_str().unwrap_or("").contains("/api/blob") && x["body_state"] == "ok").count() as u64;
        let (cur, peak) = memory();
        let size = std::fs::metadata(&c.store.path).map(|m| m.len()).unwrap_or(0);
        r.check("soak: no exchange lost, all bodies stored", got == sent && sent == 5000 && bad == 0, format!("server sent {sent}, stored with body {got}, unparsable lines {bad}"));
        r.note("soak", json!({"requests": sent, "seconds": r1(secs), "requests_per_second": r1(sent as f64 / secs), "recorder_working_set_mb": r1(cur as f64 / 1048576.0), "recorder_peak_working_set_mb": r1(peak as f64 / 1048576.0), "session_file_mb": r1(size as f64 / 1048576.0)}));
        r.check("recorder process stays under 250 MB", peak < 250 * 1048576, format!("peak working set {:.1} MB", peak as f64 / 1048576.0));
        Ok(())
    })();
    if let Err(e) = res { r.check("performance run completed", false, format!("{e:?}")); }
    r.save(ctx);
}

fn main() {
    let job_ok = kill_tree_on_exit();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seeds: Map<String, Value> = serde_json::from_str(&std::fs::read_to_string(root.join("app/seeds.json")).unwrap()).unwrap();
    let pw = std::env::var("LOCALAPPDATA").ok().and_then(|l| {
        let mut f = Vec::new();
        files(&Path::new(&l).join("ms-playwright"), &mut f);
        f.into_iter().find(|p| p.ends_with("chrome.exe") && p.to_string_lossy().contains("chromium-")).map(|p| p.to_string_lossy().into_owned())
    });
    let ctx = Ctx {
        chrome: std::env::var("TF_CHROME").unwrap_or(r"C:\Program Files\Google\Chrome\Application\chrome.exe".into()),
        pw, base: format!("http://localhost:{PORT}"), job_ok,
        seeds: seeds.into_iter().map(|(k, v)| (k, v.as_str().unwrap().to_string())).collect(),
        root,
    };
    for d in ["out", "results"] { std::fs::create_dir_all(ctx.root.join(d)).unwrap(); }
    match std::env::args().nth(1).as_deref() {
        Some("spike1") => spike1(&ctx),
        Some("spike2") => spike2(&ctx),
        Some("spike3") => spike3(&ctx),
        Some("perf") => perf(&ctx),
        Some("hold") => hold(&ctx),
        _ => eprintln!("usage: tf-spikes spike1|spike2|spike3|perf"),
    }
}
