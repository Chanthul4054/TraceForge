//! Helpers for integration tests (feature `testkit`). Not part of the product.
use crate::cdp::{Cdp, CdpError, DEFAULT_TIMEOUT};
use base64::Engine;
use serde_json::{json, Value};
use std::future::Future;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

#[link(name = "ntdll")]
extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

fn with_process(pid: u32, f: unsafe extern "system" fn(HANDLE) -> i32) {
    unsafe {
        let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        assert!(!h.is_null(), "cannot open process {pid}");
        f(h);
        CloseHandle(h);
    }
}
/// Freeze a process: it stays alive but does nothing. Simulates a hung browser.
pub fn suspend(pid: u32) {
    with_process(pid, NtSuspendProcess)
}
pub fn resume(pid: u32) {
    with_process(pid, NtResumeProcess)
}

/// (current, peak) working set of this process in MB.
pub fn memory_mb() -> (f64, f64) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        (m.WorkingSetSize as f64 / 1048576.0, m.PeakWorkingSetSize as f64 / 1048576.0)
    }
}

pub fn pid_alive(pid: u32) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&format!(" {pid} "))
}

/// Put this test process in a kill-on-close job, the CLI's own mechanism, once: whatever ends the process, the
/// Chrome and Node processes it starts afterwards end with it. Called by `temp_root` and `Server`, which every test
/// that starts Chrome or Node goes through first; a process started before the first call is not covered.
pub fn own_children() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| crate::browser::kill_children_on_exit().expect("could not put the test process in a kill-on-close job"));
}

pub fn temp_root(name: &str) -> PathBuf {
    own_children();
    let p = std::env::temp_dir().join("tf-tests").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spikes/app")
}

/// The seeded secrets the test app emits: (label, value).
pub fn seeds() -> Vec<(String, String)> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(app_dir().join("seeds.json")).unwrap()).unwrap();
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect()
}

/// The test app (spikes/app/server.js). Killed on drop.
pub struct Server {
    child: Child,
    pub port: u16,
}
impl Server {
    pub fn start(port: u16) -> Server {
        Self::spawn(port, false)
    }
    /// Frontend only: every /api/* call is counted and answered 503.
    pub fn start_static(port: u16) -> Server {
        Self::spawn(port, true)
    }
    /// Another frontend directory in place of the test app's own pages; the API is the same.
    pub fn start_in(port: u16, static_only: bool, public: &std::path::Path) -> Server {
        Self::spawn_in(port, static_only, Some(public))
    }
    fn spawn(port: u16, static_only: bool) -> Server {
        Self::spawn_in(port, static_only, None)
    }
    fn spawn_in(port: u16, static_only: bool, public: Option<&std::path::Path>) -> Server {
        own_children();
        let mut c = Command::new("node");
        c.arg(app_dir().join("server.js")).arg(port.to_string());
        if let Some(p) = public {
            c.env("TF_PUBLIC", p);
        }
        if static_only {
            c.arg("--static");
        }
        let child = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("node not found");
        let s = Server { child, port };
        for _ in 0..100 {
            if s.get("/__hits").is_some() {
                return s;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("test server did not start on port {port}");
    }
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn get(&self, path: &str) -> Option<String> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
        write!(s, "GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n").ok()?;
        let mut b = String::new();
        s.read_to_string(&mut b).ok()?;
        b.split_once("\r\n\r\n").map(|x| x.1.to_string())
    }
    /// The most recent /api/* request the server received: method, path, who sent it.
    pub fn last_api(&self) -> String {
        self.get("/__hits").and_then(|b| serde_json::from_str::<Value>(&b).ok()).and_then(|v| v["lastApi"].as_str().map(String::from)).unwrap_or_default()
    }
    /// Number of /api/* requests the server has received.
    pub fn api_hits(&self) -> u64 {
        self.get("/__hits").and_then(|b| serde_json::from_str::<Value>(&b).ok()).and_then(|v| v["apiHits"].as_u64()).unwrap_or(0)
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ───── Deadlines (docs/proposals/page-liveness-detection.md, section 9) ─────
//
// Every helper below runs within a budget of time, not only a number of tries. A helper called by another helper,
// or inside a drive, gets what its parent has left: the earlier of its own budget and its parent's deadline, never a
// fresh budget. Each CDP call is cut to what is left. The scope that owns the deadline that passed fails the test
// with a snapshot of the browser's state, collected within `SNAPSHOT_BUDGET`.

/// Budget of one helper call (`eval`, `wait_for`, `settle` and those built on them). An experimental starting value,
/// not a validated one. Independent of the recorder's own liveness constants, which nothing here references.
pub const HELPER_BUDGET: Duration = Duration::from_secs(30);
/// Budget of a whole reference-application drive (`Page::drive`). Experimental starting value, like `HELPER_BUDGET`.
pub const DRIVE_BUDGET: Duration = Duration::from_secs(120);
/// The snapshot taken when a deadline passes is cut off after this long.
pub const SNAPSHOT_BUDGET: Duration = Duration::from_secs(10);
/// Timeout of each CDP command of the snapshot.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

struct Frame {
    helper: &'static str,
    what: String,
    budget: Duration,
    started: Instant,
    inherited: bool,
}

/// One chain of nested helpers, shared down the chain: whichever scope's deadline passes can say where the chain was.
#[derive(Default)]
struct Chain {
    frames: Vec<Frame>,
    last_error: Option<String>,
    page_answered: Option<Instant>,
    recorder_answered: Option<Instant>,
}

#[derive(Clone)]
struct Scope {
    at: Instant,
    depth: usize,
    chain: Arc<Mutex<Chain>>,
}

tokio::task_local! {
    static SCOPE: Scope;
}

/// What is left of the innermost deadline; `None` outside every deadline.
pub fn time_left() -> Option<Duration> {
    SCOPE.try_with(|s| s.at.saturating_duration_since(Instant::now())).ok()
}

fn note(f: impl FnOnce(&mut Chain)) {
    let _ = SCOPE.try_with(|s| f(&mut s.chain.lock().unwrap()));
}

fn shorten(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// What a deadline message may say about `s`: the test app's seeded secrets masked in every form the tests look for,
/// then shortened.
fn mask(s: &str) -> String {
    let mut s = s.to_string();
    let seeds: Value = std::fs::read_to_string(app_dir().join("seeds.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    for seed in seeds.as_object().into_iter().flatten().filter_map(|(_, v)| v.as_str()) {
        let pct: String = seed.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        for form in [seed.to_string(), pct, base64::engine::general_purpose::STANDARD.encode(seed)] {
            s = s.replace(&form, "[seeded secret]");
        }
    }
    shorten(&s, 120)
}

/// A CDP error as a deadline message may print it: Chrome's own error text only, never page content.
fn safe_error(e: &CdpError) -> String {
    match e {
        CdpError::Closed => "connection closed".into(),
        CdpError::Timeout { .. } => "timed out".into(),
        CdpError::Protocol { message, .. } => format!("error: {}", shorten(&mask(message), 80)),
    }
}

fn secs(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

/// (type, pid, CPU seconds) of every Chrome process, from the browser process.
async fn cpu(cdp: &Cdp) -> Result<Vec<(String, u64, f64)>, String> {
    let v = cdp.call_with("SystemInfo.getProcessInfo", json!({}), None, PROBE_TIMEOUT).await.map_err(|e| safe_error(&e))?;
    Ok(v["processInfo"].as_array().into_iter().flatten().map(|p| (p["type"].as_str().unwrap_or("?").to_string(), p["id"].as_u64().unwrap_or(0), p["cpuTime"].as_f64().unwrap_or(0.0))).collect())
}

/// Drives one page the way a user would, through CDP.
#[derive(Clone)]
pub struct Page {
    pub cdp: Cdp,
    pub session: String,
}
impl Page {
    /// One CDP command on the page, its timeout cut to what is left of the current deadline.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        let left = time_left();
        let timeout = left.map_or(DEFAULT_TIMEOUT, |left| left.min(DEFAULT_TIMEOUT));
        // Past or at the deadline, returning an error would let a caller's unwrap fail first, without the snapshot:
        // wait instead for the scope that owns the deadline, whose timer fires now.
        if timeout.is_zero() {
            return std::future::pending().await;
        }
        let r = self.cdp.call_with(method, params, Some(&self.session), timeout).await;
        if left.is_some_and(|l| l < DEFAULT_TIMEOUT) && matches!(r, Err(CdpError::Timeout { .. })) {
            note(|c| c.last_error = Some(format!("{method} still waiting for its reply when the deadline passed")));
            return std::future::pending().await;
        }
        match &r {
            // Only a script that ran shows the page executing: some page commands are answered by the browser process.
            Ok(_) if method == "Runtime.evaluate" => note(|c| c.page_answered = Some(Instant::now())),
            Ok(_) => {}
            Err(e) => note(|c| c.last_error = Some(format!("{method} {}", safe_error(e)))),
        }
        r
    }

    /// Run `work` within `budget`, and never past the deadline of the helper or drive it runs in. Past the deadline
    /// the test fails, with a snapshot. `what` says what is being waited for; it is masked and shortened when printed.
    pub async fn bounded<T>(&self, helper: &'static str, what: &str, budget: Duration, work: impl Future<Output = T>) -> T {
        let started = Instant::now();
        let outer = SCOPE.try_with(|s| s.clone()).ok();
        let own = started + budget;
        let (at, depth, chain, inherited) = match outer {
            Some(o) if o.at <= own => (o.at, o.depth, o.chain, true),
            Some(o) => (own, o.depth, o.chain, false),
            None => (own, 0, Arc::default(), false),
        };
        {
            let mut c = chain.lock().unwrap();
            c.frames.truncate(depth); // frames of a sibling that was cancelled
            c.frames.push(Frame { helper, what: what.to_string(), budget, started, inherited });
        }
        let scoped = SCOPE.scope(Scope { at, depth: depth + 1, chain: chain.clone() }, work);
        // Only the owner of a deadline holds a timer: when it passes, the outermost scope with that deadline reports.
        let done = if inherited { Ok(scoped.await) } else { tokio::time::timeout_at(at, scoped).await };
        match done {
            Ok(v) => {
                chain.lock().unwrap().frames.truncate(depth);
                let took = started.elapsed();
                if took > budget / 5 {
                    eprintln!("testkit: {helper} took {} of its {} budget: {}", secs(took), secs(budget), mask(what));
                }
                v
            }
            Err(_) => self.expired(&chain, depth).await,
        }
    }

    /// A whole drive, such as a reference-application workflow, within `DRIVE_BUDGET`: every helper in it shares
    /// this deadline. `TF_DRIVE_BUDGET_MS` can shorten the budget, to test the deadline itself; it never lengthens it.
    pub async fn drive<T>(&self, what: &str, work: impl Future<Output = T>) -> T {
        let budget = std::env::var("TF_DRIVE_BUDGET_MS").ok().and_then(|v| v.parse().ok()).map_or(DRIVE_BUDGET, |ms| DRIVE_BUDGET.min(Duration::from_millis(ms)));
        self.bounded("drive", what, budget, work).await
    }

    /// The deadline of `chain.frames[owner]` passed: fail the test with what is known and a bounded snapshot.
    async fn expired(&self, chain: &Mutex<Chain>, owner: usize) -> ! {
        let at = Instant::now();
        let snapshot = match tokio::time::timeout(SNAPSHOT_BUDGET, self.snapshot()).await {
            Ok(s) => format!("  snapshot ({}):\n{s}", secs(at.elapsed())),
            Err(_) => format!("  snapshot: not finished within {} and cut off\n", secs(SNAPSHOT_BUDGET)),
        };
        let message = {
            let c = chain.lock().unwrap();
            let o = &c.frames[owner];
            let head = match o.helper {
                "drive" => format!("the overall drive deadline expired after {} (budget {}): {}", secs(at - o.started), secs(o.budget), mask(&o.what)),
                h => format!("the deadline of {h} expired after {} (budget {}), waiting for: {}", secs(at - o.started), secs(o.budget), mask(&o.what)),
            };
            let path: Vec<String> = c.frames[owner..].iter().map(|f| format!("{} ({} budget{}, started {} before): {}", f.helper, secs(f.budget), if f.inherited { ", deadline inherited" } else { "" }, secs(at - f.started), mask(&f.what))).collect();
            let ago = |i: Option<Instant>| i.map_or("not during this chain".to_string(), |i| format!("{} before", secs(at - i)));
            format!(
                "testkit: {head}\n  chain: {}\n  last error: {}\n  the page last ran a script for the test: {}; the recorder's world last answered: {}\n  not visible to the test harness: messages the recorder sent, dialogs (the capture task consumes Chrome's events)\n{snapshot}",
                path.join("\n       > "),
                c.last_error.as_deref().unwrap_or("none"),
                ago(c.page_answered),
                ago(c.recorder_answered),
            )
        };
        panic!("{message}");
    }

    /// The browser's state in a few lines, each CDP command bounded: never page content.
    async fn snapshot(&self) -> String {
        let probe = |label: &'static str, method: &'static str, params: Value, page: bool| {
            let (cdp, session) = (self.cdp.clone(), self.session.clone());
            async move {
                let t = Instant::now();
                match cdp.call_with(method, params, page.then_some(session.as_str()), PROBE_TIMEOUT).await {
                    Ok(_) => format!("    {label}: answered in {} ms\n", t.elapsed().as_millis()),
                    Err(e) => format!("    {label}: {} after {} ms\n", safe_error(&e), t.elapsed().as_millis()),
                }
            }
        };
        let waiting = self.cdp.pending();
        let (version, script, window) = tokio::join!(
            probe("Browser.getVersion", "Browser.getVersion", json!({}), false),
            probe("Runtime.evaluate(\"1\") on the page", "Runtime.evaluate", json!({"expression": "1", "returnByValue": true, "silent": true}), true),
            probe("Browser.getWindowForTarget for the page", "Browser.getWindowForTarget", json!({}), true),
        );
        let before = cpu(&self.cdp).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let after = cpu(&self.cdp).await;
        let cpu = match (before, after) {
            (Ok(a), Ok(b)) => b.iter().take(16).map(|(t, id, s)| format!("{t} {id} +{:.2} s", s - a.iter().find(|x| x.1 == *id).map_or(*s, |x| x.2))).collect::<Vec<_>>().join("; "),
            (Err(e), _) | (_, Err(e)) => format!("SystemInfo.getProcessInfo {e}"),
        };
        format!("{version}{script}{window}    CDP calls waiting when the deadline passed: {waiting}\n    CPU gained in about 1 s, per Chrome process: {cpu}\n")
    }

    /// Evaluate an expression (promises are awaited). Retries while a navigation swaps the context.
    pub async fn eval(&self, expr: &str) -> Value {
        self.eval_within(expr, HELPER_BUDGET).await
    }

    /// `eval` with a budget of the test's own, for an expression that by design waits on one of the recorder's time
    /// limits. Still never past the deadline of an enclosing helper or drive.
    pub async fn eval_within(&self, expr: &str, budget: Duration) -> Value {
        self.bounded("eval", expr, budget, async {
            let mut last = String::new();
            for _ in 0..60 {
                match self.call("Runtime.evaluate", json!({"expression": expr, "returnByValue": true, "awaitPromise": true})).await {
                    Ok(r) if r.get("exceptionDetails").is_none() => return r["result"]["value"].clone(),
                    Ok(r) => {
                        note(|c| c.last_error = Some(format!("the expression threw {}", r["exceptionDetails"]["exception"]["className"].as_str().unwrap_or("a value"))));
                        last = r["exceptionDetails"].to_string()
                    }
                    Err(e) => last = e.to_string(),
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("eval failed: {expr}: {last}");
        })
        .await
    }

    /// Poll until the expression is truthy.
    pub async fn wait_for(&self, expr: &str) {
        self.bounded("wait_for", expr, HELPER_BUDGET, async {
            for _ in 0..300 {
                let v = self.eval(expr).await;
                if !(v.is_null() || v == false) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("timed out waiting for: {expr}");
        })
        .await
    }

    /// Wait until the recorder in the current top document holds the locator engine and has no locator work
    /// waiting or running: what a person's pause before the next action amounts to.
    pub async fn settle(&self) {
        self.bounded("settle", "the recorder to become idle", HELPER_BUDGET, async {
            for _ in 0..400 {
                if self.eval_recorder("!!(globalThis.__tfIdle && globalThis.__tfIdle())").await == Some(json!(true)) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("the recorder never became idle");
        })
        .await
    }

    /// Evaluate in the recorder's own world of the current top document.
    pub async fn eval_recorder(&self, expr: &str) -> Option<Value> {
        self.bounded("eval_recorder", expr, HELPER_BUDGET, async {
            let frame = self.call("Page.getFrameTree", json!({})).await.ok()?["frameTree"]["frame"]["id"].clone();
            // Same name as the recorder's world: Chrome returns that world, not a new one.
            let world = self.call("Page.createIsolatedWorld", json!({"frameId": frame, "worldName": "__tf"})).await.ok()?;
            let r = self.call("Runtime.evaluate", json!({"contextId": world["executionContextId"], "expression": expr, "returnByValue": true})).await.ok()?;
            note(|c| c.recorder_answered = Some(Instant::now()));
            Some(r["result"]["value"].clone())
        })
        .await
    }

    pub async fn centre_of(&self, selector: &str) -> (f64, f64) {
        self.bounded("centre_of", selector, HELPER_BUDGET, async {
            let expr = "(()=>{const e=document.querySelector(SEL);if(!e)return null;e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()".replace("SEL", &serde_json::to_string(selector).unwrap());
            let v = self.eval(&expr).await;
            (v[0].as_f64().unwrap_or_else(|| panic!("no element {selector}")), v[1].as_f64().unwrap())
        })
        .await
    }

    /// A real, trusted mouse click.
    pub async fn click_at(&self, x: f64, y: f64) {
        self.bounded("click_at", &format!("x {x:.0}, y {y:.0}"), HELPER_BUDGET, async {
            for (t, button, n) in [("mouseMoved", "none", 0), ("mousePressed", "left", 1), ("mouseReleased", "left", 1)] {
                self.call("Input.dispatchMouseEvent", json!({"type": t, "x": x, "y": y, "button": button, "clickCount": n})).await.unwrap();
            }
        })
        .await
    }
    pub async fn click(&self, selector: &str) {
        self.bounded("click", selector, HELPER_BUDGET, async {
            let (x, y) = self.centre_of(selector).await;
            self.click_at(x, y).await;
        })
        .await
    }
    /// Move the pointer onto the element and let the recorder finish its work, as a person's hand does, then click.
    pub async fn click_like_a_user(&self, selector: &str) {
        self.bounded("click_like_a_user", selector, HELPER_BUDGET, async {
            let (x, y) = self.centre_of(selector).await;
            self.hover_at(x, y).await;
            self.press_at(x, y).await;
        })
        .await
    }
    pub async fn hover_at(&self, x: f64, y: f64) {
        self.bounded("hover_at", &format!("x {x:.0}, y {y:.0}"), HELPER_BUDGET, async {
            self.call("Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "button": "none"})).await.unwrap();
            self.settle().await;
        })
        .await
    }
    /// Press and release where the pointer already is.
    pub async fn press_at(&self, x: f64, y: f64) {
        self.bounded("press_at", &format!("x {x:.0}, y {y:.0}"), HELPER_BUDGET, async {
            for t in ["mousePressed", "mouseReleased"] {
                self.call("Input.dispatchMouseEvent", json!({"type": t, "x": x, "y": y, "button": "left", "clickCount": 1})).await.unwrap();
            }
        })
        .await
    }
    /// Press and hold where the pointer already is, then release: a person's press. The release is sent `hold`
    /// after the press was sent, timed by a spin rather than a timer (a timer overshoots by milliseconds on Windows,
    /// and waiting for the press call to return would add the page's own handling of it). The page's events can
    /// still be created late, so a test that needs the duration measures it in the page.
    pub async fn press_held(&self, x: f64, y: f64, hold: Duration) {
        self.bounded("press_held", &format!("x {x:.0}, y {y:.0}, {} ms", hold.as_millis()), HELPER_BUDGET, async {
            let sent = Instant::now();
            self.call("Input.dispatchMouseEvent", json!({"type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1})).await.unwrap();
            while Instant::now() < sent + hold {
                tokio::task::yield_now().await;
            }
            self.call("Input.dispatchMouseEvent", json!({"type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1})).await.unwrap();
        })
        .await
    }
    /// The typed text is never part of what a deadline message says.
    pub async fn type_into(&self, selector: &str, text: &str) {
        self.bounded("type_into", selector, HELPER_BUDGET, async {
            self.click(selector).await;
            self.call("Input.insertText", json!({"text": text})).await.unwrap();
        })
        .await
    }
}
