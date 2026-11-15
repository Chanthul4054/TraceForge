//! The file backend: one directory per session, one sealed record per line.
//!
//! While recording, records go to `session.partial.ndjson`. They are already redacted when written.
//! `session.ndjson` appears only after finalisation: attribution, then a second redaction pass with every
//! secret learned during the session. A directory with only the partial file is a quarantined session:
//! `load_session` refuses it, so nothing downstream can use or export it by accident. `recover` rebuilds a
//! usable (and flagged) session from it; `discard` deletes it.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tf_model::*;
use crate::{Session, SessionError, SessionSink, SessionStore};
use tf_redact::{Redacted, Redactor};

pub const PARTIAL: &str = "session.partial.ndjson";
pub const FINAL: &str = "session.ndjson";
const TMP: &str = "session.ndjson.tmp";
const SCRUB_TMP: &str = "session.partial.tmp";

pub struct SessionWriter {
    dir: PathBuf,
    /// `None` only if the partial file could not be reopened after a rewrite; appends then fail.
    file: Option<File>,
    pub records: usize,
    /// Times the partial file was rewritten because a secret was named after it had been written.
    pub rescrubs: usize,
    /// When the last rewrite ended and how long it took: the next one waits ten times as long.
    last_rescrub: (Instant, Duration),
}

impl SessionWriter {
    pub fn create(dir: &Path) -> io::Result<SessionWriter> {
        std::fs::create_dir_all(dir)?;
        Ok(SessionWriter { dir: dir.to_path_buf(), file: Some(File::create(dir.join(PARTIAL))?), records: 0, rescrubs: 0, last_rescrub: (Instant::now(), Duration::ZERO) })
    }

    /// The only way onto disk: a record that has been through the redactor.
    /// One unbuffered write per record, so a killed recorder loses at most the record in flight.
    pub fn append(&mut self, r: &Redacted) -> io::Result<()> {
        let mut line = Vec::with_capacity(r.as_str().len() + 1);
        line.extend_from_slice(r.as_str().as_bytes());
        line.push(b'\n');
        self.file.as_mut().ok_or_else(|| io::Error::other("the session file is not open"))?.write_all(&line)?;
        self.records += 1;
        Ok(())
    }

    /// A secret can be written in the clear before anything names it (a passphrase in a comment field, named
    /// only by the login request that follows). When the redactor has just learned such a secret, rewrite
    /// what is on disk so far. Without this the clear copy would sit in the partial file until finalisation,
    /// and for ever if the recorder is killed.
    ///
    /// Bounded cost: a rewrite reads the whole file, so the next one waits ten times as long as the last one
    /// took. Until then the backlog stays raised. Never fatal: if the file cannot be replaced (another program
    /// holds it) recording goes on and the rewrite is tried again later.
    pub fn rescrub_if_due(&mut self, redactor: &mut Redactor) -> bool {
        if !redactor.has_backlog() || self.last_rescrub.0.elapsed() < self.last_rescrub.1 * 10 {
            return false;
        }
        let started = Instant::now();
        let (partial, tmp) = (self.dir.join(PARTIAL), self.dir.join(SCRUB_TMP));
        let rewrite = (|| -> io::Result<()> {
            let mut out = BufWriter::new(File::create(&tmp)?);
            for line in BufReader::new(File::open(&partial)?).lines() {
                out.write_all(redactor.finalize(&line?).as_bytes())?;
                out.write_all(b"\n")?;
            }
            out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
            self.file = None; // Windows will not replace a file this process holds open
            std::fs::rename(&tmp, &partial)
        })();
        let _ = std::fs::remove_file(&tmp); // only still there if the rewrite failed
        self.file = std::fs::OpenOptions::new().append(true).open(&partial).ok();
        self.last_rescrub = (Instant::now(), started.elapsed());
        if rewrite.is_ok() {
            redactor.take_backlog();
            self.rescrubs += 1;
        }
        rewrite.is_ok()
    }

    /// Turn the partial file into the session file. Two streaming passes, so a long session is never
    /// held in memory with its bodies.
    pub fn finalize(self, redactor: &mut Redactor) -> io::Result<PathBuf> {
        let SessionWriter { dir, file, .. } = self;
        drop(file);
        finalize_dir(&dir, redactor)
    }
}

/// Partial file → session file: attribution, then every record sealed again with all secrets `redactor` knows.
fn finalize_dir(dir: &Path, redactor: &mut Redactor) -> io::Result<PathBuf> {
    {
        let partial = dir.join(PARTIAL);

        // Pass 1: attribution needs timing and identity only. A torn last line (killed mid-write) is skipped.
        let mut light: Vec<Record> = Vec::new();
        for line in BufReader::new(File::open(&partial)?).lines() {
            if let Ok(mut r) = serde_json::from_str::<Record>(&line?) {
                if let Event::Exchange(e) = &mut r.event {
                    (e.req_body, e.res_body) = (None, None);
                    e.req_headers.clear();
                    e.res_headers.clear();
                }
                light.push(r);
            }
        }
        tf_analyze::attribute(&mut light);
        // Locator results that arrived after their action, by action id.
        let resolved: HashMap<u64, (Vec<Locator>, Resolution)> = light.iter().filter_map(|r| match &r.event { Event::LocatorResolved { action_id, locators, resolution } => Some((*action_id, (locators.clone(), resolution.clone()))), _ => None }).collect();
        let attribution: HashMap<u64, Attribution> = light.into_iter().filter_map(|r| match r.event { Event::Exchange(e) => Some((r.seq, e.attribution)), _ => None }).collect();

        // Pass 2: apply attribution and seal each record again, now with every secret the session revealed.
        let tmp = dir.join(TMP);
        let mut out = BufWriter::new(File::create(&tmp)?);
        for line in BufReader::new(File::open(&partial)?).lines() {
            let Ok(mut r) = serde_json::from_str::<Record>(&line?) else { continue };
            if let Event::Exchange(e) = &mut r.event {
                if let Some(a) = attribution.get(&r.seq) {
                    e.attribution = a.clone();
                }
            }
            // No action leaves finalisation pending: it has its result, or it says why it has none.
            if let Event::Action(a) = &mut r.event {
                if a.resolution == Resolution::Pending {
                    (a.locators, a.resolution) = match resolved.get(&a.id) {
                        Some((l, r)) if *r != Resolution::Pending => (l.clone(), r.clone()),
                        _ => (vec![], Resolution::Unresolved { reason: "the recording ended before the target could be verified".into() }),
                    };
                }
            }
            let sealed = redactor.seal(&r);
            // Never publish a session a reader cannot parse.
            if serde_json::from_str::<Record>(sealed.as_str()).is_err() {
                drop(out);
                let _ = std::fs::remove_file(&tmp);
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("record {} is not valid after the final redaction pass; session left quarantined", r.seq)));
            }
            out.write_all(sealed.as_str().as_bytes())?;
            out.write_all(b"\n")?;
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        let done = dir.join(FINAL);
        std::fs::rename(&tmp, &done)?;
        std::fs::remove_file(&partial)?;
        Ok(done)
    }
}

fn is_quarantined(dir: &Path) -> bool {
    dir.join(PARTIAL).exists() && !dir.join(FINAL).exists()
}

/// Rebuild a session from an interrupted recording.
///
/// Every record goes through the whole rule set again with a fresh redactor (two passes: learn, then apply),
/// a torn last line is dropped, attribution runs, and the result is published like any other session.
/// What recovery cannot do: the dead recorder's memory of secrets is gone. A secret that was written in the
/// clear and named only in a record whose own copy was already replaced by a placeholder cannot be found
/// again (`rescrub_if_due` keeps that window short while recording, it cannot close it). So the session is
/// marked with a `recovered_session` warning and ends with reason `interrupted`.
pub fn recover(dir: &Path) -> Result<PathBuf, SessionError> {
    if !is_quarantined(dir) {
        return Err(SessionError::NotQuarantined(dir.to_path_buf()));
    }
    let partial = dir.join(PARTIAL);
    let records = || -> io::Result<_> { Ok(BufReader::new(File::open(&partial)?).lines().map_while(Result::ok).filter_map(|l| serde_json::from_str::<Record>(&l).ok())) };
    let mut redactor = Redactor::new();
    for mut r in records().map_err(SessionError::Io)? {
        redactor.event(&mut r.event);
    }
    let tmp = dir.join(SCRUB_TMP);
    let rebuilt = (|| -> io::Result<()> {
        let mut out = BufWriter::new(File::create(&tmp)?);
        let (mut seq, mut wall_ms, mut ended) = (0, 0.0, false);
        let put = |out: &mut BufWriter<File>, redactor: &mut Redactor, r: Record| -> io::Result<()> {
            out.write_all(redactor.seal(&r).as_str().as_bytes())?;
            out.write_all(b"\n")
        };
        for mut r in records()? {
            redactor.event(&mut r.event);
            (seq, wall_ms, ended) = (r.seq, r.wall_ms, matches!(r.event, Event::SessionEnded { .. }));
            put(&mut out, &mut redactor, r)?;
        }
        put(&mut out, &mut redactor, Record { seq: seq + 1, wall_ms, event: Event::Warning { code: WarningCode::RecoveredSession, detail: "rebuilt from an interrupted recording; review before sharing".into() } })?;
        if !ended {
            put(&mut out, &mut redactor, Record { seq: seq + 2, wall_ms, event: Event::SessionEnded { reason: EndReason::Interrupted } })?;
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&tmp, &partial)
    })();
    if let Err(e) = rebuilt {
        let _ = std::fs::remove_file(&tmp);
        return Err(SessionError::Io(e)); // the session stays quarantined, untouched
    }
    finalize_dir(dir, &mut redactor).map_err(SessionError::Io)
}

/// Delete an interrupted recording. Refuses anything that is not a quarantined session, removes only the
/// files a recorder writes, and removes the directory only if nothing else is in it.
/// This is an ordinary delete: the blocks stay on the disk until the file system reuses them.
pub fn discard(dir: &Path) -> Result<(), SessionError> {
    if !is_quarantined(dir) {
        return Err(SessionError::NotQuarantined(dir.to_path_buf()));
    }
    for name in [SCRUB_TMP, TMP, PARTIAL] {
        match std::fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(SessionError::Io(e)),
            _ => {}
        }
    }
    let _ = std::fs::remove_dir(dir); // fails, correctly, if anything else is in there
    Ok(())
}

/// Read a finalised session. Everything that consumes a session (generation, export) must come through here.
pub fn load_session(dir: &Path) -> Result<Vec<Record>, SessionError> {
    let file = match File::open(dir.join(FINAL)) {
        Ok(f) => f,
        Err(_) if dir.join(PARTIAL).exists() => return Err(SessionError::Quarantined(dir.to_path_buf())),
        Err(_) => return Err(SessionError::NotASession(dir.to_path_buf())),
    };
    BufReader::new(file)
        .lines()
        .enumerate()
        .map(|(i, line)| serde_json::from_str(&line.map_err(SessionError::Io)?).map_err(|_| SessionError::Corrupt { line: i + 1 }))
        .collect()
}

/// Session directories under `root` that were never finalised.
pub fn quarantined(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|d| is_quarantined(d)).collect()
}

/// The file backend as a `SessionStore`: `root` holds one directory per session, named by its id.
pub struct FileStore {
    root: PathBuf,
}
impl FileStore {
    pub fn new(root: impl Into<PathBuf>) -> FileStore {
        FileStore { root: root.into() }
    }
    /// The id becomes a directory name, so it must be one: no separators, no drive, not `.` or `..`.
    fn dir(&self, id: &str) -> Result<PathBuf, SessionError> {
        if id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\', ':']) {
            return Err(SessionError::BadId(id.to_string()));
        }
        Ok(self.root.join(id))
    }
    pub fn path(&self, id: &str) -> Result<PathBuf, SessionError> {
        self.dir(id)
    }
}
impl SessionSink for SessionWriter {
    fn append(&mut self, record: &Redacted) -> io::Result<()> {
        SessionWriter::append(self, record)
    }
    fn rescrub_if_due(&mut self, redactor: &mut Redactor) -> bool {
        SessionWriter::rescrub_if_due(self, redactor)
    }
    fn finalize(self, redactor: &mut Redactor) -> io::Result<()> {
        SessionWriter::finalize(self, redactor).map(|_| ())
    }
}
impl SessionStore for FileStore {
    type Sink = SessionWriter;
    fn create(&self, id: &str) -> Result<SessionWriter, SessionError> {
        SessionWriter::create(&self.dir(id)?).map_err(SessionError::Io)
    }
    fn load(&self, id: &str) -> Result<Session, SessionError> {
        Ok(Session { id: id.to_string(), records: load_session(&self.dir(id)?)? })
    }
    fn quarantined(&self) -> Vec<String> {
        let mut ids: Vec<String> = quarantined(&self.root).iter().filter_map(|d| Some(d.file_name()?.to_string_lossy().into_owned())).collect();
        ids.sort();
        ids
    }
    fn recover(&self, id: &str) -> Result<(), SessionError> {
        recover(&self.dir(id)?).map(|_| ())
    }
    fn discard(&self, id: &str) -> Result<(), SessionError> {
        discard(&self.dir(id)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_store_meets_the_storage_contract() {
        let root = dir("contract");
        crate::contract::check(&FileStore::new(&root));
    }

    fn dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join("tf-session-tests").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }
    fn exchange(url: &str, body: &str, issued_by: Option<u64>) -> Event {
        Event::Exchange(Exchange {
            request_id: "1".into(), resource_type: "Fetch".into(), method: "POST".into(), url: url.into(), req_headers: Headers::new(), req_body: Some(body.into()),
            status: Some(200), res_headers: Headers::new(), mime: "application/json".into(), res_body: Some("{}".into()), body: BodyState::Captured,
            completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: Some(1010.0), issued_by,
        })
    }
    fn write(w: &mut SessionWriter, red: &mut Redactor, seq: u64, wall_ms: f64, mut event: Event) {
        if let Event::Exchange(e) = &mut event {
            red.exchange(e);
        }
        let sealed = red.seal(&Record { seq, wall_ms, event });
        w.append(&sealed).unwrap();
    }
    fn click(id: u64) -> Event {
        Event::Action(Action { id, action: ActionKind::Click, locators: vec![], value: None, secret: false, field_name: String::new(), url: "http://a.test/".into(), top_frame: true, ..Default::default() })
    }

    #[test]
    fn finalize_attributes_scrubs_and_publishes_atomically() {
        const LOW: &str = "correct horse battery staple";
        let d = dir("finalize");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        write(&mut w, &mut red, 1, 0.0, Event::Navigation { url: "http://a.test/".into() });
        write(&mut w, &mut red, 2, 1000.0, click(1));
        write(&mut w, &mut red, 3, 1001.0, exchange("http://a.test/api/note", &format!("{{\"comment\":\"{LOW}\"}}"), Some(1)));
        write(&mut w, &mut red, 4, 1100.0, click(2));
        write(&mut w, &mut red, 5, 1300.0, exchange("http://a.test/api/late", "{}", None));
        write(&mut w, &mut red, 6, 1400.0, exchange("http://a.test/api/login", &format!("{{\"password\":\"{LOW}\"}}"), None));

        // Before finalisation: the secret written before it was labelled is on disk, and the session is unusable.
        assert!(std::fs::read_to_string(d.join(PARTIAL)).unwrap().contains(LOW));
        assert!(matches!(load_session(&d), Err(SessionError::Quarantined(_))));
        assert!(quarantined(d.parent().unwrap()).contains(&d));

        let path = w.finalize(&mut red).unwrap();
        assert_eq!(path, d.join(FINAL));
        assert!(!d.join(PARTIAL).exists() && !d.join(TMP).exists());
        assert!(!std::fs::read_to_string(&path).unwrap().contains(LOW), "final scrub must remove it");

        let recs = load_session(&d).unwrap();
        assert_eq!(recs.len(), 6);
        let attr = |seq: u64| recs.iter().find_map(|r| match &r.event { Event::Exchange(e) if r.seq == seq => Some(e.attribution.clone()), _ => None }).unwrap();
        assert_eq!(attr(3).assertable_action(), Some(2));
        assert!(matches!(attr(5), Attribution::Ambiguous { ref candidates } if candidates.len() == 2), "ambiguity must survive finalisation: {:?}", attr(5));
        assert!(!quarantined(d.parent().unwrap()).contains(&d));
    }

    const LOW: &str = "correct horse battery staple";
    fn comment_then_login(w: &mut SessionWriter, red: &mut Redactor) {
        write(w, red, 1, 0.0, Event::Navigation { url: "http://a.test/".into() });
        write(w, red, 2, 1000.0, click(1));
        write(w, red, 3, 1001.0, exchange("http://a.test/api/note", &format!("{{\"comment\":\"{LOW}\"}}"), Some(1)));
        write(w, red, 4, 1400.0, exchange("http://a.test/api/login", &format!("{{\"password\":\"{LOW}\"}}"), None));
    }
    fn on_disk(d: &Path, name: &str) -> String {
        std::fs::read_to_string(d.join(name)).unwrap()
    }

    #[test]
    fn secret_named_after_it_was_written_is_scrubbed_from_the_partial_file() {
        let d = dir("rescrub");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        write(&mut w, &mut red, 1, 0.0, Event::Navigation { url: "http://a.test/".into() });
        assert!(!w.rescrub_if_due(&mut red), "nothing named yet: no rewrite");
        comment_then_login(&mut w, &mut red);
        assert!(on_disk(&d, PARTIAL).contains(LOW), "precondition: the comment was written in the clear");
        assert!(w.rescrub_if_due(&mut red));
        assert!(!on_disk(&d, PARTIAL).contains(LOW), "the partial file must be clean while still recording");
        assert!(!d.join(SCRUB_TMP).exists());
        assert!(!w.rescrub_if_due(&mut red), "nothing new: no second rewrite");

        // The writer keeps working on the replaced file, and the session finalises as usual.
        write(&mut w, &mut red, 6, 1500.0, click(2));
        assert_eq!(on_disk(&d, PARTIAL).lines().count(), 6);
        assert_eq!((w.records, w.rescrubs), (6, 1));
        w.finalize(&mut red).unwrap();
        assert_eq!(load_session(&d).unwrap().len(), 6);
    }

    #[test]
    fn rewrites_are_spaced_by_their_own_cost() {
        let d = dir("rescrub-throttle");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        comment_then_login(&mut w, &mut red);
        w.last_rescrub = (Instant::now(), Duration::from_secs(60)); // as if the last rewrite had taken a minute
        assert!(!w.rescrub_if_due(&mut red), "too soon");
        assert!(red.has_backlog(), "the work is postponed, not forgotten");
        w.last_rescrub = (Instant::now() - Duration::from_secs(601), Duration::from_secs(60));
        assert!(w.rescrub_if_due(&mut red));
    }

    #[test]
    fn recover_rebuilds_a_flagged_session_from_an_interrupted_recording() {
        let d = dir("recover");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        comment_then_login(&mut w, &mut red);
        w.rescrub_if_due(&mut red);
        std::fs::OpenOptions::new().append(true).open(d.join(PARTIAL)).unwrap().write_all(b"{\"seq\":5,\"wall_ms\":1.0,\"kind\":\"navig").unwrap();
        drop((w, red)); // the recorder dies: no finalisation, and its memory of secrets is gone
        assert!(matches!(load_session(&d), Err(SessionError::Quarantined(_))));

        let path = recover(&d).unwrap();
        assert_eq!(path, d.join(FINAL));
        assert!(!d.join(PARTIAL).exists() && !d.join(SCRUB_TMP).exists() && !d.join(TMP).exists());
        assert!(!on_disk(&d, FINAL).contains(LOW));
        let recs = load_session(&d).unwrap();
        assert_eq!(recs.len(), 6, "4 records, the torn fifth dropped, then the warning and the end");
        assert!(matches!(recs[4].event, Event::Warning { code: WarningCode::RecoveredSession, .. }));
        assert!(matches!(recs[5].event, Event::SessionEnded { reason: EndReason::Interrupted }));
        assert!(matches!(&recs[2].event, Event::Exchange(e) if e.attribution.assertable_action() == Some(2)), "attribution ran");
        assert!(matches!(recover(&d), Err(SessionError::NotQuarantined(_))), "a finished session is left alone");
    }

    /// The limit of recovery, demonstrated: the recorder died between naming a secret and scrubbing the file.
    /// The login record already holds a placeholder, so nothing left on disk says what the comment contains.
    #[test]
    fn gap_recovery_cannot_scrub_a_secret_the_dead_recorder_had_only_just_learned() {
        let d = dir("recover-gap");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        comment_then_login(&mut w, &mut red);
        drop((w, red)); // killed before `rescrub_if_due` ran
        recover(&d).unwrap();
        assert!(on_disk(&d, FINAL).contains(LOW), "if this fails the gap is closed: update DAY2.md");
        assert!(load_session(&d).unwrap().iter().any(|r| matches!(r.event, Event::Warning { code: WarningCode::RecoveredSession, .. })), "which is why a recovered session is flagged");
    }

    #[test]
    fn discard_deletes_interrupted_recordings_and_nothing_else() {
        let d = dir("discard");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        comment_then_login(&mut w, &mut red);
        drop(w);
        std::fs::write(d.join("notes.txt"), "mine").unwrap();
        discard(&d).unwrap();
        assert!(!d.join(PARTIAL).exists(), "the recording is gone");
        assert_eq!(on_disk(&d, "notes.txt"), "mine", "a file the recorder did not write is not touched");
        std::fs::remove_file(d.join("notes.txt")).unwrap();

        // An interrupted recording with nothing else in its directory: the directory goes too.
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        comment_then_login(&mut w, &mut red);
        drop(w);
        discard(&d).unwrap();
        assert!(!d.exists());

        // A finished session and a directory that is not a session are refused.
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        comment_then_login(&mut w, &mut red);
        w.finalize(&mut red).unwrap();
        assert!(matches!(discard(&d), Err(SessionError::NotQuarantined(_))));
        assert!(d.join(FINAL).exists());
        assert!(matches!(discard(d.parent().unwrap()), Err(SessionError::NotQuarantined(_))));
    }

    #[test]
    fn finalisation_settles_every_pending_action() {
        let d = dir("settle");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        let loc = Locator { kind: LocatorKind::Preferred, selector: "internal:testid=[data-testid=\"save\"s]".into(), code: "getByTestId('save')".into(), matches: 1, hits_target: true };
        let verified = Resolution::Verified { when: ResolvedWhen::AfterAction, resolve_ms: 61.0, queued_ms: 9.0 };
        let changed = Resolution::Unresolved { reason: "the page changed before the target could be verified".into() };
        write(&mut w, &mut red, 1, 0.0, click(1)); // result arrives later
        write(&mut w, &mut red, 2, 1.0, click(2)); // result arrives later: unresolved
        write(&mut w, &mut red, 3, 2.0, click(3)); // no result ever arrives
        write(&mut w, &mut red, 4, 3.0, Event::LocatorResolved { action_id: 2, locators: vec![], resolution: changed.clone() });
        write(&mut w, &mut red, 5, 4.0, Event::LocatorResolved { action_id: 1, locators: vec![loc.clone()], resolution: verified.clone() });
        w.finalize(&mut red).unwrap();
        let recs = load_session(&d).unwrap();
        let action = |i: usize| match &recs[i].event { Event::Action(a) => a.clone(), e => panic!("{e:?}") };
        assert_eq!((action(0).resolution, action(0).locator().cloned()), (verified, Some(loc)));
        assert_eq!((action(1).resolution, action(1).locator()), (changed, None));
        assert!(matches!(action(2).resolution, Resolution::Unresolved { ref reason } if reason.contains("recording ended")), "{:?}", action(2).resolution);
        assert_eq!(recs.len(), 5, "the result records stay as evidence");
    }

    #[test]
    fn torn_last_line_is_dropped_not_fatal() {
        let d = dir("torn");
        let (mut w, mut red) = (SessionWriter::create(&d).unwrap(), Redactor::new());
        write(&mut w, &mut red, 1, 0.0, Event::Navigation { url: "http://a.test/".into() });
        std::fs::OpenOptions::new().append(true).open(d.join(PARTIAL)).unwrap().write_all(b"{\"seq\":2,\"wall_ms\":1.0,\"kind\":\"navig").unwrap();
        w.finalize(&mut red).unwrap();
        assert_eq!(load_session(&d).unwrap().len(), 1);
    }

    #[test]
    fn load_session_rejects_what_is_not_a_finalised_session() {
        let d = dir("reject");
        assert!(matches!(load_session(&d), Err(SessionError::NotASession(_))));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(FINAL), "{\"seq\":1,\"wall_ms\":0.0,\"kind\":\"navigation\",\"url\":\"x\"}\nnot json\n").unwrap();
        assert!(matches!(load_session(&d), Err(SessionError::Corrupt { line: 2 })));
    }
}
