//! `traceforge generate` through the real binary, from sessions made by the real recorder and the real store.
//! The generated test is loaded by Playwright but NOT run: replay is Day 4.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tf_capture::browser::chrome_path;
use tf_capture::testkit::{seeds, temp_root, Page, Server};
use tf_model::*;
use tf_redact::{b64, pct, Redactor};
use traceforge::record::{record, RecordOptions};
use traceforge::session::{FileStore, SessionStore};

fn traceforge(args: &[&str]) -> (i32, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_traceforge")).args(args).output().unwrap();
    (o.status.code().unwrap(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}
fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}
fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}
fn playwright_lists(dir: &Path) -> String {
    let replay = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/replay");
    let out = Command::new("node").arg(replay.join("node_modules/@playwright/test/cli.js")).args(["test", "--list"]).current_dir(dir).env("NODE_PATH", replay.join("node_modules")).output().expect("node not found");
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Record the test app's flow with a real browser, then generate from the finalised session.
#[tokio::test(flavor = "multi_thread")]
async fn generate_from_a_real_recording() {
    let server = Server::start(4520);
    let data = temp_root("gen-real");
    let secrets = seeds();
    let password = secrets.iter().find(|(k, _)| k == "password").unwrap().1.clone();
    let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", data_dir: data.clone(), limits: Default::default(), write_delay: Duration::ZERO }, |live| async move {
        let p = Page { cdp: live.cdp.clone(), session: live.page.clone() };
        p.wait_for("location.pathname==='/' && document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
        p.type_into("#username", "demo").await;
        p.type_into("#password", &password).await;
        p.click_like_a_user("[data-testid=signin]").await;
        p.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('Signed in')").await;
        p.click_like_a_user("[data-testid=load]").await;
        p.wait_for("document.querySelector('[data-testid=out]').textContent.includes('items:')").await;
        p.eval("window.__old = 1").await;
        p.click_like_a_user("#to2").await;
        p.wait_for("!window.__old && document.readyState==='complete'").await;
        p.settle().await;
        // A click made by a script: no pointer, so its locator is checked after the action.
        p.eval("document.querySelector('[data-testid=echo]').click(); 1").await;
        p.wait_for("document.querySelector('[data-testid=out]').textContent.startsWith('echo:')").await;
        tokio::time::sleep(Duration::from_millis(600)).await;
    }).await.unwrap();

    let dir = o.session_dir.to_string_lossy().into_owned();
    let started = std::time::Instant::now();
    let (code, text) = traceforge(&["generate", &dir]);
    println!("--- generate ({} ms) ---\n{text}", started.elapsed().as_millis());
    let out = o.session_dir.join("playwright");
    assert_eq!(names(&out), [".gitignore", "README.md", "flow.fixtures.json", "flow.spec.ts", "package.json", "playwright.config.ts", "traceforge-report.json", "traceforge-routes.ts"]);
    let (spec, report): (String, serde_json::Value) = (read(&out, "flow.spec.ts"), serde_json::from_str(&read(&out, "traceforge-report.json")).unwrap());
    println!("--- flow.spec.ts ---\n{spec}");

    // What the session holds decides what must have come out: compare against the session, read through the store.
    let session = FileStore::new(o.session_dir.parent().unwrap()).load(o.session_dir.file_name().unwrap().to_str().unwrap()).unwrap();
    let actions: Vec<(u64, &Action)> = session.records.iter().filter_map(|r| match &r.event { Event::Action(a) => Some((r.seq, a)), _ => None }).collect();
    let blockers = tf_analyze::step_blockers(&session.records);
    assert!(actions.len() >= 5, "{}", actions.len());
    assert_eq!(report["generated_actions"].as_array().unwrap().len() + report["blocked_actions"].as_array().unwrap().len(), actions.len(), "every recorded action is accounted for");
    assert_eq!(report["blocked_actions"].as_array().unwrap().iter().map(|b| b["seq"].as_u64().unwrap()).collect::<Vec<_>>(), blockers.iter().map(|b| b.0).collect::<Vec<_>>());
    // The second page of the test app embeds a frame from another origin. The recorder flags it and cannot see
    // into it, so the result must not be called complete.
    let flagged = session.records.iter().filter(|r| matches!(r.event, Event::Warning { code: WarningCode::CrossOriginFrame, .. })).count();
    assert_eq!(flagged, 1);
    assert_eq!(report["warnings"].as_array().unwrap().iter().filter(|w| w["what"] == "cross_origin_frame").count(), flagged);
    assert_eq!((code, report["status"].as_str().unwrap(), report["coverage"].as_str().unwrap()), (3, "incomplete", "incomplete"));
    assert!(text.starts_with("INCOMPLETE") && text.contains("cross_origin_frame"), "{text}");
    assert_eq!(report["replay_verified"], false);
    for (seq, _) in &blockers {
        assert!(spec.contains(&format!("notGenerated({seq}, ")), "record {seq} is blocked but the test does not stop there");
    }
    // Steps appear in recorded order, each through its own verified locator.
    let mut at = 0;
    for (seq, a) in &actions {
        let needle = match a.locator().filter(|_| !blockers.iter().any(|b| b.0 == *seq)) { Some(l) => format!("page.locator({})", tf_codegen::js(&l.selector)), None => format!("notGenerated({seq}, ") };
        at += spec[at..].find(&needle).unwrap_or_else(|| panic!("record {seq}: {needle} is missing or out of order")) + needle.len();
    }
    // The sign-in click waits for the login call the recording attributes to it; the password is not in any file.
    let login = report["fixtures"].as_array().unwrap().iter().find(|f| f["url"].as_str().unwrap().starts_with("/api/login")).unwrap();
    assert!(login["waited_for"] == true && spec.contains(&format!("step: {}, record: {}, waits: [{}] }}", login["step"], login["attribution"]["action_seq"], login["id"])), "{login}");
    assert!(spec.contains("?? \"tf-redacted\")"), "the secret field is typed from the environment, never from the recording");
    for f in names(&out) {
        let bytes = std::fs::read(out.join(&f)).unwrap();
        for (label, v) in &secrets {
            for needle in [v.clone(), pct(v), b64(v)] {
                assert!(!bytes.windows(needle.len()).any(|w| w == needle.as_bytes()), "seeded secret {label} is in {f}");
            }
        }
    }
    assert!(playwright_lists(&out).contains("Total: 1 test in 1 file"));

    // Same session, same bytes; and a foreign directory is not written into.
    let before: Vec<String> = names(&out).iter().map(|f| read(&out, f)).collect();
    assert_eq!(traceforge(&["generate", &dir]).0, code);
    assert_eq!(before, names(&out).iter().map(|f| read(&out, f)).collect::<Vec<_>>());
    // Day 8: a README or .gitignore a person put in the folder (one TraceForge did not write) is kept on regeneration.
    std::fs::write(out.join("README.md"), "# My notes on this flow").unwrap();
    std::fs::write(out.join(".gitignore"), "dist/").unwrap();
    std::fs::write(out.join("flow.spec.ts"), "edited").unwrap();
    let (again, text) = traceforge(&["generate", &dir]);
    assert_eq!(again, code);
    assert_eq!((read(&out, "README.md").as_str(), read(&out, ".gitignore").as_str()), ("# My notes on this flow", "dist/"), "theirs, kept");
    assert!(text.contains("README.md was not written: the one in the folder was not written by TraceForge and is kept as it is") && text.contains(".gitignore was not written"), "{text}");
    assert_eq!(read(&out, "flow.spec.ts"), spec, "the generated files are TraceForge's, and are written again");
    std::fs::remove_file(out.join("README.md")).unwrap();
    std::fs::remove_file(out.join(".gitignore")).unwrap();
    traceforge(&["generate", &dir]);
    assert_eq!(before, names(&out).iter().map(|f| read(&out, f)).collect::<Vec<_>>(), "once removed, they are generated again");
    let foreign = data.join("someone-elses");
    std::fs::create_dir_all(&foreign).unwrap();
    std::fs::write(foreign.join("notes.txt"), "mine").unwrap();
    let (code, text) = traceforge(&["generate", &dir, "--out", &foreign.to_string_lossy()]);
    assert!(code == 1 && text.contains("not empty") && names(&foreign) == ["notes.txt"], "{text}");
}

fn write_session(store: &FileStore, id: &str, finalize: bool) -> PathBuf {
    let mut red = Redactor::new();
    let mut sink = store.create(id).unwrap();
    let l = Locator { kind: LocatorKind::Preferred, selector: "internal:role=button[name=\"Save\"i]".into(), code: "getByRole('button', { name: 'Save' })".into(), matches: 1, hits_target: true };
    let events = [
        Event::SessionStarted { schema_version: SCHEMA_VERSION, browser: "chrome".into(), target_url: "http://app.test/".into(), locator_engine: "playwright 1.65.1".into() },
        Event::Navigation { url: "http://app.test/".into() },
        Event::Action(Action { id: 1, locators: vec![l], resolution: Resolution::Verified { when: ResolvedWhen::BeforeAction, resolve_ms: 1.0, queued_ms: 0.0 }, url: "http://app.test/".into(), top_frame: true, ..Default::default() }),
        Event::SessionEnded { reason: EndReason::Stopped },
    ];
    for (i, event) in events.into_iter().enumerate() {
        if !finalize && i == 3 {
            break; // the recorder died before the end
        }
        sink.append(&red.seal(&Record { seq: i as u64 + 1, wall_ms: 1_794_000_000_000.0 + i as f64, event })).unwrap();
    }
    if finalize {
        sink.finalize(&mut red).unwrap();
    }
    store.path(id).unwrap()
}

/// Quarantined: refused by the store. Recovered: refused by the generator unless asked, then marked untrusted.
#[test]
fn quarantined_and_recovered_sessions_through_the_binary() {
    let root = temp_root("gen-trust");
    let store = FileStore::new(&root);
    let good = write_session(&store, "good", true);
    let (code, text) = traceforge(&["generate", &good.to_string_lossy()]);
    assert!(code == 0 && text.starts_with("COMPLETE") && text.contains("has not been run"), "{text}");

    let readme = good.join("playwright/README.md");
    let notes = [0xff, 0xfe, b'H', 0, b'i', 0];
    std::fs::write(&readme, notes).unwrap();
    assert_eq!(traceforge(&["generate", &good.to_string_lossy()]).0, 0);
    assert_eq!(std::fs::read(readme).unwrap(), notes);

    let crashed = write_session(&store, "crashed", false);
    let dir = crashed.to_string_lossy().into_owned();
    let (code, text) = traceforge(&["generate", &dir]);
    assert!(code == 1 && text.contains("quarantined") && !crashed.join("playwright").exists(), "{text}");

    store.recover("crashed").unwrap();
    let (code, text) = traceforge(&["generate", &dir]);
    let out = crashed.join("playwright");
    assert!(code == 1 && text.starts_with("BLOCKED") && text.contains("--allow-recovered"), "{text}");
    assert_eq!(names(&out), ["traceforge-report.json"], "a recovered session yields a report and no project");

    let (code, text) = traceforge(&["generate", &dir, "--allow-recovered"]);
    assert!(code == 3 && text.starts_with("UNTRUSTED") && text.contains("did not end normally"), "{text}");
    assert_eq!(names(&out).len(), tf_codegen::FILES.len());
    assert!(read(&out, "flow.spec.ts").contains("trust: \"recovered\""));

    // Asked again without permission: the project written a moment ago is removed, not left looking current.
    assert_eq!(traceforge(&["generate", &dir]).0, 1);
    assert_eq!(names(&out), ["traceforge-report.json"]);

    for bad in [vec!["generate"], vec!["generate", "--out"], vec!["generate", &dir, "--frobnicate"], vec!["generate", &dir, "extra"]] {
        assert_eq!(traceforge(&bad).0, 2, "{bad:?}");
    }
    assert_eq!(traceforge(&["generate", &root.join("nowhere").to_string_lossy()]).0, 1);
}
