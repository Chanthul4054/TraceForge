//! Async CDP client over the browser's pipe (DESIGN.md D3). No TCP port is ever involved.
//!
//! Pipe I/O on Windows is blocking, so one thread reads and one writes; everything else is async.
//! Every call has a timeout, and a call that is dropped or times out leaves nothing behind.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
pub enum CdpError {
    /// The pipe is closed: the browser exited or was killed.
    Closed,
    Timeout { method: String },
    Protocol { method: String, message: String },
}

impl fmt::Display for CdpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CdpError::Closed => write!(f, "browser connection closed"),
            CdpError::Timeout { method } => write!(f, "{method} timed out"),
            CdpError::Protocol { method, message } => write!(f, "{method} failed: {message}"),
        }
    }
}
impl std::error::Error for CdpError {}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

struct Inner {
    next: AtomicU64,
    pending: Pending,
    out: Mutex<std_mpsc::Sender<Vec<u8>>>,
    closed: Arc<AtomicBool>,
}

/// Default bound of the event queue between the pipe reader and its consumer.
pub const EVENT_QUEUE: usize = 8192;

#[derive(Clone)]
pub struct Cdp(Arc<Inner>);

/// Removes the pending entry when a call ends for any reason (reply, timeout, cancellation).
struct Slot {
    pending: Pending,
    id: u64,
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.pending.lock().unwrap().remove(&self.id);
    }
}

impl Cdp {
    /// Take both pipe ends. Returns the client and the stream of events (messages without an id).
    /// The stream ends when the browser goes away.
    pub fn connect(to_browser: File, from_browser: File) -> (Cdp, mpsc::Receiver<Value>) {
        Self::connect_with(to_browser, from_browser, EVENT_QUEUE)
    }

    /// `event_queue`: how many events may wait for the consumer. When it is full the reader stops reading the
    /// pipe, which also holds back replies to calls: the browser side queues, nothing is dropped.
    /// A caller that keeps the receiver must drain it, or close or drop it: then events are discarded and
    /// calls keep working.
    pub fn connect_with(mut to_browser: File, mut from_browser: File, event_queue: usize) -> (Cdp, mpsc::Receiver<Value>) {
        let pending: Pending = Arc::default();
        let closed = Arc::new(AtomicBool::new(false));
        let (events_tx, events_rx) = mpsc::channel(event_queue.max(1));
        let (out_tx, out_rx) = std_mpsc::channel::<Vec<u8>>();

        std::thread::spawn(move || {
            for bytes in out_rx {
                if to_browser.write_all(&bytes).is_err() {
                    break;
                }
            }
        });

        let (p, c) = (pending.clone(), closed.clone());
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 1 << 16];
            let mut acc: Vec<u8> = Vec::new();
            loop {
                let n = match from_browser.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let scan_from = acc.len();
                acc.extend_from_slice(&buf[..n]);
                let mut start = 0;
                // Messages are NUL-terminated JSON.
                while let Some(end) = acc[start.max(scan_from)..].iter().position(|&b| b == 0).map(|i| i + start.max(scan_from)) {
                    if let Ok(msg) = serde_json::from_slice::<Value>(&acc[start..end]) {
                        match msg["id"].as_u64() {
                            Some(id) => {
                                if let Some(tx) = p.lock().unwrap().remove(&id) {
                                    let _ = tx.send(match msg.get("error") {
                                        Some(e) => Err(e["message"].as_str().unwrap_or("unknown error").to_string()),
                                        None => Ok(msg["result"].clone()),
                                    });
                                } // else: reply to a call that timed out or was cancelled
                            }
                            None => {
                                // Waits while the queue is full. If nobody listens any more the event is
                                // dropped, but reading goes on: calls still need their replies.
                                let _ = events_tx.blocking_send(msg);
                            }
                        }
                    }
                    start = end + 1;
                }
                acc.drain(..start);
            }
            // Browser gone: fail every waiting call now instead of letting each run into its timeout.
            c.store(true, Ordering::SeqCst);
            p.lock().unwrap().clear();
        });

        (Cdp(Arc::new(Inner { next: AtomicU64::new(1), pending, out: Mutex::new(out_tx), closed })), events_rx)
    }

    fn write(&self, id: u64, method: &str, params: Value, session: Option<&str>) -> Result<(), CdpError> {
        let mut msg = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let mut bytes = serde_json::to_vec(&msg).expect("CDP message serializes");
        bytes.push(0);
        self.0.out.lock().unwrap().send(bytes).map_err(|_| CdpError::Closed)
    }

    pub async fn call(&self, method: &str, params: Value, session: Option<&str>) -> Result<Value, CdpError> {
        self.call_with(method, params, session, DEFAULT_TIMEOUT).await
    }

    pub async fn call_with(&self, method: &str, params: Value, session: Option<&str>, timeout: Duration) -> Result<Value, CdpError> {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.0.pending.lock().unwrap().insert(id, tx);
        let _slot = Slot { pending: self.0.pending.clone(), id };
        // Checked after inserting: either the reader sees our entry when it clears the map, or we see its flag.
        if self.is_closed() {
            return Err(CdpError::Closed);
        }
        self.write(id, method, params, session)?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(message))) => Err(CdpError::Protocol { method: method.into(), message }),
            Ok(Err(_)) => Err(CdpError::Closed),
            Err(_) => Err(CdpError::Timeout { method: method.into() }),
        }
    }

    /// Send a command without waiting for its reply.
    pub fn notify(&self, method: &str, params: Value, session: Option<&str>) -> Result<(), CdpError> {
        if self.is_closed() {
            return Err(CdpError::Closed);
        }
        self.write(self.0.next.fetch_add(1, Ordering::Relaxed), method, params, session)
    }

    pub fn is_closed(&self) -> bool {
        self.0.closed.load(Ordering::SeqCst)
    }

    /// Calls still waiting for a reply.
    pub fn pending(&self) -> usize {
        self.0.pending.lock().unwrap().len()
    }
}
