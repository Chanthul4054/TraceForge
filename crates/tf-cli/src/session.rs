//! Session files on disk (Day 1 format: NDJSON; SQLite arrives with tf-store).
//!
//! While recording, records go to `session.partial.ndjson`. They are already redacted when written.
//! `session.ndjson` appears only after finalisation: attribution, then a second redaction pass with every
//! secret learned during the session. A directory with only the partial file is a quarantined session:
//! `load_session` refuses it, so nothing downstream can use or export it by accident.
use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use tf_model::*;
use tf_redact::{Redacted, Redactor};

pub const PARTIAL: &str = "session.partial.ndjson";
pub const FINAL: &str = "session.ndjson";
const TMP: &str = "session.ndjson.tmp";

pub struct SessionWriter {
    dir: PathBuf,
    file: File,
    pub records: usize,
}

impl SessionWriter {
    pub fn create(dir: &Path) -> io::Result<SessionWriter> {
        std::fs::create_dir_all(dir)?;
        Ok(SessionWriter { dir: dir.to_path_buf(), file: File::create(dir.join(PARTIAL))?, records: 0 })
    }

    /// The only way onto disk: a record that has been through the redactor.
    /// One unbuffered write per record, so a killed recorder loses at most the record in flight.
    pub fn append(&mut self, r: &Redacted) -> io::Result<()> {
        let mut line = Vec::with_capacity(r.as_str().len() + 1);
        line.extend_from_slice(r.as_str().as_bytes());
        line.push(b'\n');
        self.file.write_all(&line)?;
        self.records += 1;
        Ok(())
    }

    /// Turn the partial file into the session file. Two streaming passes, so a long session is never
    /// held in memory with its bodies.
    pub fn finalize(self, redactor: &mut Redactor) -> io::Result<PathBuf> {
        let SessionWriter { dir, file, .. } = self;
        drop(file);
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

#[derive(Debug)]
pub enum SessionError {
    /// The recording was interrupted before its final redaction pass. Not usable, not exportable.
    Quarantined(PathBuf),
    NotASession(PathBuf),
    Io(io::Error),
    Corrupt { line: usize },
}
impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Quarantined(p) => write!(f, "{} was interrupted before it was finalised; it is quarantined and cannot be used or exported", p.display()),
            SessionError::NotASession(p) => write!(f, "{} is not a session directory", p.display()),
            SessionError::Io(e) => write!(f, "{e}"),
            SessionError::Corrupt { line } => write!(f, "session file is corrupt at line {line}"),
        }
    }
}
impl std::error::Error for SessionError {}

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
    std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|d| d.join(PARTIAL).exists() && !d.join(FINAL).exists()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        Event::Action(Action { id, action: ActionKind::Click, locators: vec![], value: None, secret: false, field_name: String::new(), url: "http://a.test/".into(), top_frame: true })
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
