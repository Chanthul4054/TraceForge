//! `traceforge record`: browser lifecycle + capture + redaction + session file.
use crate::session::{FileStore, SessionStore};
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use tf_capture::capture::{self, Limits, Options, StartError};
use tf_capture::cdp::Cdp;
use tf_capture::network::{Captured, Stats};
use tf_capture::profile::cleanup_stale;
use tf_model::*;
use tf_redact::Redactor;

pub struct RecordOptions {
    pub chrome: PathBuf,
    pub headless: bool,
    pub url: String,
    /// Holds `sessions/` and `profiles/`.
    pub data_dir: PathBuf,
    pub limits: Limits,
    /// Fault injection for tests: wait this long before each record is written, as a slow disk would.
    /// Zero in production.
    pub write_delay: std::time::Duration,
}

/// What the caller gets while the recording runs.
pub struct Live {
    pub cdp: Cdp,
    pub page: String,
    pub browser_pid: u32,
    pub session_dir: PathBuf,
}

#[derive(Debug)]
pub struct Outcome {
    pub reason: EndReason,
    pub session_dir: PathBuf,
    pub session_file: PathBuf,
    pub records: usize,
    pub secrets_replaced: usize,
    pub stale_profiles_removed: usize,
    /// Earlier sessions that were interrupted before finalisation.
    pub quarantined: Vec<PathBuf>,
    /// API responses the page received whose body is not in the session (redacted URL, reason).
    /// A test generated from this session would have no fixture for them.
    pub replay_blockers: Vec<(String, String)>,
    /// WebSockets opened during the recording. Their traffic is not recorded.
    pub websockets: usize,
    /// One line per action whose locator is unresolved or was slow to resolve, as written into the session.
    pub locator_notes: Vec<String>,
    pub stats: Stats,
}

#[derive(Debug)]
pub enum RecordError {
    Start(StartError),
    Io(std::io::Error),
}
impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::Start(e) => write!(f, "{e}"),
            RecordError::Io(e) => write!(f, "could not write the session: {e}"),
        }
    }
}
impl std::error::Error for RecordError {}
impl From<std::io::Error> for RecordError {
    fn from(e: std::io::Error) -> Self {
        RecordError::Io(e)
    }
}

/// Record until `drive` completes or the browser goes away, then finalise the session.
/// `drive` is the user (the CLI waits for Ctrl+C) or a test script.
pub async fn record<F, Fut>(opts: RecordOptions, drive: F) -> Result<Outcome, RecordError>
where
    F: FnOnce(Live) -> Fut,
    Fut: Future<Output = ()>,
{
    let (profiles, sessions) = (opts.data_dir.join("profiles"), opts.data_dir.join("sessions"));
    std::fs::create_dir_all(&profiles)?;
    std::fs::create_dir_all(&sessions)?;
    // Crash recovery: profiles left by a recorder that died hold real cookies and tokens.
    let stale_profiles_removed = cleanup_stale(&profiles).len();
    // The recorder talks to storage through `SessionStore` only: swapping the backend changes this one line.
    let store = FileStore::new(&sessions);
    let earlier: Vec<PathBuf> = store.quarantined().iter().map(|id| sessions.join(id)).collect();

    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let session_dir = sessions.join(format!("{stamp}-{}", std::process::id()));
    let mut handle = capture::start(Options { chrome: opts.chrome, headless: opts.headless, url: opts.url, profiles_root: profiles, limits: opts.limits, resolver: Default::default() }).await.map_err(RecordError::Start)?;
    let id = session_dir.file_name().expect("session directory has a name").to_string_lossy().into_owned();
    let mut writer = store.create(&id).map_err(|e| std::io::Error::other(e.to_string()))?;
    let mut redactor = Redactor::new();

    let (_, closed) = tokio::sync::mpsc::channel::<Captured>(1);
    let mut events = std::mem::replace(&mut handle.events, closed);
    let drive = drive(Live { cdp: handle.cdp.clone(), page: handle.page.clone(), browser_pid: handle.browser_pid, session_dir: session_dir.clone() });
    tokio::pin!(drive);
    let (mut driving, mut seq, mut reason, mut failed) = (true, 0u64, EndReason::BrowserCrashed, None);
    let (mut replay_blockers, mut websockets, mut locator_notes) = (Vec::new(), 0, Vec::new());
    loop {
        tokio::select! {
            c = events.recv() => {
                // `c` keeps its room in the body budget until this arm ends, that is until the record is on disk.
                let Some(c) = c else { break };
                let (wall_ms, mut event) = (c.wall_ms, c.event.clone());
                if let Event::SessionEnded { reason: r } = &event {
                    reason = *r;
                }
                seq += 1;
                redactor.event(&mut event);
                match &event {
                    Event::Exchange(e) => if let Some(why) = tf_analyze::replay_blocker(e) { replay_blockers.push((format!("{} {}", e.method, e.url), why)); },
                    Event::Warning { code: WarningCode::WebSocketNotRecorded, .. } => websockets += 1,
                    Event::Warning { code: WarningCode::LocatorUnverified | WarningCode::LocatorSlow, detail } => locator_notes.push(detail.clone()),
                    _ => {}
                }
                // Redacted before the first byte reaches disk; `append` accepts nothing else.
                let sealed = redactor.seal(&Record { seq, wall_ms, event });
                if !opts.write_delay.is_zero() {
                    std::thread::sleep(opts.write_delay);
                }
                if let Err(e) = writer.append(&sealed) {
                    // Disk full or gone: stop the browser, keep what is written (it stays quarantined).
                    failed.get_or_insert(e);
                    handle.stop();
                }
                // A secret that was just named may be in records already on disk: scrub them now, not only at
                // the end, so a recorder that dies leaves as little as possible behind.
                writer.rescrub_if_due(&mut redactor);
            }
            _ = &mut drive, if driving => {
                driving = false;
                handle.stop();
            }
        }
    }
    let stats = handle.finished().await; // browser gone, profile deleted
    if let Some(e) = failed {
        return Err(RecordError::Io(e));
    }
    writer.finalize(&mut redactor)?;
    let (records, session_file) = (seq as usize, session_dir.join(crate::session::FINAL));
    Ok(Outcome { reason, session_dir, session_file, records, secrets_replaced: redactor.secrets_seen(), stale_profiles_removed, quarantined: earlier, replay_blockers, websockets, locator_notes, stats })
}
