//! `record` end to end against a real Chrome and the test app. Evidence for increment 6:
//! A9 (seeded-secret scan through the production writer), A21, A24, A25, and the quarantine rule.
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tf_capture::browser::chrome_path;
use tf_capture::testkit::{pid_alive, seeds, suspend, temp_root, Page, Server};
use tf_model::*;
use tf_redact::{b64, pct};
use traceforge::record::{record, Live, RecordOptions};
use traceforge::session::{load_session, SessionError, FINAL, PARTIAL};

static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

fn opts(server: &Server, data_dir: &Path) -> RecordOptions {
    RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", data_dir: data_dir.to_path_buf(), limits: Default::default(), write_delay: Duration::ZERO }
}
async fn page(live: &Live) -> Page {
    let p = Page { cdp: live.cdp.clone(), session: live.page.clone() };
    p.wait_for("location.pathname==='/' && document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
    p
}
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { files(&p, out) } else { out.push(p) }
    }
}
/// Every (file, secret, encoding) under `dir` where a secret appears raw, URL-encoded or base64-encoded.
fn scan(dir: &Path, secrets: &[(String, String)]) -> Vec<String> {
    let mut fs = Vec::new();
    files(dir, &mut fs);
    let mut hits = Vec::new();
    for f in &fs {
        let Ok(bytes) = std::fs::read(f) else { continue };
        for (label, v) in secrets {
            for (enc, needle) in [("raw", v.clone()), ("url-encoded", pct(v)), ("base64", b64(v))] {
                if bytes.windows(needle.len()).any(|w| w == needle.as_bytes()) {
                    hits.push(format!("{label} ({enc}) in {}", f.file_name().unwrap().to_string_lossy()));
                }
            }
        }
    }
    hits
}

/// A9: the seeded secrets pass through the browser, and none reaches disk at any point:
/// not in the partial file while recording, not in the finalised session.
#[tokio::test(flavor = "multi_thread")]
async fn recorded_session_contains_no_seeded_secret_at_any_point() {
    let _g = GATE.acquire().await.unwrap();
    let server = Server::start(4471);
    let data = temp_root("rec-secrets");
    let secrets = seeds();
    let password = secrets.iter().find(|(k, _)| k == "password").unwrap().1.clone();
    let during: Arc<Mutex<(Vec<String>, usize)>> = Arc::default();
    let (d, s) = (during.clone(), secrets.clone());

    let o = record(opts(&server, &data), |live| async move {
        let p = page(&live).await;
        p.type_into("#username", "demo").await;
        p.type_into("#password", &password).await;
        p.click("[data-testid=signin]").await;
        p.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('Signed in')").await;
        p.click("[data-testid=load]").await;
        p.wait_for("document.querySelector('[data-testid=out]').textContent.includes('items:')").await;
        p.type_into("#item", "Widget").await;
        p.click("[data-testid=add]").await;
        p.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('Added')").await;
        p.eval("window.__old = 1").await;
        p.click("#to2").await;
        p.wait_for("!window.__old && document.readyState==='complete'").await;
        p.click("[data-testid=echo]").await; // echoes the session cookie in a note, the token in base64, the refresh token in a URL
        p.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('echo:')").await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        // Mid-recording: scan what is on disk right now.
        let partial = std::fs::read_to_string(live.session_dir.join(PARTIAL)).unwrap();
        *d.lock().unwrap() = (scan(&live.session_dir, &s), partial.lines().count());
    })
    .await
    .unwrap();

    let (hits_during, lines_during) = during.lock().unwrap().clone();
    let hits_after = scan(&data, &secrets);
    let text = std::fs::read_to_string(&o.session_file).unwrap();
    println!("A9: {} records; {} distinct secret values replaced; {} placeholders on disk; hits while recording {:?} ({} lines scanned); hits after {:?}",
        o.records, o.secrets_replaced, text.matches("{{secret:").count(), hits_during, lines_during, hits_after);
    assert!(lines_during > 10, "the mid-recording scan must have had something to scan");
    assert!(hits_during.is_empty() && hits_after.is_empty());

    // Not vacuous: all six seeded secrets went through, each replaced by a placeholder.
    assert!(o.secrets_replaced >= 6);
    let recs = load_session(&o.session_dir).unwrap();
    assert_eq!(recs.len(), o.records);
    let ex = |needle: &str| recs.iter().find_map(|r| match &r.event { Event::Exchange(e) if e.url.contains(needle) => Some(e), _ => None }).unwrap();
    let login = ex("/api/login");
    assert!(login.req_body.as_deref().unwrap().contains("\"password\":\"{{secret:") && login.req_body.as_deref().unwrap().contains("\"username\":\"demo\""));
    for field in ["token", "refreshToken", "apiKey"] {
        assert!(login.res_body.as_deref().unwrap().contains(&format!("\"{field}\":\"{{{{secret:")), "{field} not replaced: {:?}", login.res_body);
    }
    assert!(login.res_headers["set-cookie"].starts_with("sid={{secret:") && login.res_headers["x-csrf-token"].starts_with("{{secret:"));
    assert!(ex("/api/items?cause=load").req_headers["authorization"].starts_with("Bearer {{secret:"));
    assert!(ex("api_key=").url.contains("api_key={{secret:"));
    let echo = ex("/api/echo").res_body.clone().unwrap();
    assert!(echo.contains("session {{secret:") && echo.contains("access_token={{secret:"), "{echo}");
    let pw = recs.iter().find_map(|r| match &r.event { Event::Action(a) if a.field_name == "password" => Some(a), _ => None }).unwrap();
    assert!(pw.secret && pw.value.is_none());

    // The finalised session is the only artifact, it is attributed, and ambiguity survived finalisation.
    let mut left = Vec::new();
    files(&o.session_dir, &mut left);
    assert_eq!(left, vec![o.session_dir.join(FINAL)]);
    let api: Vec<&Exchange> = recs.iter().filter_map(|r| match &r.event { Event::Exchange(e) if e.resource_type == "Fetch" => Some(e), _ => None }).collect();
    assert!(api.iter().all(|e| e.attribution != Attribution::Unanalyzed));
    assert!(login.attribution.assertable_action().is_some());
    assert!(api.iter().any(|e| matches!(&e.attribution, Attribution::Ambiguous { candidates } if candidates.len() >= 2)), "ambiguous attributions must be preserved, not resolved");
    assert!(matches!(recs.last().unwrap().event, Event::SessionEnded { reason: EndReason::Stopped }));
    // Every action in a finalised session has its locator result: verified, or unresolved with a reason.
    let actions: Vec<&Action> = recs.iter().filter_map(|r| match &r.event { Event::Action(a) => Some(a), _ => None }).collect();
    assert!(!actions.is_empty() && actions.iter().all(|a| a.resolution != Resolution::Pending && a.target.is_some()), "{:?}", actions.iter().map(|a| &a.resolution).collect::<Vec<_>>());
    assert!(actions.iter().all(|a| a.locator().is_some() == matches!(a.resolution, Resolution::Verified { .. })));
    println!("locators in the finalised session: {:?}", actions.iter().map(|a| match &a.resolution { Resolution::Verified { when, .. } => format!("{when:?}"), Resolution::Unresolved { reason } => format!("unresolved ({reason})"), Resolution::Pending => "pending".into() }).collect::<Vec<_>>());
    assert_eq!(std::fs::read_dir(data.join("profiles")).unwrap().count(), 0, "browser profile must be gone");
}

/// A25: a secret that reaches disk before anything labels it is removed by finalisation.
#[tokio::test(flavor = "multi_thread")]
async fn final_scrub_removes_a_secret_written_before_it_was_labelled() {
    const LOW: &str = "correct horse battery staple";
    let _g = GATE.acquire().await.unwrap();
    let server = Server::start(4472);
    let data = temp_root("rec-scrub");
    let seen_before: Arc<Mutex<Option<bool>>> = Arc::default();
    let sb = seen_before.clone();
    let o = record(opts(&server, &data), |live| async move {
        let p = page(&live).await;
        let post = |field: &'static str| format!("fetch('/api/reflect', {{ method: 'POST', headers: {{ 'content-type': 'application/json' }}, body: JSON.stringify({{ {field}: '{LOW}' }}) }}).then(r => r.text())");
        p.eval(&post("comment")).await; // plain words in an unnamed field: nothing can recognise it yet
        tokio::time::sleep(Duration::from_millis(700)).await;
        *sb.lock().unwrap() = Some(std::fs::read_to_string(live.session_dir.join(PARTIAL)).unwrap().contains(LOW));
        p.eval(&post("password")).await; // now it is named
        tokio::time::sleep(Duration::from_millis(700)).await;
        // Day 2: the partial file is scrubbed as soon as the secret is named, not only at finalisation.
        assert!(!std::fs::read_to_string(live.session_dir.join(PARTIAL)).unwrap().contains(LOW), "still on disk while recording, after it was named");
    })
    .await
    .unwrap();
    assert_eq!(*seen_before.lock().unwrap(), Some(true), "precondition: the unlabelled secret was on disk before anything named it (this is the documented gap)");
    let text = std::fs::read_to_string(&o.session_file).unwrap();
    assert!(!text.contains(LOW), "final scrub must remove it from the portable artifact");
    assert!(text.contains("comment") && load_session(&o.session_dir).is_ok());
    println!("A25: unlabelled secret was in the partial file while recording, absent from the finalised session");
}

/// A21: frozen browser. The recording ends by itself, the session is valid, nothing is left running.
#[tokio::test(flavor = "multi_thread")]
async fn hung_browser_ends_the_recording_with_a_valid_session() {
    let _g = GATE.acquire().await.unwrap();
    let server = Server::start(4473);
    let data = temp_root("rec-hung");
    let frozen: Arc<Mutex<Option<(Instant, u32)>>> = Arc::default();
    let f = frozen.clone();
    let o = record(opts(&server, &data), |live| async move {
        let p = page(&live).await;
        p.click("[data-testid=burst]").await;
        p.wait_for("window.__burstMs").await;
        suspend(live.browser_pid);
        *f.lock().unwrap() = Some((Instant::now(), live.browser_pid));
        std::future::pending::<()>().await // the user does nothing; the recorder must notice on its own
    })
    .await
    .unwrap();
    let (at, pid) = frozen.lock().unwrap().unwrap();
    let took = at.elapsed();
    println!("A21: recording ended {:?} after the browser froze; reason {:?}; {} records", took, o.reason, o.records);
    assert_eq!(o.reason, EndReason::BrowserUnresponsive);
    assert!(took < Duration::from_secs(15), "{took:?}");
    assert!(!pid_alive(pid));
    let recs = load_session(&o.session_dir).expect("session must be valid");
    assert!(matches!(recs.last().unwrap().event, Event::SessionEnded { reason: EndReason::BrowserUnresponsive }));
    assert_eq!(recs.iter().filter(|r| matches!(&r.event, Event::Exchange(e) if e.url.contains("/api/blob") && e.body == BodyState::Captured)).count(), 40);
    assert_eq!(std::fs::read_dir(data.join("profiles")).unwrap().count(), 0);
}

fn traceforge(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_traceforge"));
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

/// A24 + quarantine, through the real binary: kill the recorder, check nothing usable or sensitive is left,
/// then check the next start cleans up and says so.
#[tokio::test(flavor = "multi_thread")]
async fn killed_recorder_leaves_a_quarantined_session_and_the_next_start_cleans_up() {
    let _g = GATE.acquire().await.unwrap();
    let server = Server::start(4474);
    let data = temp_root("rec-kill");
    let (url, out) = (server.url() + "/", data.to_string_lossy().into_owned());

    let mut child = traceforge(&["record", &url, "--out", &out, "--headless", "--duration", "120"]).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok);
    let pid: u32 = lines.find_map(|l| l.split("browser pid ").nth(1).and_then(|r| r.trim_end_matches(')').parse().ok())).expect("no browser pid line");
    let session = PathBuf::from(lines.find_map(|l| l.strip_prefix("session directory: ").map(String::from)).expect("no session directory line"));
    // Let it record the app's polling for a while.
    let start = Instant::now();
    while std::fs::read_to_string(session.join(PARTIAL)).map(|t| t.lines().count()).unwrap_or(0) < 6 {
        assert!(start.elapsed() < Duration::from_secs(15), "recorder wrote nothing");
        std::thread::sleep(Duration::from_millis(100));
    }
    child.kill().unwrap(); // TerminateProcess: no cleanup code runs
    child.wait().unwrap();
    let killed = Instant::now();
    while pid_alive(pid) && killed.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!pid_alive(pid), "orphan browser");
    assert!(session.join(PARTIAL).exists() && !session.join(FINAL).exists(), "an interrupted session must not look finished");
    assert!(matches!(load_session(&session), Err(SessionError::Quarantined(_))), "an interrupted session must not be loadable");
    assert_eq!(std::fs::read_dir(data.join("profiles")).unwrap().count(), 1, "precondition: the killed recorder left its browser profile");

    let again = traceforge(&["record", &url, "--out", &out, "--headless", "--duration", "1.5"]).output().unwrap();
    let stdout = String::from_utf8_lossy(&again.stdout);
    println!("--- second run ---\n{stdout}");
    assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stderr));
    assert!(stdout.contains("removed 1 browser profile(s)"));
    assert!(stdout.contains("quarantined") && stdout.contains(&session.to_string_lossy().into_owned()));
    assert!(stdout.contains("stopped: Stopped") && stdout.contains("Redaction is best effort"));
    assert_eq!(std::fs::read_dir(data.join("profiles")).unwrap().count(), 0, "all profiles gone after a clean run");
    assert!(matches!(load_session(&session), Err(SessionError::Quarantined(_))), "the earlier session stays quarantined");
    let new_session = stdout.lines().find_map(|l| l.strip_prefix("session: ")).map(PathBuf::from).unwrap();
    assert!(load_session(new_session.parent().unwrap()).unwrap().len() > 3);

    // Day 2 increment 3: the interrupted recording can be recovered, and only an interrupted one can be discarded.
    let dir = session.to_string_lossy().into_owned();
    let refused = traceforge(&["discard", &new_session.parent().unwrap().to_string_lossy()]).output().unwrap();
    assert!(!refused.status.success() && new_session.exists(), "a finished session must not be deletable with `discard`");
    let rec = traceforge(&["recover", &dir]).output().unwrap();
    println!("--- recover ---\n{}", String::from_utf8_lossy(&rec.stdout));
    assert!(rec.status.success(), "{}", String::from_utf8_lossy(&rec.stderr));
    let recs = load_session(&session).unwrap();
    assert!(matches!(recs.last().unwrap().event, Event::SessionEnded { reason: EndReason::Interrupted }));
    assert!(recs.iter().any(|r| matches!(r.event, Event::Warning { code: WarningCode::RecoveredSession, .. })));
    assert!(recs.iter().any(|r| matches!(r.event, Event::Exchange(_))), "the recorded traffic survives");
    assert_eq!(scan(&data, &seeds()), Vec::<String>::new());
    assert!(!traceforge(&["recover", &dir]).output().unwrap().status.success(), "nothing left to recover");
}

/// Day 2 increment 4, through the production writer: every record takes 4 ms to "reach the disk" and the
/// queues are small. The page is slowed down; no record and no body is lost.
#[tokio::test(flavor = "multi_thread")]
async fn slow_disk_writes_slow_the_page_and_lose_nothing() {
    let _g = GATE.acquire().await.unwrap();
    let server = Server::start(4477);
    let data = temp_root("rec-slow-disk");
    let mut o = opts(&server, &data);
    o.limits = tf_capture::capture::Limits { event_queue: 32, out_queue: 4, ..Default::default() };
    o.write_delay = Duration::from_millis(4);
    let took: Arc<Mutex<Vec<f64>>> = Arc::default();
    let t = took.clone();
    let before = tf_capture::testkit::memory_mb().1;
    let o = record(o, |live| async move {
        let p = page(&live).await;
        p.eval("window.go = n => { window.__done = false; const t0 = performance.now(); return Promise.all(Array.from({length: n}, (_, i) => fetch(`/api/blob?i=${i}&size=20000`).then(r => r.text()))).then(() => { window.__took = performance.now() - t0; window.__done = true; }); }; 1").await;
        for _ in 0..8 {
            p.eval("window.go(40); 1").await;
            p.wait_for("window.__done === true").await;
            t.lock().unwrap().push(p.eval("window.__took").await.as_f64().unwrap());
        }
    })
    .await
    .unwrap();
    let sent = serde_json::from_str::<serde_json::Value>(&server.get("/__hits").unwrap()).unwrap()["blobHits"].as_u64().unwrap();
    let recs = load_session(&o.session_dir).unwrap();
    let with_body = recs.iter().filter(|r| matches!(&r.event, Event::Exchange(e) if e.url.contains("/api/blob") && e.body == BodyState::Captured && e.res_body.as_ref().is_some_and(|b| b.len() > 20000))).count() as u64;
    let took = took.lock().unwrap().clone();
    println!("slow disk (4 ms per record): server sent {sent}, session has {with_body} with body, {} records; the writer made the capture wait {} times, {} ms in total; a 40-request burst took {:.0} to {:.0} ms in the page; recorder peak memory grew {:.1} MB",
        recs.len(), o.stats.backpressure_waits, o.stats.backpressure_ms, took.iter().cloned().fold(f64::MAX, f64::min), took.iter().cloned().fold(0.0, f64::max), tf_capture::testkit::memory_mb().1 - before);
    assert_eq!((sent, with_body), (320, 320));
    assert!(o.stats.backpressure_waits > 0, "the queues never filled: this test did not exercise backpressure");
    assert_eq!((o.reason, o.stats.bodies_overloaded, o.stats.copy_timeouts), (EndReason::Stopped, 0, 0));
    assert!(matches!(recs.last().unwrap().event, Event::SessionEnded { reason: EndReason::Stopped }));
    assert!(recs.iter().any(|r| matches!(r.event, Event::Warning { code: WarningCode::RecorderOverloaded, .. })), "falling behind is reported in the session");
}

#[test]
fn bad_command_lines_are_rejected() {
    for args in [vec![], vec!["record"], vec!["record", "localhost:3000"], vec!["record", "http://a.test", "--duration", "soon"], vec!["record", "http://a.test", "--frobnicate"], vec!["play", "http://a.test"]] {
        let o = traceforge(&args).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(!o.stderr.is_empty());
    }
}
