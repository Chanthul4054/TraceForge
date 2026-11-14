//! Chromium launch + CDP over inherited anonymous pipes (Windows). Spike code.
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Write};
use std::mem::{size_of, zeroed};
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[derive(Debug)]
pub enum CdpErr {
    Closed,
    Timeout(String),
    Protocol(String),
}

/// Put this process in a kill-on-close job. Every child (Chromium and its children) inherits the job,
/// so the whole tree dies when this process dies for any reason. No race: done before anything is spawned.
pub fn kill_tree_on_exit() -> bool {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return false;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) != 0;
        // Handle is deliberately leaked: it closes when the process ends.
        ok && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
    }
}

/// (current, peak) working set of this process in bytes.
pub fn memory() -> (usize, usize) {
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = zeroed();
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        (m.WorkingSetSize, m.PeakWorkingSetSize)
    }
}

pub struct Cdp {
    w: File,
    rx: Receiver<Value>,
    next: u64,
    q: VecDeque<Value>,
    pub child: Child,
}

impl Drop for Cdp {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

impl Cdp {
    pub fn launch(chrome: &str, headless: bool, profile: &Path) -> std::io::Result<Cdp> {
        unsafe {
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
            let (mut to_r, mut to_w, mut from_r, mut from_w): (HANDLE, HANDLE, HANDLE, HANDLE) = (null_mut(), null_mut(), null_mut(), null_mut());
            if CreatePipe(&mut to_r, &mut to_w, &sa, 1 << 20) == 0 || CreatePipe(&mut from_r, &mut from_w, &sa, 1 << 20) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            // Only the browser's ends may be inherited.
            SetHandleInformation(to_w, HANDLE_FLAG_INHERIT, 0);
            SetHandleInformation(from_r, HANDLE_FLAG_INHERIT, 0);

            let mut cmd = Command::new(chrome);
            cmd.arg("--remote-debugging-pipe")
                .arg(format!("--remote-debugging-io-pipes={},{}", to_r as usize, from_w as usize))
                .arg(format!("--user-data-dir={}", profile.display()))
                .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--disable-component-update",
                       "--disable-background-networking", "--window-size=1200,900"]);
            if headless {
                cmd.arg("--headless=new");
            }
            cmd.arg("about:blank").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            let child = cmd.spawn();
            CloseHandle(to_r);
            CloseHandle(from_w);
            let child = child?;

            let w = File::from_raw_handle(to_w as _);
            let mut r = File::from_raw_handle(from_r as _);
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 1 << 16];
                let mut acc: Vec<u8> = Vec::new();
                loop {
                    match r.read(&mut buf) {
                        Ok(0) | Err(_) => break, // browser gone: dropping tx tells the owner
                        Ok(n) => {
                            let from = acc.len();
                            acc.extend_from_slice(&buf[..n]);
                            let mut start = 0;
                            // Messages are NUL-terminated JSON.
                            while let Some(p) = acc[start.max(from)..].iter().position(|&b| b == 0).map(|p| p + start.max(from)) {
                                if let Ok(v) = serde_json::from_slice::<Value>(&acc[start..p]) {
                                    if tx.send(v).is_err() {
                                        return;
                                    }
                                }
                                start = p + 1;
                            }
                            acc.drain(..start);
                        }
                    }
                }
            });
            Ok(Cdp { w, rx, next: 0, q: VecDeque::new(), child })
        }
    }

    pub fn send(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<u64, CdpErr> {
        self.next += 1;
        let mut m = json!({"id": self.next, "method": method, "params": params});
        if let Some(s) = session {
            m["sessionId"] = json!(s);
        }
        let mut bytes = serde_json::to_vec(&m).unwrap();
        bytes.push(0);
        self.w.write_all(&bytes).map_err(|_| CdpErr::Closed)?;
        Ok(self.next)
    }

    pub fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value, CdpErr> {
        let id = self.send(method, params, session)?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match self.rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(v) => {
                    if v["id"].as_u64() == Some(id) {
                        return match v.get("error") {
                            Some(e) => Err(CdpErr::Protocol(e.to_string())),
                            None => Ok(v["result"].clone()),
                        };
                    }
                    if v.get("method").is_some() {
                        self.q.push_back(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err(CdpErr::Timeout(method.into())),
                Err(RecvTimeoutError::Disconnected) => return Err(CdpErr::Closed),
            }
        }
    }

    /// Next event, or None if nothing arrived within `wait`.
    pub fn event(&mut self, wait: Duration) -> Result<Option<Value>, CdpErr> {
        if let Some(v) = self.q.pop_front() {
            return Ok(Some(v));
        }
        match self.rx.recv_timeout(wait) {
            Ok(v) => Ok(v.get("method").is_some().then_some(v)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(CdpErr::Closed),
        }
    }

    /// Attach to the first page target; returns the session id.
    pub fn attach_page(&mut self) -> Result<String, CdpErr> {
        let t = self.call("Target.getTargets", json!({}), None)?;
        let id = t["targetInfos"].as_array().and_then(|a| a.iter().find(|x| x["type"] == "page")).map(|x| x["targetId"].clone());
        let id = match id {
            Some(id) => id,
            None => self.call("Target.createTarget", json!({"url": "about:blank"}), None)?["targetId"].clone(),
        };
        let s = self.call("Target.attachToTarget", json!({"targetId": id, "flatten": true}), None)?;
        Ok(s["sessionId"].as_str().unwrap_or_default().to_string())
    }
}
