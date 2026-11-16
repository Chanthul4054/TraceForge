//! The SQLite backend: one database file, a row per session and a row per sealed record.
//!
//! Same contract as the file backend (`contract::check`), same finalisation and recovery (`steps`). What differs:
//!
//! * A session's state is a column (`partial` or `final`). Finalisation, recovery and deletion are each one
//!   transaction: a reader sees the session before or after, never in between, and a killed process leaves the
//!   session as it was.
//! * Replaced text must not linger in the file: `secure_delete` zeroes freed space, and the write-ahead log is
//!   emptied after every scrub. A secret removed from a record is removed from the database's bytes.
//! * Each sink and each call opens its own connection. Writers wait for each other (5 s); readers never wait.
use crate::steps::{rebuild, Finalizer};
use crate::{check_id, Session, SessionError, SessionSink, SessionStore};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tf_redact::{Redacted, Redactor};

/// Schema changes, oldest first. A database's `user_version` is how many of them it has had. Never edit an entry
/// that has shipped; add one.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE sessions (id TEXT PRIMARY KEY, state TEXT NOT NULL CHECK (state IN ('partial', 'final'))) WITHOUT ROWID;
    CREATE TABLE records (session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, n INTEGER NOT NULL, json TEXT NOT NULL, PRIMARY KEY (session_id, n)) WITHOUT ROWID;
"];

fn sql(e: rusqlite::Error) -> io::Error {
    io::Error::other(e)
}

fn open(path: &Path, migrations: &[&str]) -> io::Result<Connection> {
    let mut db = Connection::open(path).map_err(sql)?;
    db.busy_timeout(Duration::from_secs(5)).map_err(sql)?;
    // WAL: a reader never blocks the recorder. NORMAL: safe against a killed process, like the file backend's
    // unbuffered writes; the last moments can be lost to a power cut.
    db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA secure_delete = ON; PRAGMA foreign_keys = ON;").map_err(sql)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?; // two first openers: one waits
    let version: usize = tx.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(sql)?;
    if version > migrations.len() {
        return Err(io::Error::new(io::ErrorKind::Unsupported, format!("{} was written by a newer TraceForge (schema {version}; this version reads up to {})", path.display(), migrations.len())));
    }
    for (i, migration) in migrations.iter().enumerate().skip(version) {
        tx.execute_batch(migration).map_err(|e| io::Error::other(format!("migration {} of {} failed, nothing was changed: {e}", i + 1, path.display())))?;
    }
    tx.execute_batch(&format!("PRAGMA user_version = {}", migrations.len())).map_err(sql)?;
    tx.commit().map_err(sql)?;
    Ok(db)
}

fn state(db: &Connection, id: &str) -> io::Result<Option<String>> {
    db.query_row("SELECT state FROM sessions WHERE id = ?1", [id], |r| r.get(0)).optional().map_err(sql)
}
fn rows(db: &Connection, id: &str) -> io::Result<Vec<(i64, String)>> {
    let mut q = db.prepare("SELECT n, json FROM records WHERE session_id = ?1 ORDER BY n").map_err(sql)?;
    let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(sql)?.collect::<Result<_, _>>().map_err(sql)?;
    Ok(rows)
}
/// Nothing a scrub replaced may stay readable in the write-ahead log.
fn empty_log(db: &Connection) {
    let _ = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
}
/// The stored records become the session: attributed, sealed again, torn ones dropped, state `final`.
fn finalize_in(tx: &Transaction, id: &str, redactor: &mut Redactor) -> io::Result<()> {
    let stored = rows(tx, id)?;
    let plan = Finalizer::new(stored.iter().map(|r| r.1.clone()));
    for (n, json) in &stored {
        match plan.seal(json, redactor)? {
            Some(sealed) if sealed == *json => {}
            Some(sealed) => { tx.execute("UPDATE records SET json = ?3 WHERE session_id = ?1 AND n = ?2", params![id, n, sealed]).map_err(sql)?; }
            None => { tx.execute("DELETE FROM records WHERE session_id = ?1 AND n = ?2", params![id, n]).map_err(sql)?; }
        }
    }
    tx.execute("UPDATE sessions SET state = 'final' WHERE id = ?1", [id]).map_err(sql)?;
    Ok(())
}

pub struct SqliteSink {
    db: Connection,
    id: String,
    pub records: i64,
    /// Times stored records were rewritten because a secret was named after they had been stored.
    pub rescrubs: usize,
    /// When the last rewrite ended and how long it took: the next one waits ten times as long.
    last_rescrub: (Instant, Duration),
}
impl SessionSink for SqliteSink {
    /// One committed row per record: a killed recorder loses at most the record in flight.
    fn append(&mut self, record: &Redacted) -> io::Result<()> {
        self.db.prepare_cached("INSERT INTO records (session_id, n, json) VALUES (?1, ?2, ?3)").map_err(sql)?.execute(params![self.id, self.records + 1, record.as_str()]).map_err(sql)?;
        self.records += 1;
        Ok(())
    }
    /// Same rule as the file backend: only when the redactor has just learned a secret, and spaced by ten times
    /// the cost of the last rewrite. Never fatal.
    fn rescrub_if_due(&mut self, redactor: &mut Redactor) -> bool {
        if !redactor.has_backlog() || self.last_rescrub.0.elapsed() < self.last_rescrub.1 * 10 {
            return false;
        }
        let started = Instant::now();
        let rewrite = (|| -> io::Result<()> {
            let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
            for (n, json) in rows(&tx, &self.id)? {
                let clean = redactor.finalize(&json);
                if clean != json {
                    tx.execute("UPDATE records SET json = ?3 WHERE session_id = ?1 AND n = ?2", params![self.id, n, clean]).map_err(sql)?;
                }
            }
            tx.commit().map_err(sql)
        })();
        empty_log(&self.db);
        self.last_rescrub = (Instant::now(), started.elapsed());
        if rewrite.is_ok() {
            redactor.take_backlog();
            self.rescrubs += 1;
        }
        rewrite.is_ok()
    }
    fn finalize(mut self, redactor: &mut Redactor) -> io::Result<()> {
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
        finalize_in(&tx, &self.id, redactor)?; // on error the transaction is dropped: the session stays quarantined, untouched
        tx.commit().map_err(sql)?;
        empty_log(&self.db);
        Ok(())
    }
}

/// The SQLite backend as a `SessionStore`: `path` is the database file, created on first use.
pub struct SqliteStore {
    path: PathBuf,
}
impl SqliteStore {
    pub fn new(path: impl Into<PathBuf>) -> SqliteStore {
        SqliteStore { path: path.into() }
    }
    fn db(&self) -> Result<Connection, SessionError> {
        open(&self.path, MIGRATIONS).map_err(SessionError::Io)
    }
    /// For error messages: there is no directory per session here.
    fn name(&self, id: &str) -> PathBuf {
        self.path.join(id)
    }
    /// The session must be an interrupted recording; anything else is left alone.
    fn interrupted(&self, db: &Connection, id: &str) -> Result<(), SessionError> {
        match state(db, id).map_err(SessionError::Io)?.as_deref() {
            Some("partial") => Ok(()),
            _ => Err(SessionError::NotQuarantined(self.name(id))),
        }
    }
}
impl SessionStore for SqliteStore {
    type Sink = SqliteSink;
    fn create(&self, id: &str) -> Result<SqliteSink, SessionError> {
        check_id(id)?;
        let db = self.db()?;
        // A second session under an existing id would mix two recordings: refused.
        match db.execute("INSERT INTO sessions (id, state) VALUES (?1, 'partial')", [id]) {
            Ok(_) => Ok(SqliteSink { db, id: id.to_string(), records: 0, rescrubs: 0, last_rescrub: (Instant::now(), Duration::ZERO) }),
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Err(SessionError::Io(io::Error::new(io::ErrorKind::AlreadyExists, format!("a session named {id:?} already exists")))),
            Err(e) => Err(SessionError::Io(sql(e))),
        }
    }
    fn load(&self, id: &str) -> Result<Session, SessionError> {
        check_id(id)?;
        let mut db = self.db()?;
        let tx = db.transaction().map_err(|e| SessionError::Io(sql(e)))?; // one snapshot for state and records
        match state(&tx, id).map_err(SessionError::Io)?.as_deref() {
            Some("final") => {}
            Some(_) => return Err(SessionError::Quarantined(self.name(id))),
            None => return Err(SessionError::NotASession(self.name(id))),
        }
        let records = rows(&tx, id).map_err(SessionError::Io)?.iter().enumerate().map(|(i, (_, json))| serde_json::from_str(json).map_err(|_| SessionError::Corrupt { line: i + 1 })).collect::<Result<_, _>>()?;
        Ok(Session { id: id.to_string(), records })
    }
    fn quarantined(&self) -> Vec<String> {
        let Ok(db) = self.db() else { return vec![] };
        let Ok(mut q) = db.prepare("SELECT id FROM sessions WHERE state = 'partial' ORDER BY id") else { return vec![] };
        let ids = q.query_map([], |r| r.get(0)).map(|rows| rows.flatten().collect()).unwrap_or_default();
        ids
    }
    fn recover(&self, id: &str) -> Result<(), SessionError> {
        check_id(id)?;
        let mut db = self.db()?;
        let done = (|| -> io::Result<Result<(), SessionError>> {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
            if let Err(e) = self.interrupted(&tx, id) {
                return Ok(Err(e));
            }
            let stored = rows(&tx, id)?;
            let mut rebuilt: Vec<String> = Vec::new();
            let mut redactor = rebuild(|| Ok(stored.iter().map(|r| r.1.clone())), |line| { rebuilt.push(line.to_string()); Ok(()) })?;
            tx.execute("DELETE FROM records WHERE session_id = ?1", [id]).map_err(sql)?;
            for (n, json) in rebuilt.iter().enumerate() {
                tx.execute("INSERT INTO records (session_id, n, json) VALUES (?1, ?2, ?3)", params![id, n as i64 + 1, json]).map_err(sql)?;
            }
            finalize_in(&tx, id, &mut redactor)?;
            tx.commit().map_err(sql)?;
            Ok(Ok(()))
        })()
        .map_err(SessionError::Io)?;
        empty_log(&db);
        done
    }
    fn discard(&self, id: &str) -> Result<(), SessionError> {
        check_id(id)?;
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e| SessionError::Io(sql(e)))?;
        self.interrupted(&tx, id)?;
        tx.execute("DELETE FROM sessions WHERE id = ?1", [id]).map_err(|e| SessionError::Io(sql(e)))?; // its records go with it
        tx.commit().map_err(|e| SessionError::Io(sql(e)))?;
        empty_log(&db);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::FileStore;
    use tf_model::*;

    const SECRET: &str = "correct horse battery staple";

    fn path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("tf-sqlite-tests").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("sessions.db")
    }
    fn exchange(seq: u64, url: &str, body: &str) -> Record {
        Record { seq, wall_ms: seq as f64 * 10.0, event: Event::Exchange(Exchange {
            request_id: seq.to_string(), resource_type: "Fetch".into(), method: "POST".into(), url: url.into(), req_headers: Headers::new(), req_body: Some(body.into()),
            status: Some(200), res_headers: Headers::new(), mime: "application/json".into(), res_body: Some("{}".into()), body: BodyState::Captured,
            completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: None, issued_by: None,
        }) }
    }
    fn append(sink: &mut impl SessionSink, red: &mut Redactor, mut r: Record) {
        red.event(&mut r.event);
        sink.append(&red.seal(&r)).unwrap();
    }
    /// Every byte SQLite keeps for this database: the file, its write-ahead log, its index.
    fn on_disk(db: &Path) -> Vec<u8> {
        ["", "-wal", "-shm"].iter().flat_map(|ext| std::fs::read(format!("{}{ext}", db.display())).unwrap_or_default()).collect()
    }
    fn holds(bytes: &[u8], needle: &str) -> bool {
        bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    #[test]
    fn sqlite_store_meets_the_storage_contract() {
        crate::contract::check(&SqliteStore::new(path("contract")));
    }

    /// The same session through both backends comes out equal, and a session kept as files moves into the
    /// database through the contract alone.
    #[test]
    fn both_backends_hold_the_same_session_and_files_can_be_brought_in() {
        let db = path("compat");
        let (files, sqlite) = (FileStore::new(db.parent().unwrap().join("files")), SqliteStore::new(&db));
        fn record(store: &impl SessionStore) {
            let (mut sink, mut red) = (store.create("s").unwrap(), Redactor::new());
            let click = |id| Event::Action(Action { id, url: "http://a.test/".into(), top_frame: true, ..Default::default() });
            append(&mut sink, &mut red, Record { seq: 1, wall_ms: 0.0, event: Event::Navigation { url: "http://a.test/".into() } });
            append(&mut sink, &mut red, Record { seq: 2, wall_ms: 5.0, event: click(1) });
            for seq in 3..40 {
                let mut r = exchange(seq, &format!("http://a.test/api/x?token=tok_{seq}_Zq81LmNp04XyTv"), &format!("{{\"comment\":\"{SECRET}\",\"n\":{seq}}}"));
                if let Event::Exchange(e) = &mut r.event { e.issued_by = (seq == 3).then_some(1); }
                append(&mut sink, &mut red, r);
            }
            append(&mut sink, &mut red, exchange(40, "http://a.test/api/login", &format!("{{\"password\":\"{SECRET}\"}}")));
            append(&mut sink, &mut red, Record { seq: 41, wall_ms: 500.0, event: Event::SessionEnded { reason: EndReason::Stopped } });
            sink.finalize(&mut red).unwrap();
        }
        record(&files);
        record(&sqlite);
        let (a, b) = (files.load("s").unwrap(), sqlite.load("s").unwrap());
        assert_eq!(a, b, "the backend does not show in the session");
        assert!(a.records.len() == 41 && !serde_json::to_string(&a.records).unwrap().contains(SECRET));

        let imported = SqliteStore::new(db.parent().unwrap().join("imported.db"));
        crate::copy(&files, &imported, "s").unwrap();
        assert_eq!(imported.load("s").unwrap(), a, "a file session copied in is the same session");
        crate::copy(&sqlite, &FileStore::new(db.parent().unwrap().join("exported")), "s").unwrap();
        assert_eq!(FileStore::new(db.parent().unwrap().join("exported")).load("s").unwrap(), a, "and back out");
        assert!(matches!(crate::copy(&files, &imported, "s"), Err(SessionError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists), "an existing session is not overwritten");
    }

    /// A secret that was stored in the clear and scrubbed later must be gone from the database's bytes, not only
    /// from what a query returns.
    #[test]
    fn a_scrubbed_secret_is_not_left_in_the_database_file() {
        let db = path("scrub");
        let store = SqliteStore::new(&db);
        let (mut sink, mut red) = (store.create("s").unwrap(), Redactor::new());
        for seq in 1..=200 {
            append(&mut sink, &mut red, exchange(seq, "http://a.test/api/note", &format!("{{\"comment\":\"{SECRET}\",\"pad\":\"{}\"}}", "x".repeat(seq as usize * 7 % 900))));
        }
        assert!(holds(&on_disk(&db), SECRET), "nothing has named it yet: it is stored as it came");
        append(&mut sink, &mut red, exchange(201, "http://a.test/api/login", &format!("{{\"password\":\"{SECRET}\"}}")));
        assert!(sink.rescrub_if_due(&mut red) && sink.rescrubs == 1);
        assert!(!holds(&on_disk(&db), SECRET), "scrubbed while recording: not in the file, not in its log");
        drop(sink);
        // A second session where the scrub happens only at finalisation.
        let (mut sink, mut red) = (store.create("t").unwrap(), Redactor::new());
        append(&mut sink, &mut red, exchange(1, "http://a.test/api/note", &format!("{{\"comment\":\"{SECRET}\"}}")));
        append(&mut sink, &mut red, exchange(2, "http://a.test/api/login", &format!("{{\"password\":\"{SECRET}\"}}")));
        assert!(holds(&on_disk(&db), SECRET));
        sink.finalize(&mut red).unwrap();
        assert!(!holds(&on_disk(&db), SECRET), "after finalisation");
        // A discarded recording takes its bytes with it.
        let (mut sink, mut red) = (store.create("u").unwrap(), Redactor::new());
        append(&mut sink, &mut red, exchange(1, "http://a.test/api/note", "{\"comment\":\"only in the discarded one: zebra-quartz\"}"));
        drop(sink);
        assert!(holds(&on_disk(&db), "zebra-quartz"));
        store.discard("u").unwrap();
        assert!(!holds(&on_disk(&db), "zebra-quartz"), "after discard");
    }

    /// Run by `survives_a_killed_writer_and_a_restart` in another process, which is then killed mid-recording.
    #[test]
    fn child_writer_that_dies() {
        let Ok(db) = std::env::var("TF_SQLITE_CHILD") else { return };
        let store = SqliteStore::new(db);
        let (mut sink, mut red) = (store.create("kept").unwrap(), Redactor::new());
        for seq in 1..=50 {
            append(&mut sink, &mut red, exchange(seq, "http://a.test/api/x", "{}"));
        }
        sink.finalize(&mut red).unwrap();
        let (mut sink, mut red) = (store.create("killed").unwrap(), Redactor::new());
        for seq in 1..=500 {
            append(&mut sink, &mut red, exchange(seq, "http://a.test/api/x", "{}"));
        }
        std::process::abort(); // no destructor, no commit of anything pending, the connection never closed
    }

    #[test]
    fn survives_a_killed_writer_and_a_restart() {
        let db = path("killed");
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "sqlite::tests::child_writer_that_dies", "--test-threads=1"]).env("TF_SQLITE_CHILD", &db).output().unwrap();
        assert!(!out.status.success(), "the child was meant to die");
        // This process never had the database open: everything below comes from the disk.
        let store = SqliteStore::new(&db);
        assert_eq!(store.load("kept").unwrap().records.len(), 50, "a finalised session is there after the crash");
        assert!(matches!(store.load("killed"), Err(SessionError::Quarantined(_))));
        assert_eq!(store.quarantined(), vec!["killed".to_string()]);
        assert!(matches!(store.create("killed"), Err(SessionError::Io(_))), "its name is not reused while it waits");
        store.recover("killed").unwrap();
        let s = store.load("killed").unwrap();
        assert_eq!((s.records.len(), s.is_recovered(), s.end_reason()), (502, true, Some(EndReason::Interrupted)), "every record the dead recorder had appended is there");
        assert_eq!(s.records.iter().map(|r| r.seq).collect::<Vec<_>>(), (1..=502).collect::<Vec<_>>());
        assert!(store.quarantined().is_empty());
    }

    /// What a torn write looks like in the file backend cannot happen here (a row is whole or absent), but a row
    /// that does not parse is treated the same way: dropped at finalisation, never fatal. And a finalisation
    /// that fails changes nothing.
    #[test]
    fn a_damaged_row_is_dropped_and_a_failed_finalisation_changes_nothing() {
        let db = path("damaged");
        let store = SqliteStore::new(&db);
        let (mut sink, mut red) = (store.create("s").unwrap(), Redactor::new());
        append(&mut sink, &mut red, exchange(1, "http://a.test/api/x", "{}"));
        sink.db.execute("INSERT INTO records (session_id, n, json) VALUES ('s', 2, '{\"seq\":2,\"wall_')", []).unwrap();
        sink.records = 2;
        append(&mut sink, &mut red, exchange(3, "http://a.test/api/y", "{}"));
        // A transaction that is abandoned, as a killed finalisation would be.
        {
            let tx = sink.db.transaction().unwrap();
            finalize_in(&tx, "s", &mut red).unwrap();
        }
        assert!(matches!(store.load("s"), Err(SessionError::Quarantined(_))), "not published");
        assert_eq!(rows(&sink.db, "s").unwrap().len(), 3, "and nothing removed");
        sink.finalize(&mut red).unwrap();
        assert_eq!(store.load("s").unwrap().records.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![1, 3]);
    }

    #[test]
    fn schema_migrations() {
        let db = path("migrate");
        drop(open(&db, MIGRATIONS).unwrap());
        let version = |db: &Path| -> i64 { Connection::open(db).unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap() };
        assert_eq!(version(&db), MIGRATIONS.len() as i64);

        // A database made by this version, holding a session, opened by a later version with one more change.
        let store = SqliteStore::new(&db);
        let (mut sink, mut red) = (store.create("old").unwrap(), Redactor::new());
        append(&mut sink, &mut red, exchange(1, "http://a.test/api/x", "{}"));
        sink.finalize(&mut red).unwrap();
        let before = store.load("old").unwrap();
        let later = [MIGRATIONS[0], "ALTER TABLE sessions ADD COLUMN label TEXT; CREATE INDEX sessions_by_state ON sessions(state);"];
        let conn = open(&db, &later).unwrap();
        assert_eq!(version(&db), 2);
        assert_eq!(conn.query_row("SELECT count(*) FROM sessions WHERE label IS NULL", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "existing rows are kept");
        drop(conn);
        drop(open(&db, &later).unwrap()); // again: nothing to do, nothing breaks
        assert_eq!(version(&db), 2);

        // This version meets that newer database: refused, by name, and left exactly as it was.
        let bytes = std::fs::read(&db).unwrap();
        let err = store.load("old").unwrap_err().to_string();
        assert!(err.contains("newer TraceForge") && err.contains("schema 2"), "{err}");
        assert!(matches!(store.create("new"), Err(SessionError::Io(_))) && store.quarantined().is_empty());
        assert_eq!(std::fs::read(&db).unwrap(), bytes);
        // The newer version still reads the session, unchanged.
        let conn = open(&db, &later).unwrap();
        assert_eq!(rows(&conn, "old").unwrap().len(), before.records.len());

        // A change that fails half way leaves the schema and its version alone.
        let broken = [later[0], later[1], "CREATE TABLE extra (x); INSERT INTO no_such_table VALUES (1);"];
        let err = open(&db, &broken).unwrap_err().to_string();
        assert!(err.contains("migration 3") && err.contains("nothing was changed"), "{err}");
        assert_eq!(version(&db), 2);
        assert_eq!(conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'extra'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    /// Four recorders and a reader on one database at the same time, each with its own connection.
    #[test]
    fn concurrent_writers_and_readers() {
        let db = path("concurrent");
        let store = SqliteStore::new(&db);
        let (mut sink, mut red) = (store.create("done").unwrap(), Redactor::new());
        for seq in 1..=100 {
            append(&mut sink, &mut red, exchange(seq, "http://a.test/api/x", "{}"));
        }
        sink.finalize(&mut red).unwrap();
        std::thread::scope(|scope| {
            let writers: Vec<_> = (0..4).map(|w| {
                let db = db.clone();
                scope.spawn(move || {
                    let (mut sink, mut red) = (SqliteStore::new(db).create(&format!("w{w}")).unwrap(), Redactor::new());
                    for seq in 1..=300 {
                        append(&mut sink, &mut red, exchange(seq, &format!("http://a.test/api/w{w}"), &format!("{{\"n\":{seq}}}")));
                    }
                    sink.finalize(&mut red).unwrap();
                })
            }).collect();
            let reader = scope.spawn(|| {
                let store = SqliteStore::new(&db);
                let mut reads = 0;
                while store.load("w0").is_err() || !store.quarantined().is_empty() {
                    assert_eq!(store.load("done").unwrap().records.len(), 100, "a finished session reads the same while others are written");
                    reads += 1;
                }
                reads
            });
            writers.into_iter().for_each(|w| w.join().unwrap());
            assert!(reader.join().unwrap() > 0);
        });
        for w in 0..4 {
            let s = store.load(&format!("w{w}")).unwrap();
            assert_eq!(s.records.iter().map(|r| r.seq).collect::<Vec<_>>(), (1..=300).collect::<Vec<_>>(), "w{w}: nothing lost, nothing mixed, in order");
            assert!(s.records.iter().all(|r| matches!(&r.event, Event::Exchange(e) if e.url.ends_with(&format!("/w{w}")))));
        }
        assert!(matches!(store.create("w1"), Err(SessionError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists));
    }

    #[test]
    fn large_session() {
        let db = path("large");
        let store = SqliteStore::new(&db);
        let (mut sink, mut red) = (store.create("big").unwrap(), Redactor::new());
        let body = format!("{{\"pad\":\"{}\"}}", "y".repeat(4000));
        for seq in 1..=5000 {
            sink.append(&red.seal(&exchange(seq, "http://a.test/api/x", &body))).unwrap();
        }
        sink.finalize(&mut red).unwrap();
        let s = store.load("big").unwrap();
        assert_eq!(s.records.len(), 5000);
        assert!(s.records.iter().enumerate().all(|(i, r)| r.seq == i as u64 + 1));
        assert!(std::fs::metadata(&db).unwrap().len() > 20_000_000, "5,000 records of 4 KB are in one file");
    }

    /// A measurement, not a test of a budget. Release build:
    /// `cargo test -p tf-store --release storage_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn storage_cost_file_against_sqlite() {
        fn run<S: SessionStore>(name: &str, store: &S, n: u64, size: impl Fn() -> u64) {
            let body = format!("{{\"pad\":\"{}\"}}", "z".repeat(2000));
            let sealed: Vec<Redacted> = { let mut red = Redactor::new(); (1..=n).map(|seq| red.seal(&exchange(seq, "http://a.test/api/x", &body))).collect() };
            let (mut sink, mut red) = (store.create("s").unwrap(), Redactor::new());
            let t = Instant::now();
            for r in &sealed {
                sink.append(r).unwrap();
            }
            let append = t.elapsed();
            let t = Instant::now();
            sink.finalize(&mut red).unwrap();
            let finalize = t.elapsed();
            let t = Instant::now();
            assert_eq!(store.load("s").unwrap().records.len() as u64, n);
            let load = t.elapsed();
            println!("{name:<7} {n:>6} records: append {:>7.1} ms ({:>5.1} us each), finalise {:>7.1} ms, load {:>7.1} ms, {:>6.1} MB on disk", append.as_secs_f64() * 1e3, append.as_secs_f64() * 1e6 / n as f64, finalize.as_secs_f64() * 1e3, load.as_secs_f64() * 1e3, size() as f64 / 1e6);
        }
        for n in [100, 1_000, 10_000, 50_000] {
            let db = path(&format!("cost-{n}"));
            let dir = db.parent().unwrap().join("files");
            run("file", &FileStore::new(&dir), n, || std::fs::metadata(dir.join("s").join(crate::file::FINAL)).unwrap().len());
            run("sqlite", &SqliteStore::new(&db), n, || std::fs::metadata(&db).unwrap().len());
        }
    }
}
