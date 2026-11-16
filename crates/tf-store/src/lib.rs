//! Where sessions are kept. One interface, two backends: `file` (one directory per session) and `sqlite`.
//!
//! The contract every backend keeps:
//!
//! * **The unit of storage is a sealed record**: the JSON text of one `tf_model::Record` after redaction
//!   (`tf_redact::Redacted`). A backend stores and returns that text; it never serialises a record itself and
//!   never sees an unredacted one. So the session format does not depend on the backend.
//! * **A session is usable only once it is finalised.** Until then it is quarantined: `load` refuses it.
//!   `recover` turns an interrupted session into a usable, flagged one; `discard` deletes it.
//! * **Readers get a `Session`**: plain records in order. The generator, the verifier and the UI take that
//!   value (or this trait) and never touch files or tables.
//!
//! `contract::check` is the executable form of this contract. A new backend is done when it passes it.
use std::fmt;
use std::io;
use std::path::PathBuf;
use tf_model::*;
use tf_redact::{Redacted, Redactor};

pub mod contract;
pub mod file;
pub mod sqlite;
mod steps;

/// A session id is a plain name in every backend: it becomes a directory name in one and must stay importable there.
pub(crate) fn check_id(id: &str) -> Result<(), SessionError> {
    if id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\', ':']) {
        return Err(SessionError::BadId(id.to_string()));
    }
    Ok(())
}

/// Copy a finalised session from one store to another, through the contract only: load, append, finalise.
/// This is how sessions kept as files are brought into a database.
pub fn copy<A: SessionStore, B: SessionStore>(from: &A, to: &B, id: &str) -> Result<(), SessionError> {
    let session = from.load(id)?;
    let mut redactor = Redactor::new();
    let mut sink = to.create(id)?;
    for r in &session.records {
        sink.append(&redactor.seal(r)).map_err(SessionError::Io)?;
    }
    sink.finalize(&mut redactor).map_err(SessionError::Io)
}

/// A finalised session, as every consumer sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: String,
    pub records: Vec<Record>,
}
impl Session {
    /// Rebuilt from an interrupted recording: its final redaction pass ran without the recorder's memory of
    /// the secrets it had seen. Must be reviewed before it is exported or shared.
    pub fn is_recovered(&self) -> bool {
        self.records.iter().any(|r| matches!(r.event, Event::Warning { code: WarningCode::RecoveredSession, .. }))
    }
    pub fn end_reason(&self) -> Option<EndReason> {
        self.records.iter().rev().find_map(|r| match r.event {
            Event::SessionEnded { reason } => Some(reason),
            _ => None,
        })
    }
}

#[derive(Debug)]
pub enum SessionError {
    /// The recording was interrupted before its final redaction pass. Not usable, not exportable.
    Quarantined(PathBuf),
    NotASession(PathBuf),
    /// `recover` and `discard` act on interrupted recordings only.
    NotQuarantined(PathBuf),
    /// A session id must be a plain name: it becomes part of a path or a key.
    BadId(String),
    Io(io::Error),
    Corrupt { line: usize },
}
impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Quarantined(p) => write!(f, "{} was interrupted before it was finalised; it is quarantined and cannot be used or exported", p.display()),
            SessionError::NotASession(p) => write!(f, "{} is not a session directory", p.display()),
            SessionError::NotQuarantined(p) => write!(f, "{} is not an interrupted recording", p.display()),
            SessionError::BadId(id) => write!(f, "{id:?} is not a valid session id"),
            SessionError::Io(e) => write!(f, "{e}"),
            SessionError::Corrupt { line } => write!(f, "session file is corrupt at line {line}"),
        }
    }
}
impl std::error::Error for SessionError {}

/// The write side of one session, used by the recorder only.
pub trait SessionSink {
    /// The only way in: a record that has been through the redactor.
    fn append(&mut self, record: &Redacted) -> io::Result<()>;
    /// A secret was named after it had been stored in the clear: scrub what is stored so far, if it is time.
    fn rescrub_if_due(&mut self, redactor: &mut Redactor) -> bool;
    /// Attribution, a last redaction pass, then publication. Atomic: a reader sees the old state or the new.
    fn finalize(self, redactor: &mut Redactor) -> io::Result<()>;
}

pub trait SessionStore {
    type Sink: SessionSink;
    /// Start a session. It is quarantined until its sink is finalised.
    fn create(&self, id: &str) -> Result<Self::Sink, SessionError>;
    /// A finalised session. Everything that consumes a session comes through here.
    fn load(&self, id: &str) -> Result<Session, SessionError>;
    /// Ids of sessions that were never finalised.
    fn quarantined(&self) -> Vec<String>;
    fn recover(&self, id: &str) -> Result<(), SessionError>;
    fn discard(&self, id: &str) -> Result<(), SessionError>;
}
