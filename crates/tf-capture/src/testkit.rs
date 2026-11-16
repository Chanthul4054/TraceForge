//! Helpers for integration tests (feature `testkit`). Not part of the product.
use crate::cdp::{Cdp, CdpError};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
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

pub fn temp_root(name: &str) -> PathBuf {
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

/// Drives one page the way a user would, through CDP.
#[derive(Clone)]
pub struct Page {
    pub cdp: Cdp,
    pub session: String,
}
impl Page {
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        self.cdp.call(method, params, Some(&self.session)).await
    }

    /// Evaluate an expression (promises are awaited). Retries while a navigation swaps the context.
    pub async fn eval(&self, expr: &str) -> Value {
        let mut last = String::new();
        for _ in 0..60 {
            match self.call("Runtime.evaluate", json!({"expression": expr, "returnByValue": true, "awaitPromise": true})).await {
                Ok(r) if r.get("exceptionDetails").is_none() => return r["result"]["value"].clone(),
                Ok(r) => last = r["exceptionDetails"].to_string(),
                Err(e) => last = e.to_string(),
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("eval failed: {expr}: {last}");
    }

    /// Poll until the expression is truthy.
    pub async fn wait_for(&self, expr: &str) {
        for _ in 0..300 {
            let v = self.eval(expr).await;
            if !(v.is_null() || v == false) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("timed out waiting for: {expr}");
    }

    /// Wait until the recorder in the current top document holds the locator engine and has no locator work
    /// waiting or running: what a person's pause before the next action amounts to.
    pub async fn settle(&self) {
        for _ in 0..400 {
            if self.eval_recorder("!!(globalThis.__tfIdle && globalThis.__tfIdle())").await == Some(json!(true)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the recorder never became idle");
    }

    /// Evaluate in the recorder's own world of the current top document.
    pub async fn eval_recorder(&self, expr: &str) -> Option<Value> {
        let frame = self.call("Page.getFrameTree", json!({})).await.ok()?["frameTree"]["frame"]["id"].clone();
        // Same name as the recorder's world: Chrome returns that world, not a new one.
        let world = self.call("Page.createIsolatedWorld", json!({"frameId": frame, "worldName": "__tf"})).await.ok()?;
        let r = self.call("Runtime.evaluate", json!({"contextId": world["executionContextId"], "expression": expr, "returnByValue": true})).await.ok()?;
        Some(r["result"]["value"].clone())
    }

    pub async fn centre_of(&self, selector: &str) -> (f64, f64) {
        let expr = "(()=>{const e=document.querySelector(SEL);if(!e)return null;e.scrollIntoView({block:'center'});const r=e.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()".replace("SEL", &serde_json::to_string(selector).unwrap());
        let v = self.eval(&expr).await;
        (v[0].as_f64().unwrap_or_else(|| panic!("no element {selector}")), v[1].as_f64().unwrap())
    }

    /// A real, trusted mouse click.
    pub async fn click_at(&self, x: f64, y: f64) {
        for (t, button, n) in [("mouseMoved", "none", 0), ("mousePressed", "left", 1), ("mouseReleased", "left", 1)] {
            self.call("Input.dispatchMouseEvent", json!({"type": t, "x": x, "y": y, "button": button, "clickCount": n})).await.unwrap();
        }
    }
    pub async fn click(&self, selector: &str) {
        let (x, y) = self.centre_of(selector).await;
        self.click_at(x, y).await;
    }
    /// Move the pointer onto the element and let the recorder finish its work, as a person's hand does, then click.
    pub async fn click_like_a_user(&self, selector: &str) {
        let (x, y) = self.centre_of(selector).await;
        self.hover_at(x, y).await;
        self.press_at(x, y).await;
    }
    pub async fn hover_at(&self, x: f64, y: f64) {
        self.call("Input.dispatchMouseEvent", json!({"type": "mouseMoved", "x": x, "y": y, "button": "none"})).await.unwrap();
        self.settle().await;
    }
    /// Press and release where the pointer already is.
    pub async fn press_at(&self, x: f64, y: f64) {
        for t in ["mousePressed", "mouseReleased"] {
            self.call("Input.dispatchMouseEvent", json!({"type": t, "x": x, "y": y, "button": "left", "clickCount": 1})).await.unwrap();
        }
    }
    pub async fn type_into(&self, selector: &str, text: &str) {
        self.click(selector).await;
        self.call("Input.insertText", json!({"text": text})).await.unwrap();
    }
}
