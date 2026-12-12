//! Day 4: generated Playwright projects are executed by `traceforge verify`, with the backend gone.
//!
//! Every test records with the real recorder against the test app, generates through the binary, stops the
//! backend, and replays in a real browser against a server that has the application's files and NO API.
//! Two independent counters say whether anything reached a backend: the file server counts every `/api/` call it
//! receives, and a listener on the port the backend had counts every connection.
use serde_json::{json, Value};
use std::future::Future;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tf_capture::browser::chrome_path;
use tf_capture::testkit::{seeds, temp_root, Page, Server};
use tf_model::*;
use tf_redact::{b64, pct, Redactor};
use traceforge::record::{record, Live, RecordOptions};
use traceforge::session::{FileStore, SessionStore};

fn modules() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/replay/node_modules")
}
fn traceforge(args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_traceforge")).args(args).envs(env.iter().copied()).output().unwrap();
    (o.status.code().unwrap(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}
fn json_file(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}
/// `traceforge verify` through the binary: (exit code, what it printed, the replay report it wrote).
fn verify(project: &Path, base: &str, extra: &[&str], env: &[(&str, &str)]) -> (i32, String, Value) {
    let (p, m) = (project.to_string_lossy().into_owned(), modules().to_string_lossy().into_owned());
    let mut args = vec!["verify", &p, "--base", base, "--playwright", &m];
    args.extend(extra);
    let (code, text) = traceforge(&args, env);
    (code, text, json_file(&project.join("traceforge-replay.json")))
}
fn generate(session_dir: &Path, extra: &[&str]) -> (i32, String, PathBuf) {
    let dir = session_dir.to_string_lossy().into_owned();
    let mut args = vec!["generate", dir.as_str()];
    args.extend(extra);
    let (code, text) = traceforge(&args, &[]);
    (code, text, session_dir.join("playwright"))
}
fn copy_project(from: &Path, name: &str) -> PathBuf {
    let to = from.parent().unwrap().join(name);
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).unwrap();
    for f in tf_codegen::FILES {
        std::fs::copy(from.join(f), to.join(f)).unwrap();
    }
    to
}
/// A copy of the project whose fixtures were changed by hand: what replay does when recording and page disagree.
fn tampered(from: &Path, name: &str, change: impl FnOnce(&mut Vec<Value>)) -> PathBuf {
    let to = copy_project(from, name);
    let mut fixtures: Vec<Value> = serde_json::from_value(json_file(&to.join("flow.fixtures.json"))).unwrap();
    change(&mut fixtures);
    std::fs::write(to.join("flow.fixtures.json"), serde_json::to_string_pretty(&fixtures).unwrap()).unwrap();
    to
}
fn strings(v: &Value) -> String {
    v.as_array().map(|a| a.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

/// Stands where the backend stood during the recording and counts whoever connects, keeping what they sent first.
struct Trap(Arc<AtomicU64>, Arc<std::sync::Mutex<Vec<String>>>);
impl Trap {
    fn listen(port: u16) -> Trap {
        let hits = Arc::new(AtomicU64::new(0));
        let said: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let mut bound = 0;
        for host in ["127.0.0.1", "[::1]"] {
            if let Ok(l) = TcpListener::bind(format!("{host}:{port}")) {
                bound += 1;
                let (hits, said) = (hits.clone(), said.clone());
                std::thread::spawn(move || for s in l.incoming() {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let mut first = [0u8; 300];
                    let n = s.ok().and_then(|mut s| { s.set_read_timeout(Some(Duration::from_millis(500))).ok()?; std::io::Read::read(&mut s, &mut first).ok() }).unwrap_or(0);
                    said.lock().unwrap().push(String::from_utf8_lossy(&first[..n]).into_owned());
                });
            }
        }
        assert!(bound > 0, "could not listen on the backend's old port {port}");
        Trap(hits, said)
    }
    /// What each connection sent first: says who it was when the count is not zero.
    fn said(&self) -> Vec<String> {
        self.1.lock().unwrap().clone()
    }
    fn hits(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn record_flow<F, Fut>(name: &str, server: &Server, drive: F) -> PathBuf
where
    F: FnOnce(Page) -> Fut,
    Fut: Future<Output = ()>,
{
    let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", data_dir: temp_root(name), limits: Default::default(), write_delay: Duration::ZERO }, |live| async move {
        let p = Page { cdp: live.cdp.clone(), session: live.page.clone() };
        p.wait_for("document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
        p.settle().await;
        drive(p).await;
    })
    .await
    .unwrap();
    o.session_dir
}
const OUT: &str = "document.querySelector('[data-testid=out]').textContent";

fn no_seeded_secret(what: &str, bytes: &[u8]) {
    for (label, v) in seeds() {
        for needle in [v.clone(), pct(&v), b64(&v)] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle.as_bytes()), "seeded secret {label} is in {what}");
        }
    }
}
fn scan_dir(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_file() {
            no_seeded_secret(&p.display().to_string(), &std::fs::read(&p).unwrap());
        }
    }
}

/// The headline: sign in, load, add an item, load again, recorded for real; then replayed with the backend gone.
#[tokio::test(flavor = "multi_thread")]
async fn reference_flow_replays_offline_and_is_verified() {
    let password = seeds().into_iter().find(|(k, _)| k == "password").unwrap().1;
    let backend = Server::start(4530);
    let pw = password.clone();
    let session = record_flow("replay-ref", &backend, |p| async move {
        p.type_into("#username", "demo").await;
        p.type_into("#password", &pw).await;
        p.click_like_a_user("[data-testid=signin]").await;
        p.wait_for(&format!("{OUT}.startsWith('Signed in')")).await;
        p.click_like_a_user("[data-testid=load]").await;
        p.wait_for(&format!("{OUT}.startsWith('2 items:')")).await;
        p.type_into("#item", "Gamma").await;
        p.click_like_a_user("[data-testid=add]").await;
        p.wait_for(&format!("{OUT}.startsWith('Added Gamma')")).await;
        p.click_like_a_user("[data-testid=load]").await;
        p.wait_for(&format!("{OUT}.startsWith('3 items:')")).await;
        // A person does not leave within a second: the page's once-a-second poll is seen often enough to be told apart.
        tokio::time::sleep(Duration::from_millis(3600)).await;
    })
    .await;
    let recorded_hits = backend.api_hits();
    drop(backend); // the original backend is gone from here on
    let trap = Trap::listen(4530);
    assert!(Server::start_static(4530 + 100).get("/api/items").is_some_and(|b| b.contains("api disabled")), "the file server has no API");

    let started = Instant::now();
    let (code, text, project) = generate(&session, &[]);
    let generation_ms = started.elapsed().as_millis();
    println!("--- generate ({generation_ms} ms) ---\n{text}");
    assert!(code == 0 && text.starts_with("COMPLETE") && text.contains("replay: not_run"), "{text}");
    assert!(!project.join("traceforge-replay.json").exists(), "generation writes no replay result");
    let fixtures = json_file(&project.join("flow.fixtures.json"));
    let fixtures = fixtures.as_array().unwrap();
    let lists: Vec<&Value> = fixtures.iter().filter(|f| f["method"] == "GET" && f["url"].as_str().unwrap().starts_with("/api/items?")).collect();
    assert_eq!(lists.len(), 3, "load, the list after adding, load again");
    for f in &lists {
        let v = &f["volatile"][0];
        assert!(f["volatile"].as_array().unwrap().len() == 1 && v["place"] == "query" && v["name"] == "_" && f["url"].as_str().unwrap().contains(&format!("&_={}", v["recorded"].as_str().unwrap())), "the cache-buster is classified, with its evidence, and the recorded URL is kept: {f}");
    }
    let add = fixtures.iter().find(|f| f["method"] == "POST" && f["url"] == "/api/items?cause=add").unwrap();
    assert_eq!(add["volatile"][0]["name"], "/ts", "{add}");
    let polls = fixtures.iter().filter(|f| f["url"] == "/api/ping").count();
    assert!(polls >= 3 && fixtures.iter().filter(|f| f["url"] == "/api/ping").all(|f| f["required"] == false && f["attribution"]["outcome"] == "background"), "{polls} polls");
    println!("--- flow.spec.ts ---\n{}", std::fs::read_to_string(project.join("flow.spec.ts")).unwrap());

    // Replay. The file server on another port has the application's files and answers every /api/ call with 503.
    let files = Server::start_static(4531);
    let base = files.url();
    let (code, text, report) = verify(&project, &base, &[], &[]);
    println!("--- verify ---\n{text}\n--- traceforge-replay.json ---\n{}", serde_json::to_string_pretty(&report).unwrap());
    assert!(code == 0 && text.starts_with("PASSED"), "{text}");
    assert_eq!((&report["status"], &report["replay_verified"], &report["trust"], &report["playwright_version"]), (&json!("passed"), &json!(true), &json!("finalized"), &json!("1.65.1")));
    let count = |k: &str| report[k].as_array().unwrap().len();
    assert_eq!((count("executed_actions"), count("verified_actions"), count("failed_actions"), count("missing_actions")), (7, 7, 0, 0), "fill, fill, click, click, fill, click, click");
    let required = fixtures.iter().filter(|f| f["required"] == true).count();
    assert_eq!((count("expected_requests"), count("missing_fixtures"), count("unexpected_requests"), count("locator_failures"), count("timeouts")), (required, 0, 0, 0, 0));
    assert_eq!(required, 6, "login, list, create, read, list, list");
    for f in fixtures.iter().filter(|f| f["required"] == true) {
        let m = report["matched_requests"].as_array().unwrap().iter().find(|m| m["fixture"] == f["id"]).unwrap_or_else(|| panic!("recorded call {} was not answered", f["id"]));
        assert_eq!(m["times"], 1, "each recorded call answered exactly once: {m}");
    }
    assert_eq!(report["documents"], json!({"expected": ["/"], "loaded": ["/"], "compared": true}));
    assert!(report["checks"]["application_assertions"].as_str().unwrap().starts_with("none"));

    // Independent of anything the replay says about itself.
    assert!(recorded_hits >= 9, "the backend did serve the recording ({recorded_hits} calls)");
    assert_eq!((trap.hits(), files.api_hits()), (0, 0), "nothing reached where the backend was, and the file server received no API call; the trap heard {:?}; last API request: {}", trap.said(), files.last_api());
    assert!(report["external_requests"]["application_files_fetched_from_the_base_url"].as_array().unwrap().iter().any(|u| u == "GET /app.js"), "the application's own files did come from the file server");

    // What the page showed can only have come from the fixtures: the file server answers 503 to every API call.
    // The second and third list calls differ only by their cache-buster and must get their own answers in order.
    let probe = copy_project(&project, "probe");
    let mut spec = String::new();
    for line in std::fs::read_to_string(probe.join("flow.spec.ts")).unwrap().lines() {
        if line == "  await tf.finish();" {
            spec += "  console.log('TFCOOKIE ' + await page.evaluate(() => document.cookie));\n";
        }
        spec += line;
        spec.push('\n');
        for (step, shown) in [("3 click", "/^Signed in as demo/"), ("4 click", "'2 items: Alpha, Beta'"), ("6 click", "/^Added Gamma #\\d+ at \\S+; now 3 items$/"), ("7 click", "'3 items: Alpha, Beta, Gamma'")] {
            if line.starts_with(&format!("  await test.step(\"{step} ")) {
                spec += &format!("  await expect(page.locator('[data-testid=out]')).toHaveText({shown});\n");
            }
        }
    }
    assert_eq!(spec.matches("toHaveText").count(), 4);
    std::fs::write(probe.join("flow.spec.ts"), spec).unwrap();
    let out = Command::new("node").arg(modules().join("@playwright/test/cli.js")).args(["test", "--reporter=line"]).current_dir(&probe).env("TF_BASE", &base).env("NODE_PATH", modules()).output().unwrap();
    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success() && shown.contains("1 passed"), "the page did not show what the recorded answers hold:\n{shown}{}", String::from_utf8_lossy(&out.stderr));
    // The recorder redacts every cookie value, so the page now holds the placeholder: no backend ever sends that.
    assert!(shown.contains("TFCOOKIE theme={{secret:"), "the recorded set-cookie (two values, one HttpOnly) was applied, from the fixture: {shown}");
    assert_eq!((trap.hits(), files.api_hits()), (0, 0));

    // Nothing that was written or printed holds a seeded secret.
    scan_dir(&project);
    no_seeded_secret("what verify printed", text.as_bytes());

    // Stability and cost: five more replays of the unchanged project.
    let mut times = vec![];
    for i in 0..5 {
        let (code, _, r) = verify(&project, &base, &[], &[]);
        assert!(code == 0 && r["status"] == "passed", "run {i}: {}", strings(&r["failures"]));
        times.push((r["timing_ms"]["startup"].as_u64().unwrap(), r["timing_ms"]["execution"].as_u64().unwrap(), r["timing_ms"]["total"].as_u64().unwrap()));
    }
    println!("generation {generation_ms} ms; replay (startup, execution, total) ms over 5 runs: {times:?}");

    // With the secret supplied for the password step the replay still passes, and the value is in no output.
    let (code, text, _) = verify(&project, &base, &[], &[("TF_SECRET_STEP_2", &password)]);
    assert!(code == 0 && !text.contains(&password), "{text}");
    scan_dir(&project);

    // ── The same project with fixtures that disagree with the page. Each must fail, loudly and for its own reason. ──
    let quick = [("TF_STEP_TIMEOUT_MS", "1500")];
    let failed = |name: &str, change: &dyn Fn(&mut Vec<Value>), expect: &[&str]| {
        let dir = tampered(&project, name, |f| change(f));
        let (code, text, r) = verify(&dir, &base, &[], &quick);
        let all = format!("{}\n{}", strings(&r["failures"]), r["unexpected_requests"]);
        println!("--- {name}: {} ---\n{}", r["status"], strings(&r["failures"]));
        assert!(code == 1 && text.starts_with("FAILED") && r["status"] == "failed" && r["replay_verified"] == false, "{name}: {text}");
        for e in expect {
            assert!(all.contains(e), "{name}: expected {e:?} in:\n{all}");
        }
        r
    };
    // 5. Without the classification (Day 3's matcher): the cache-buster differs, and the wait says so in bounded time.
    let r = failed("no-volatile", &|f| f.iter_mut().for_each(|x| x["volatile"] = json!([])), &["query parameter _: recorded 17", "the page made the call but it did not match"]);
    assert_eq!(r["timeouts"][0]["the_page_made_the_call"], true);
    assert!(r["timing_ms"]["total"].as_u64().unwrap() < 20_000, "bounded: {}", r["timing_ms"]);
    // 6. A meaningful parameter is never treated like the cache-buster beside it.
    failed("meaningful-param", &|f| for x in f.iter_mut() { let u = x["url"].as_str().unwrap().replace("cause=load&_=", "cause=sync&_="); x["url"] = json!(u); }, &["query parameter cause: recorded sync, got load"]);
    // 8. A call the recording has no answer for.
    let r = failed("missing-response", &|f| f.retain(|x| x["url"] != "/api/login?cause=signin"), &["no recorded answer for POST /api/login?cause=…", "nothing was recorded for this method and path",
        // Day 8: the step that waits for the removed call says so, where it said "TypeError: Cannot read properties of undefined".
        "which flow.fixtures.json does not hold: the project's files no longer match each other"]);
    assert_eq!(r["unexpected_requests"][0]["kind"], "unmatched");
    // 10. Two different recorded calls that only redacted values tell apart: neither is served.
    // Both ids come from the fixtures: the twin's follows the last one, and the sign-in's own id depends on how many
    // background polls the recording caught before it (Day 5: a count of 10 assumed; Day 6: id 1 assumed).
    let (login_id, twin_id) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    let r = failed("ambiguous", &|f| {
        let mut twin = f.iter().find(|x| x["url"] == "/api/login?cause=signin").unwrap().clone();
        login_id.set(twin["id"].as_u64().unwrap() as usize);
        twin_id.set(f.len() + 1);
        twin["id"] = json!(twin_id.get());
        twin["url"] = json!("/api/login?cause={{secret:92}}");
        f.iter_mut().find(|x| x["url"] == "/api/login?cause=signin").unwrap()["url"] = json!("/api/login?cause={{secret:91}}");
        f.push(twin);
    }, &["which are different calls"]);
    assert_eq!(r["unexpected_requests"][0]["kind"], "ambiguous");
    let (login, twin) = (login_id.get(), twin_id.get());
    assert!(!r["served_fixtures"].as_array().unwrap().iter().any(|id| id == login || id == twin), "no arbitrary choice was made: {} (sign-in {login}, twin {twin})", r["served_fixtures"]);
    assert!(strings(&r["failures"]).contains(&format!("the page made the call but it did not match (it fits recorded calls {login}, {twin} and they cannot be told apart)")), "{}
timeouts: {}", strings(&r["failures"]), r["timeouts"]);
    // 11. The page sends another body than was recorded.
    failed("body-mismatch", &|f| for x in f.iter_mut().filter(|x| x["method"] == "POST" && x["url"] == "/api/items?cause=add") { let b = x["requestBody"].as_str().unwrap().replace("Gamma", "Delta"); x["requestBody"] = json!(b); }, &["body /name: differs from the recording"]);
    // 7. A call made more often than recorded is not given an old answer again.
    failed("one-list-fewer", &|f| { let last = f.iter().rposition(|x| x["url"].as_str().unwrap().starts_with("/api/items?cause=load&_=")).unwrap(); f.remove(last); }, &["was made 2 times; the recording has it 1 time(s)"]);
    // A supplied secret does not come back out of a failing replay either (Playwright's own artefacts are not kept).
    let dir = tampered(&project, "secret-in-failure", |f| f.retain(|x| x["url"] != "/api/login?cause=signin"));
    let (_, text, _) = verify(&dir, &base, &[], &[("TF_STEP_TIMEOUT_MS", "1500"), ("TF_SECRET_STEP_2", &password)]);
    assert!(text.starts_with("FAILED") && !text.contains(&password), "{text}");
    scan_dir(&dir);
    assert_eq!((trap.hits(), files.api_hits()), (0, 0), "not one of the failing replays fell through to a server; the trap heard {:?}; the file server's last API request: {}", trap.said(), files.last_api());

    // A new generation removes the replay result: it described files that no longer exist.
    assert!(project.join("traceforge-replay.json").exists());
    generate(&session, &[]);
    assert!(!project.join("traceforge-replay.json").exists());

    // Export only the original successful replay, not subsequent negative-control
    // reports or a recording. Do it after the demo has checked its output.
    if let Some(dir) = std::env::var_os("TF_DEMO_REPORT_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("create demo report directory");
        let bytes = serde_json::to_vec_pretty(&report).expect("serialize demo report");
        no_seeded_secret("demo report artifact", &bytes);
        std::fs::write(dir.join("traceforge-replay.json"), bytes).expect("write demo report artifact");
    }
}

const PANEL: &str = r#"<!doctype html><meta charset="utf-8"><title>Panel</title>
<style>.dup { display: none }</style>
<h1>Panel</h1>
<p><button id="save">Save</button> <button class="dup">Save</button></p>
<p><a id="next" href="/second.html">Second page</a></p>
<pre data-testid="out">ready</pre>
<script>
const save = document.getElementById('save');
if (save) save.onclick = async () => { const r = await fetch('/api/reflect?cause=save', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ item: 'one', n: 1 }) }); document.querySelector('[data-testid=out]').textContent = await r.text(); };
</script>
<!--EXTRA-->
"#;
const SECOND: &str = r#"<!doctype html><meta charset="utf-8"><title>Second</title>
<h1>Second</h1>
<p><button id="finish">Finish</button></p>
<pre data-testid="out">second ready</pre>
<script>
document.getElementById('finish').onclick = async () => { const r = await fetch('/api/echo?cause=finish'); document.querySelector('[data-testid=out]').textContent = await r.text(); };
</script>
"#;
fn frontend(name: &str, index: &str) -> PathBuf {
    let dir = temp_root(name);
    std::fs::write(dir.join("index.html"), index).unwrap();
    std::fs::write(dir.join("second.html"), SECOND).unwrap();
    dir
}

/// One recording of a small page, replayed against frontends that changed since: what replay catches, and how.
#[tokio::test(flavor = "multi_thread")]
async fn page_changes_since_the_recording_are_caught_not_guessed_around() {
    let backend = Server::start_in(4540, false, &frontend("replay-panel-v1", PANEL));
    let session = record_flow("replay-panel", &backend, |p| async move {
        p.click_like_a_user("#save").await;
        p.wait_for(&format!("{OUT}.includes('youSent')")).await;
        p.eval("window.__old = 1").await;
        p.click_like_a_user("#next").await;
        p.wait_for("!window.__old && document.readyState==='complete'").await;
        p.settle().await;
        p.click_like_a_user("#finish").await;
        p.wait_for(&format!("{OUT}.includes('note')")).await;
        tokio::time::sleep(Duration::from_millis(600)).await;
    })
    .await;
    drop(backend);
    let trap = Trap::listen(4540);
    let (code, text, project) = generate(&session, &[]);
    assert!(code == 0, "{text}");
    let gen = json_file(&project.join("traceforge-report.json"));
    println!("locators: {:?}", gen["generated_actions"].as_array().unwrap().iter().map(|a| a["locator"].as_str().unwrap()).collect::<Vec<_>>());
    assert_eq!(gen["generated_actions"][0]["locator"], "getByRole('button', { name: 'Save' })", "the hidden duplicate did not count when recorded");
    assert_eq!(gen["expected_documents"], json!(["/", "/second.html"]));

    // (name, the page as it is now, expected status, the kind of the first failed step, a phrase of the reason)
    let swap = |from: &str, to: &str| PANEL.replace(from, to);
    let extra = |html: &str| PANEL.replace("<!--EXTRA-->", html);
    let button = r#"<button id="save">Save</button>"#;
    let cases: Vec<(&str, String, &str, &str, &str)> = vec![
        // 12. Unchanged: two documents, a click that navigates, three steps, two recorded answers.
        ("unchanged", PANEL.to_string(), "passed", "", ""),
        // 13. A second element now answers to the locator.
        ("duplicate-in-dom", extra("<p><button>Save</button></p>"), "failed", "locator_ambiguous", "now matches 2 elements"),
        // 13b. The locator finds exactly one element, and it is another one.
        ("different-element", swap(button, r#"<span></span><button id="save-all">Save</button>"#).replace("getElementById('save')", "getElementById('save-all')"), "failed", "locator_mismatch", "attribute id: recorded \"save\", found \"save-all\""),
        // 14. Day 2's gap, at replay: a declaration inside an existing rule is edited and reveals the hidden duplicate.
        ("css-rule-reveals-duplicate", extra("<script>document.styleSheets[0].cssRules[0].style.display = 'inline-block';</script>"), "failed", "locator_ambiguous", "now matches 2 elements"),
        // 15. Day 2's other gap: a shadow root attached later holds a second match.
        ("late-shadow-root", extra("<div id=\"host\"></div><script>document.getElementById('host').attachShadow({ mode: 'open' }).innerHTML = '<button>Save</button>';</script>"), "failed", "locator_ambiguous", "now matches 2 elements"),
        // 15b. Attached after the target was proven, while the pointer moves onto it: the proven element is the one clicked.
        ("shadow-root-during-the-action", extra("<div id=\"host\"></div><script>save.addEventListener('pointerover', () => { if (!document.getElementById('host').shadowRoot) document.getElementById('host').attachShadow({ mode: 'open' }).innerHTML = '<button>Save</button>'; });</script>"), "passed", "", ""),
        // 16. The element is gone.
        ("removed", swap(button, ""), "failed", "locator_missing", "no element matches the locator"),
        // Its text changed: the locator still finds it, the evidence no longer agrees.
        ("text-changed", swap(button, r#"<button id="save">Save draft</button>"#), "failed", "locator_mismatch", "text: recorded \"Save\", found \"Save draft\""),
        // The page leaves before the first action.
        ("navigates-first", extra("<script>location.replace('/second.html');</script>"), "failed", "locator_missing", "no element matches the locator"),
        // 17. The page never stops changing, but not the target: replay is unaffected.
        ("changing-around-the-target", extra("<div id=\"noise\"></div><script>setInterval(() => { const n = document.getElementById('noise'); n.append(document.createElement('i')); if (n.children.length > 20) n.replaceChildren(); n.dataset.t = Date.now(); }, 5);</script>"), "passed", "", ""),
        // 9. The page makes a call that was never recorded.
        ("unrecorded-call", extra("<script>fetch('/api/unrecorded?x=1');</script>"), "failed", "", "no recorded answer for GET /api/unrecorded?x=…"),
    ];
    for (i, (name, html, status, kind, phrase)) in cases.iter().enumerate() {
        let files = Server::start_in(4541 + i as u16, true, &frontend(&format!("replay-panel-{name}"), html));
        let (code, text, r) = verify(&project, &files.url(), &[], &[("TF_STEP_TIMEOUT_MS", "2000")]);
        let failures = strings(&r["failures"]);
        println!("{name:<32} {:<10} {} {}", r["status"].as_str().unwrap(), r["failed_actions"][0]["kind"].as_str().unwrap_or("-"), failures.lines().next().unwrap_or(""));
        assert_eq!(r["status"], *status, "{name}: {text}");
        assert_eq!((code == 0, r["replay_verified"] == true), (*status == "passed", *status == "passed"), "{name}");
        assert_eq!(r["failed_actions"][0]["kind"].as_str().unwrap_or(""), *kind, "{name}: {failures}");
        assert!(failures.contains(phrase), "{name}: expected {phrase:?} in:\n{failures}");
        if !kind.is_empty() {
            assert_eq!(r["locator_failures"].as_array().unwrap().len(), 1, "{name}");
            assert!(r["verified_actions"].as_array().unwrap().len() < 3, "{name}: no step after the failed one is claimed");
        }
        if *name == "unchanged" {
            assert_eq!(r["documents"], json!({"expected": ["/", "/second.html"], "loaded": ["/", "/second.html"], "compared": true}));
            assert_eq!((r["verified_actions"].as_array().unwrap().len(), r["served_fixtures"].clone()), (3, json!([1, 2])));
            scan_dir(&project); // the echo answer holds three seeded secrets
        }
        if *name == "navigates-first" {
            assert!(r["documents"]["loaded"].as_array().unwrap().iter().any(|d| d == "/second.html"), "the unexpected navigation is on record: {}", r["documents"]);
        }
        assert_eq!(files.api_hits(), 0, "{name}: an API call reached the file server");
    }

    // 17b. The target itself is replaced every few milliseconds. Whatever happens must be stated: either the proven
    // element was acted on, or the step failed for a named reason. It is never passed off as something else.
    let churn = extra("<script>setInterval(() => { const old = document.getElementById('save'), fresh = old.cloneNode(true); fresh.onclick = old.onclick; old.replaceWith(fresh); }, 15);</script>");
    let files = Server::start_in(4559, true, &frontend("replay-panel-churn", &churn));
    let mut seen = std::collections::BTreeMap::new();
    for _ in 0..4 {
        let (_, _, r) = verify(&project, &files.url(), &[], &[("TF_STEP_TIMEOUT_MS", "2000")]);
        let kind = r["failed_actions"][0]["kind"].as_str().unwrap_or("").to_string();
        assert!(r["status"] == "passed" && kind.is_empty() || r["status"] == "failed" && ["action_failed", "locator_failed", "locator_mismatch", "locator_missing", "locator_detached"].contains(&kind.as_str()), "{}", serde_json::to_string_pretty(&r).unwrap());
        *seen.entry(format!("{} {kind} {}", r["status"].as_str().unwrap(), r["failed_actions"][0]["error"].as_str().unwrap_or(""))).or_insert(0) += 1;
    }
    println!("target replaced every 15 ms, 4 replays: {seen:?}");
    assert_eq!(trap.hits(), 0);
}

/// Responses the recording could not hold, and a redirect answered to an API call: reported, never papered over.
#[tokio::test(flavor = "multi_thread")]
async fn unrecorded_responses_and_redirects_never_pass() {
    let backend = Server::start(4560);
    let session = record_flow("replay-misc", &backend, |p| async move {
        p.click_like_a_user("[data-testid=misc]").await; // a redirect, a 204, a 3 MB body, a binary body
        p.wait_for(&format!("{OUT} === 'misc ok'")).await;
        tokio::time::sleep(Duration::from_millis(3600)).await;
    })
    .await;
    drop(backend);
    let trap = Trap::listen(4560);
    let (code, text, project) = generate(&session, &[]);
    println!("{text}");
    assert!(code == 3 && text.starts_with("INCOMPLETE") && text.contains("redirects are not replayed"), "{text}");
    let files = Server::start_static(4561);
    let (code, text, r) = verify(&project, &files.url(), &[], &[("TF_STEP_TIMEOUT_MS", "2000")]);
    println!("{text}");
    assert!(code != 0 && r["status"] != "passed" && r["replay_verified"] == false, "{text}");
    let gaps = strings(&r["gaps"]);
    assert!(gaps.contains("a redirect answered this call; redirects are not replayed") && gaps.contains("response larger than the recording limit") && gaps.contains("binary response: not recorded"), "{gaps}");
    assert!(r["missing_fixtures"].as_array().unwrap().len() >= 3);
    assert_eq!((trap.hits(), files.api_hits()), (0, 0), "an unanswerable call is refused, not passed on");
}

/// The test app's second page embeds a frame from another origin. Everything replays, and the result still is
/// not `passed`: what happened inside the frame was never recorded.
#[tokio::test(flavor = "multi_thread")]
async fn a_recording_with_an_unrecorded_part_replays_as_incomplete() {
    let backend = Server::start(4563);
    let session = record_flow("replay-frame", &backend, |p| async move {
        p.eval("window.__old = 1").await;
        p.click_like_a_user("#to2").await;
        p.wait_for("!window.__old && document.readyState==='complete'").await;
        p.settle().await;
        p.click_like_a_user("[data-testid=echo]").await;
        p.wait_for(&format!("{OUT}.startsWith('echo:')")).await;
        tokio::time::sleep(Duration::from_millis(600)).await;
    })
    .await;
    drop(backend);
    let (code, _, project) = generate(&session, &[]);
    assert_eq!(code, 3);
    let files = Server::start_static(4564);
    let (code, text, r) = verify(&project, &files.url(), &[], &[]);
    println!("{text}");
    assert!(code == 3 && text.starts_with("INCOMPLETE"), "{text}");
    assert_eq!((&r["status"], &r["replay_verified"], r["failures"].as_array().unwrap().len(), r["verified_actions"].as_array().unwrap().len()), (&json!("incomplete"), &json!(false), 0, 2));
    assert!(strings(&r["gaps"]).contains("cross_origin_frame"));
    assert!(r["external_requests"]["requests_to_other_origins_blocked"].as_array().unwrap().iter().any(|u| u.as_str().unwrap().contains("127.0.0.1")), "the other origin was blocked, and that is on record");
    assert_eq!(files.api_hits(), 0);
}

/// A recovered session: refused without permission, and with it never more than `incomplete`.
#[test]
fn a_recovered_session_is_never_a_trusted_pass() {
    let files = Server::start_in(4566, true, &frontend("replay-recovered-files", PANEL));
    let root = temp_root("replay-recovered");
    let store = FileStore::new(&root);
    let mut red = Redactor::new();
    let mut sink = store.create("crashed").unwrap();
    let l = Locator { kind: LocatorKind::Preferred, selector: "internal:role=button[name=\"Save\"i]".into(), code: "getByRole('button', { name: 'Save' })".into(), matches: 1, hits_target: true };
    let target = Target { tag: "button".into(), attrs: [("id".to_string(), "save".to_string())].into(), text: "Save".into(), path: vec![1, 1, 0] };
    for (i, event) in [
        Event::SessionStarted { schema_version: SCHEMA_VERSION, browser: "chrome".into(), target_url: files.url() + "/", locator_engine: "playwright 1.65.1".into() },
        Event::Navigation { url: files.url() + "/" },
        Event::Action(Action { id: 1, target: Some(target), locators: vec![l], resolution: Resolution::Verified { when: ResolvedWhen::BeforeAction, resolve_ms: 1.0, queued_ms: 0.0 }, url: files.url() + "/", top_frame: true, ..Default::default() }),
    ].into_iter().enumerate() {
        sink.append(&red.seal(&Record { seq: i as u64 + 1, wall_ms: 1_794_000_000_000.0 + i as f64, event })).unwrap();
    }
    drop(sink); // the recorder died here
    store.recover("crashed").unwrap();
    let session = store.path("crashed").unwrap();
    let (code, text, project) = generate(&session, &["--allow-recovered"]);
    assert!(code == 3 && text.starts_with("UNTRUSTED"), "{text}");

    let (code, text, r) = verify(&project, &files.url(), &[], &[]);
    assert!(code == 1 && text.starts_with("BLOCKED") && text.contains("--allow-recovered"), "{text}");
    assert_eq!((&r["status"], &r["replay_verified"], &r["trust"]), (&json!("blocked"), &json!(false), &json!("recovered")));
    assert!(r["executed_actions"].as_array().unwrap().is_empty(), "nothing ran");

    // With permission it runs. The click works, the page makes a call the interrupted recording never held, and
    // even without that the result could not be `passed`.
    let (code, text, r) = verify(&project, &files.url(), &["--allow-recovered"], &[("TF_STEP_TIMEOUT_MS", "2000")]);
    println!("{text}");
    assert!(code != 0 && !text.starts_with("PASSED"), "{text}");
    assert_eq!((&r["replay_verified"], &r["trust"], r["verified_actions"].as_array().unwrap().len()), (&json!(false), &json!("recovered"), 1));
    assert!(r["status"] == "failed" || r["status"] == "incomplete");
    assert!(strings(&r["gaps"]).contains("never a trusted pass"), "{}", r["gaps"]);

    // The same session with nothing else wrong (the page's call removed): still not passed.
    std::fs::write(root.join("quiet.html"), "").unwrap();
    let quiet = Server::start_in(4567, true, &frontend("replay-recovered-quiet", &PANEL.replace("if (save) save.onclick", "if (false) save.onclick")));
    let (code, _, r) = verify(&project, &quiet.url(), &["--allow-recovered"], &[]);
    assert_eq!((code, &r["status"], &r["replay_verified"], r["failures"].as_array().unwrap().len()), (3, &json!("incomplete"), &json!(false), 0), "{}", serde_json::to_string_pretty(&r).unwrap());
}

/// Every process below `pid`, from one snapshot of the process table.
/// A process as Windows lists it. An id alone does not name a process: Windows gives the id of a process that
/// has ended to a later one, and a process keeps its parent's id after that parent has ended. `created`
/// (FILETIME) tells them apart.
#[derive(Debug, Clone, PartialEq)]
struct OsProcess { pid: u32, ppid: u32, created: u64, name: String, role: String }

fn processes() -> Vec<OsProcess> {
    let script = "Get-CimInstance Win32_Process | ForEach-Object { $c = if ($_.CreationDate) { $_.CreationDate.ToFileTimeUtc() } else { 0 }; \"$($_.ProcessId)`t$($_.ParentProcessId)`t$c`t$($_.Name)`t$($_.CommandLine)\" }";
    let out = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| {
        let f: Vec<&str> = l.splitn(5, '\t').collect();
        let (name, cmd) = (f.get(3)?.to_string(), f.get(4).copied().unwrap_or(""));
        let role = match name.to_ascii_lowercase().as_str() {
            "chrome.exe" | "chrome-headless-shell.exe" => cmd.split("--type=").nth(1).map_or("browser".into(), |t| format!("browser: {}", t.split_whitespace().next().unwrap_or(""))),
            "node.exe" if cmd.contains(" test ") => "node: Playwright runner".into(),
            "node.exe" => format!("node: ...{}", cmd.chars().rev().take(70).collect::<Vec<_>>().into_iter().rev().collect::<String>()),
            "conhost.exe" => "console host".into(),
            _ => name.clone(),
        };
        Some(OsProcess { pid: f[0].parse().ok()?, ppid: f[1].parse().ok()?, created: f[2].parse().ok()?, name, role })
    }).collect()
}

/// Everything started by `root`, from one listing: a child is created after its parent. A process listed under a
/// parent's id but created before that parent belongs to an earlier holder of the id, and is returned apart.
fn descendants(root: u32) -> (Vec<OsProcess>, Vec<OsProcess>) {
    let all = processes();
    let Some(top) = all.iter().find(|p| p.pid == root).cloned() else { return (vec![], vec![]) };
    let (mut tree, mut foreign) = (vec![top], vec![]);
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i].clone();
        for p in all.iter().filter(|p| p.ppid == parent.pid && p.pid != parent.pid) {
            if tree.contains(p) || foreign.contains(p) { continue; }
            if p.created >= parent.created { tree.push(p.clone()) } else { foreign.push(p.clone()) }
        }
        i += 1;
    }
    tree.remove(0);
    (tree, foreign)
}

/// `traceforge` with `args`, its descendants listed over and over while it runs: every process it started that
/// lived long enough to be listed once. Returns (exit code, what it printed, those processes).
fn run_watched(args: &[&str], env: &[(&str, &str)]) -> (Option<i32>, String, Vec<OsProcess>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceforge")).args(args).envs(env.iter().copied()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut seen: Vec<OsProcess> = Vec::new();
    while child.try_wait().unwrap().is_none() {
        for p in descendants(child.id()).0 { if !seen.contains(&p) { seen.push(p); } }
    }
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), seen)
}

/// Those of `tree` still running (same id AND same creation time), and the later processes that were given an id
/// of the tree in the meantime.
fn still_running(tree: &[OsProcess]) -> (Vec<OsProcess>, Vec<OsProcess>) {
    let now = processes();
    let alive = tree.iter().filter(|p| now.iter().any(|q| q.pid == p.pid && q.created == p.created)).cloned().collect();
    let reused = now.into_iter().filter(|q| tree.iter().any(|p| p.pid == q.pid && p.created != q.created)).collect();
    (alive, reused)
}

/// 20. Nothing waits for ever: a missing answer is reported within the step limit, and a replay that still does
/// not end is stopped with everything it started.
#[tokio::test(flavor = "multi_thread")]
async fn waits_are_bounded_and_a_stuck_replay_is_stopped_with_its_processes() {
    let backend = Server::start_in(4570, false, &frontend("replay-stuck-v1", PANEL));
    let session = record_flow("replay-stuck", &backend, |p| async move {
        p.click_like_a_user("#save").await;
        p.wait_for(&format!("{OUT}.includes('youSent')")).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
    })
    .await;
    drop(backend);
    let (code, text, project) = generate(&session, &[]);
    assert!(code == 0, "{text}");

    // The button no longer calls the API: the step's wait ends at its limit and says the call was never made.
    let silent = Server::start_in(4571, true, &frontend("replay-stuck-silent", &PANEL.replace("if (save) save.onclick", "if (false) save.onclick")));
    let started = Instant::now();
    let (p, m) = (project.to_string_lossy().into_owned(), modules().to_string_lossy().into_owned());
    let (code, text, seen) = run_watched(&["verify", &p, "--base", &silent.url(), "--playwright", &m], &[("TF_STEP_TIMEOUT_MS", "1200")]);
    let (code, r) = (code.unwrap(), json_file(&project.join("traceforge-replay.json")));
    println!("{text}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (alive, _) = still_running(&seen);
    println!("normal end: {} processes seen while it ran, {} still running 500 ms after it exited", seen.len(), alive.len());
    assert!(seen.iter().any(|p| p.role == "browser"), "the browser was seen while the replay ran: {seen:#?}");
    assert!(alive.is_empty(), "left running after a replay that ended by itself: {alive:#?}");
    assert!(code == 1 && started.elapsed() < Duration::from_secs(25), "{:?}", started.elapsed());
    assert!(!strings(&r["warnings"]).contains("still running after Playwright had exited") && r["timing_ms"]["stop"].is_null(), "nothing of the replay outlived its runner: {}", r["warnings"]);
    assert_eq!((&r["status"], &r["timeouts"][0]["the_page_made_the_call"], &r["failed_actions"][0]["kind"]), (&json!("failed"), &json!(false), &json!("answer_timeout")));
    assert!(strings(&r["failures"]).contains("was not answered within 1200 ms: the page never made it"), "{}", r["failures"]);

    // A step that would wait ten minutes, and a limit of six seconds on the whole replay.
    let gone = Server::start_in(4572, true, &frontend("replay-stuck-gone", &PANEL.replace(r#"<button id="save">Save</button>"#, "")));
    let started = Instant::now();
    let child = Command::new(env!("CARGO_BIN_EXE_traceforge")).args(["verify", &p, "--base", &gone.url(), "--playwright", &m, "--timeout", "6"]).env("TF_STEP_TIMEOUT_MS", "600000").stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    tokio::time::sleep(Duration::from_millis(4000)).await;
    let (tree, foreign) = descendants(child.id());
    let out = child.wait_with_output().unwrap();
    let (took, text) = (started.elapsed(), String::from_utf8_lossy(&out.stdout).into_owned());
    println!("stopped after {took:?}; {} processes had been started:", tree.len());
    for p in &tree { println!("  pid {:>6}  parent {:>6}  {}", p.pid, p.ppid, p.role); }
    for p in &foreign { println!("  NOT the replay's: pid {} ({}) names parent {} but was created before it", p.pid, p.role, p.ppid); }
    println!("{text}");
    assert!(took < Duration::from_secs(20) && out.status.code() == Some(3) && text.starts_with("INCOMPLETE"), "{took:?} {text}");
    let r = json_file(&project.join("traceforge-replay.json"));
    assert_eq!((&r["status"], &r["replay_verified"]), (&json!("incomplete"), &json!(false)));
    assert!(strings(&r["gaps"]).contains("did not finish within 6 s and was stopped") && r["timeouts"].as_array().unwrap().len() >= 2, "{}", serde_json::to_string_pretty(&r).unwrap());
    // Stopped by ending the replay's job object, and confirmed: no process of it left, each one waited for.
    let stop_ms = r["timing_ms"]["stop"].as_u64().unwrap_or_else(|| panic!("the stop was not confirmed: {}", serde_json::to_string_pretty(&r).unwrap()));
    assert!(r["timeouts"].as_array().unwrap().iter().any(|t| t["what"] == format!("the whole replay did not finish within 6 s; its job object was ended, and none of its processes was left {stop_ms} ms later")), "{}", r["timeouts"]);
    assert!(stop_ms < 10_000 && r["failures"].as_array().unwrap().is_empty(), "{stop_ms} ms; {}", r["failures"]);
    println!("stopped by its job object: none of its processes left after {stop_ms} ms");
    assert!(tree.len() >= 3, "node, its worker and the browser were running: {tree:?}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (alive, reused) = still_running(&tree);
    for p in &reused { println!("  id {} now belongs to a later process: {} (parent {})", p.pid, p.role, p.ppid); }
    assert!(alive.is_empty(), "left running after the replay was stopped: {alive:#?}");

    // Forced: the replay process itself is killed from outside, mid-replay. Nothing it started may stay.
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceforge")).args(["verify", &p, "--base", &gone.url(), "--playwright", &m, "--timeout", "600"]).env("TF_STEP_TIMEOUT_MS", "600000").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    tokio::time::sleep(Duration::from_millis(4000)).await;
    let (tree, _) = descendants(child.id());
    child.kill().unwrap();
    child.wait().unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (alive, _) = still_running(&tree);
    println!("forced: traceforge killed with {} processes started; {} still running 500 ms later", tree.len(), alive.len());
    assert!(tree.iter().any(|p| p.role == "browser"), "the browser was running when traceforge was killed: {tree:#?}");
    assert!(alive.is_empty(), "left running after traceforge itself was killed: {alive:#?}");

    // Nothing serving the application at all: the replay does not start, and says what it needs.
    let (code, text, r) = verify(&project, "http://localhost:4579", &[], &[]);
    assert!(code == 1 && text.starts_with("BLOCKED") && text.contains("nothing is serving the application") && r["status"] == "blocked", "{text}");
    for bad in [vec!["verify"], vec!["verify", &p, "--timeout", "soon"], vec!["verify", &p, "--frobnicate"], vec!["verify", &p, "extra"]] {
        assert_eq!(traceforge(&bad, &[]).0, 2, "{bad:?}");
    }
}

/// What a replay's process lifecycle costs, and whether repeating it leaks (WINDOWS-JOB-OBJECT.md): normal
/// replays and replays stopped at their time limit, through the library in this process, so that this process's
/// handle count and private memory show what is not given back, and no process of any replay may be left.
/// `cargo test -p tf-cli --test replay replay_process_lifecycle_cost -- --ignored --nocapture --exact`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "timings and this process's handle count; run alone"]
async fn replay_process_lifecycle_cost() {
    const NORMAL: usize = 10;
    const STOPPED: usize = 5;
    let backend = Server::start_in(4600, false, &frontend("replay-cost-v1", PANEL));
    let session = record_flow("replay-cost", &backend, |p| async move {
        p.click_like_a_user("#save").await;
        p.wait_for(&format!("{OUT}.includes('youSent')")).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
    })
    .await;
    drop(backend);
    let (code, text, project) = generate(&session, &[]);
    assert!(code == 0, "{text}");
    let files = Server::start_in(4601, true, &frontend("replay-cost-files", PANEL));
    let gone = Server::start_in(4602, true, &frontend("replay-cost-gone", &PANEL.replace(r#"<button id="save">Save</button>"#, "")));
    let me = std::process::id();
    let usage = || -> (i64, i64) {
        let out = Command::new("powershell").args(["-NoProfile", "-Command", &format!("$p = Get-Process -Id {me}; \"$($p.HandleCount) $($p.PrivateMemorySize64)\"")]).output().unwrap();
        let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let mut f = t.split(' ').map(|x| x.parse::<i64>().unwrap());
        (f.next().unwrap(), f.next().unwrap())
    };
    let opts = |base: &str, timeout: u64, env: &[(&str, &str)]| tf_verify::Options { base: Some(base.to_string()), modules: Some(modules()), timeout: Duration::from_secs(timeout), allow_recovered: false, env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
    let epoch = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64;
    let replay_processes = || descendants(me).0.into_iter().filter(|p| p.role.starts_with("browser") || p.role == "node: Playwright runner" || p.role.contains("workerProcessEntry")).collect::<Vec<_>>();

    // One of each first: the first replay of a process pays for loading what the later ones reuse.
    assert_eq!(tf_verify::verify(&project, &opts(&files.url(), 120, &[])).status, tf_verify::Status::Passed);
    let (h0, m0) = usage();
    let (mut startup, mut shutdown, mut total) = (vec![], vec![], vec![]);
    for _ in 0..NORMAL {
        let t0 = epoch();
        let r = tf_verify::verify(&project, &opts(&files.url(), 120, &[]));
        let t1 = epoch();
        assert_eq!(r.status, tf_verify::Status::Passed, "{:?}", r.failures);
        let (s, e) = (r.timing_ms["startup"].as_i64().unwrap(), r.timing_ms["execution"].as_i64().unwrap());
        startup.push(s);
        shutdown.push(t1 - t0 - s - e); // from the test's last event to verify() returning: the runner, its browser and the wait for them
        total.push(t1 - t0);
    }
    let (h1, m1) = usage();
    let mut stop = vec![];
    for _ in 0..STOPPED {
        let t0 = Instant::now();
        let r = tf_verify::verify(&project, &opts(&gone.url(), 6, &[("TF_STEP_TIMEOUT_MS", "600000")]));
        stop.push(t0.elapsed().as_millis() as i64 - 6000); // from the time limit to verify() returning
        assert_eq!(r.status, tf_verify::Status::Incomplete, "{:?}", r.gaps);
        assert!(r.timeouts.iter().any(|t| t["what"].as_str().unwrap_or("").contains("did not finish within 6 s")), "{:?}", r.timeouts);
    }
    let (h2, m2) = usage();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let left = replay_processes();
    let med = |v: &mut Vec<i64>| { v.sort(); v[v.len() / 2] };
    let range = |v: &[i64]| format!("{} to {}", v.iter().min().unwrap(), v.iter().max().unwrap());
    println!("normal replays ({NORMAL}): startup median {} ms ({}); shutdown median {} ms ({}); total median {} ms", med(&mut startup), range(&startup), med(&mut shutdown), range(&shutdown), med(&mut total));
    println!("stopped replays ({STOPPED}): from the time limit to verify() returning, median {} ms ({})", med(&mut stop), range(&stop));
    println!("this process: handles {h0} -> {h1} after {NORMAL} normal -> {h2} after {STOPPED} stopped; private memory {} -> {} -> {} MB", m0 >> 20, m1 >> 20, m2 >> 20);
    println!("replay processes left: {left:?}");
    assert!(left.is_empty(), "replay processes left running: {left:#?}");
    // A handle kept per replay would add at least one per run.
    assert!(h1 - h0 < NORMAL as i64 && h2 - h1 < STOPPED as i64, "handles grew per replay: {h0} -> {h1} -> {h2}");
}

/// Day 5: the ways a page can talk to a server other than fetch/XHR. One recording, then the page tries each
/// door on load. The file server counts every `/api/` request it receives, whatever made it: the count must
/// stay 0, and a refused request must be on record.
#[tokio::test(flavor = "multi_thread")]
async fn api_traffic_has_no_way_out_of_a_replay() {
    let backend = Server::start_in(4580, false, &frontend("replay-doors-v1", PANEL));
    let session = record_flow("replay-doors", &backend, |p| async move {
        p.click_like_a_user("#save").await;
        p.wait_for(&format!("{OUT}.includes('youSent')")).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
    })
    .await;
    drop(backend);
    let trap = Trap::listen(4580);
    let (code, text, project) = generate(&session, &[]);
    assert!(code == 0, "{text}");
    let spec = std::fs::read_to_string(project.join("flow.spec.ts")).unwrap();
    assert!(spec.contains(r#"const frontend = ["/", "#) && spec.contains("origin, frontend);"), "the application's own files, as recorded, are in the test:\n{spec}");

    let extra = |html: &str| PANEL.replace("<!--EXTRA-->", html);
    // (name, what the page does on load, status, kind of the refusal, a phrase of it)
    let doors: Vec<(&str, &str, &str, &str, &str)> = vec![
        ("image", r#"<img src="/api/blob?i=1&size=10">"#, "failed", "api_like", "GET /api/blob?i=…&size=… (image) was refused: its path is under /api"),
        ("script", r#"<script src="/api/echo"></script>"#, "failed", "api_like", "(script) was refused"),
        ("stylesheet", r#"<link rel="stylesheet" href="/api/echo">"#, "failed", "api_like", "(stylesheet) was refused"),
        ("frame", r#"<iframe src="/api/echo"></iframe>"#, "failed", "api_like", "(document) was refused"),
        ("navigation", "<script>if (!sessionStorage.went) { sessionStorage.went = 1; location.href = '/api/echo'; }</script>", "failed", "api_like", "(document) was refused"),
        ("event-source", "<script>new EventSource('/api/sse');</script>", "failed", "unsupported", "server-sent events are not recorded"),
        ("beacon", "<script>navigator.sendBeacon('/api/reflect', 'x');</script>", "failed", "unsupported", "beacons are not recorded"),
        ("form-post", r#"<iframe name="f"></iframe><form id="fm" method="post" action="/api/reflect" target="f"><input name="a" value="1"></form><script>document.getElementById('fm').submit();</script>"#, "failed", "unexpected", "POST /api/reflect (document) was refused"),
        ("websocket", "<script>new WebSocket('ws://' + location.host + '/ws');</script>", "failed", "websocket", "WebSocket traffic is not recorded"),
        ("worker", "<script>new Worker('/worker.js');</script>", "failed", "unmatched", "no recorded answer for GET /api/echo?cause=…"),
        ("other-window", "<script>window.open('/api/echo');</script>", "failed", "unsupported", "opened another window or tab"),
        ("fetch-to-another-origin", "<script>fetch('http://127.0.0.1:' + location.port + '/api/echo').catch(() => {});</script>", "failed", "unmatched", "no recorded answer for GET http://127.0.0.1:"),
        ("redirect-to-the-api", r#"<img src="/__redirect?to=/api/blob%3Fi%3D1">"#, "failed", "redirect", "the server redirected it to /api/blob"),
        ("redirect-to-another-origin", r#"<img src="/__redirect?to=http://127.0.0.1:9/x.png">"#, "failed", "redirect", "the server redirected it to another origin (http://127.0.0.1:9)"),
        // A page that calls the API every 3 ms until it is closed: no call slips out while the test is torn down.
        ("poll-through-teardown", "<script>setInterval(() => fetch('/api/ping').catch(() => {}), 3);</script>", "failed", "unmatched", "no recorded answer for GET /api/ping"),
        // The worker script is never fetched (service workers are blocked); the call the page then makes itself is refused.
        ("service-worker", "<script>navigator.serviceWorker.register('/sw.js').then(() => fetch('/api/echo?cause=sw')).catch(() => {});</script>", "failed", "unmatched", "no recorded answer for GET /api/echo?cause=…"),
        // Another origin is blocked and listed; it is not a failure by itself.
        ("image-from-another-origin", "<script>new Image().src = 'http://127.0.0.1:' + location.port + '/api/blob';</script>", "passed", "", ""),
        // Legitimate files the recording never saw (a rebuilt frontend) are not blocked; they are listed.
        ("new-files", r#"<script src="/extra.js"></script><img src="/logo.svg">"#, "passed", "", ""),
        ("redirect-to-a-file", r#"<script src="/__redirect?to=/extra.js"></script>"#, "passed", "", ""),
    ];
    for (i, (name, html, status, kind, phrase)) in doors.iter().enumerate() {
        let dir = frontend(&format!("replay-doors-{name}"), &extra(html));
        std::fs::write(dir.join("worker.js"), "fetch('/api/echo?cause=worker').catch(() => {});").unwrap();
        std::fs::write(dir.join("sw.js"), "fetch('/api/echo?cause=sw-install').catch(() => {}); self.addEventListener('fetch', () => {});").unwrap();
        std::fs::write(dir.join("extra.js"), "document.documentElement.dataset.extra = '1';").unwrap();
        std::fs::write(dir.join("logo.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#).unwrap();
        let files = Server::start_in(4581 + i as u16, true, &dir);
        let (_, text, r) = verify(&project, &files.url(), &[], &[("TF_STEP_TIMEOUT_MS", "2000")]);
        let refused = r["unexpected_requests"].as_array().unwrap();
        let said = format!("{}\n{}", strings(&r["failures"]), strings(&r["warnings"]));
        println!("{name:<28} {:<8} {:<12} api calls received: {}  {}", r["status"].as_str().unwrap(), refused.first().map_or("-", |u| u["kind"].as_str().unwrap()), files.api_hits(), said.lines().next().unwrap_or(""));
        assert_eq!(files.api_hits(), 0, "{name}: an API request reached the server: {}\n{text}", files.last_api());
        assert_eq!(r["status"], *status, "{name}: {text}");
        if !kind.is_empty() {
            assert!(refused.iter().any(|u| u["kind"] == *kind && u["what"].as_str().unwrap().contains(phrase)), "{name}: expected {kind} with {phrase:?} in {}", serde_json::to_string_pretty(refused).unwrap());
            assert_eq!(r["replay_verified"], false);
        }
        match *name {
            "image-from-another-origin" => assert!(said.contains("request(s) to other origins were blocked") && r["external_requests"]["requests_to_other_origins_blocked"][0].as_str().unwrap().contains("/api/blob"), "{said}"),
            "new-files" => assert!(said.contains("2 file(s) were fetched from the base URL that the recording did not see: GET /extra.js (script), GET /logo.svg (image)"), "{said}"),
            "redirect-to-a-file" => assert!(said.contains("GET /__redirect?to=… (script)"), "{said}"),
            "service-worker" => assert!(!r["external_requests"]["application_files_fetched_from_the_base_url"].as_array().unwrap().iter().any(|u| u.as_str().unwrap().contains("sw.js")), "the service worker was never fetched"),
            _ => {}
        }
        no_seeded_secret(name, serde_json::to_string(&r).unwrap().as_bytes());
    }
    assert_eq!(trap.hits(), 0);
}

/// A child process that is killed when the test lets go of it.
struct Proc(std::process::Child);
impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn http_get(port: u16, path: &str) -> Option<String> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(s, "GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n").ok()?;
    let mut b = String::new();
    s.read_to_string(&mut b).ok()?;
    Some(b)
}
fn wait_up(port: u16, path: &str) {
    for _ in 0..150 {
        if http_get(port, path).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("nothing answered on port {port}");
}

/// Input at a person's pace: the pointer comes to rest before the press, and a field has focus for a moment
/// before and after the typing. (The recorder checks a locator while the pointer rests or focus is in a field.)
async fn person_clicks(p: &Page, selector: &str) {
    tokio::time::sleep(Duration::from_millis(400)).await;
    let (x, y) = p.centre_of(selector).await;
    person_presses(p, x, y).await;
}
/// The rest of `person_clicks`, once the target's centre is known.
async fn person_presses(p: &Page, x: f64, y: f64) {
    p.hover_at(x, y).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    p.settle().await;
    // TF_PRESS_HOLD_MS: hold each press that long (the press-boundary reference runs use 50); unset, a fast press.
    match std::env::var("TF_PRESS_HOLD_MS").ok().and_then(|v| v.parse::<u64>().ok()).filter(|&ms| ms > 0) {
        Some(ms) => p.press_held(x, y, Duration::from_millis(ms)).await,
        None => p.press_at(x, y).await,
    }
}
async fn person_types(p: &Page, selector: &str, text: &str) {
    person_clicks(p, selector).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    p.settle().await;
    p.call("Input.insertText", json!({"text": text})).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    p.settle().await;
}

/// Day 5, phase 1: an application TraceForge's authors did not write. `cypress-io/cypress-realworld-app` at
/// commit 0729f68 in `reference/rwa` (git-ignored; see DAY5.md for how it is installed and built): a React
/// single-page app on port 3000 and its Express API on port 3001, another origin.
///
/// Recorded with the real recorder and real input events, generated through the binary, then replayed with the
/// API process stopped. Two independent counters: a listener on port 3001 counts every connection, and the file
/// server on port 3000 counts every request that is not a GET for one of its files or pages.
///
/// `cargo test -p tf-cli --test replay independent_reference -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs reference/rwa built; run alone"]
async fn independent_reference_application() {
    let (api, files, log) = rwa_up("replay-rwa");
    let frontend_hits = || -> Value { serde_json::from_str(http_get(3000, "/__hits").unwrap().split("\r\n\r\n").nth(1).unwrap()).unwrap() };

    // ── Record: a person signing in, moving between pages, adding a bank account, reading lists, dismissing a notification ──
    let has = |sel: &str| format!("!!document.querySelector('{sel}')");
    let diag = std::env::var_os("TF_DIAG").is_some(); // see diag.js
    let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: "http://localhost:3000/".into(), data_dir: temp_root("replay-rwa"), limits: Default::default(), write_delay: Duration::ZERO }, |live| reference_drive(live, "reference workflow 1 (bank account)", |p| async move {
        // A desktop-sized window, the size the replay will have: below it the app folds its side menu away.
        p.call("Emulation.setDeviceMetricsOverride", json!({"width": 1280, "height": 720, "deviceScaleFactor": 1, "mobile": false})).await.unwrap();
        p.wait_for(&has("#username")).await;
        if diag { p.eval(include_str!("diag.js")).await; }
        p.settle().await;
        sign_in(&p).await;
        // Client-side navigation to the bank accounts page, then its form.
        person_clicks(&p, "[data-test=sidenav-bankaccounts]").await;
        p.wait_for(&format!("location.pathname === '/bankaccounts' && {}", has("[data-test=bankaccount-new]"))).await;
        person_clicks(&p, "[data-test=bankaccount-new]").await;
        p.wait_for(&has("#bankaccount-bankName-input")).await;
        person_types(&p, "#bankaccount-bankName-input", "TraceForge Bank").await;
        person_types(&p, "#bankaccount-routingNumber-input", "987654321").await;
        person_types(&p, "#bankaccount-accountNumber-input", "123456789").await;
        person_clicks(&p, "[data-test=bankaccount-submit]").await;
        // The change is there: the list was loaded again and shows the new account.
        p.wait_for("location.pathname === '/bankaccounts' && [...document.querySelectorAll('[data-test^=bankaccount-list-item]')].some(e => e.textContent.includes('TraceForge Bank'))").await;
        // Home, then the personal tab (another list from the API).
        person_clicks(&p, "[data-test=sidenav-home]").await;
        p.wait_for(&format!("location.pathname === '/' && {}", has("[data-test^=transaction-item]"))).await;
        person_clicks(&p, "[data-test=nav-personal-tab]").await;
        p.wait_for(&format!("location.pathname === '/personal' && {}", has("[data-test^=transaction-item]"))).await;
        // Notifications: dismiss one; the row goes away.
        person_clicks(&p, "[data-test=nav-top-notifications-link]").await;
        p.wait_for(&format!("location.pathname === '/notifications' && {}", has("[data-test^=notification-mark-read]"))).await;
        let before = p.eval("document.querySelectorAll('[data-test^=notification-list-item]').length").await.as_u64().unwrap();
        person_clicks(&p, "[data-test^=notification-mark-read]").await;
        p.wait_for(&format!("document.querySelectorAll('[data-test^=notification-list-item]').length === {}", before - 1)).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if diag { println!("=== diagnosis ===
{}", serde_json::to_string_pretty(&p.eval("window.__diag").await).unwrap()); }
    }))
    .await
    .unwrap();
    println!("handlers (A29, 2 ms): capturing {:.2} ms max, intent {:.2} ms max (the press's own work included); verified at the start of a press {}", o.stats.capture_ms_max, o.stats.intent_ms_max, o.stats.locators_at_press);
    let recorded_api_calls = std::fs::read_to_string(&log).unwrap().lines().filter(|l| l.contains(" /")).count();
    let recorded_unexpected = frontend_hits()["unexpected"].as_u64().unwrap();
    drop(api); // the API is gone from here on
    let trap = Trap::listen(3001);

    let session = FileStore::new(o.session_dir.parent().unwrap()).load(o.session_dir.file_name().unwrap().to_str().unwrap()).unwrap();
    let actions: Vec<&Action> = session.records.iter().filter_map(|r| match &r.event { Event::Action(a) => Some(a), _ => None }).collect();
    println!("=== recording {} ===\n{} records, {} actions, the API served {recorded_api_calls} requests, the file server saw {recorded_unexpected} request(s) that were not files or pages {}", session.id, session.records.len(), actions.len(), frontend_hits()["last"]);
    for a in &actions {
        println!("  {} {:?} {:<40} {:?} | ahead: {}", a.id, a.action, a.locator().map_or("(no verified locator)", |l| l.code.as_str()), a.resolution, a.ahead);
    }
    for r in &session.records {
        match &r.event {
            Event::Exchange(e) if tf_analyze::is_api(e) || e.method != "GET" => println!("  {:<7} {:<8} {} {:?} {:?} issued during the dispatch of action {:?} | {:?}", e.method, e.resource_type, e.url, e.status, e.body, e.issued_by, e.attribution),
            Event::Warning { code, detail } => println!("  warning {code:?}: {detail}"),
            Event::Navigation { url } => println!("  document {url}"),
            _ => {}
        }
    }

    let (code, text, project) = generate(&o.session_dir, &[]);
    println!("=== generate (exit {code}) ===\n{text}\n=== flow.spec.ts ===\n{}", std::fs::read_to_string(project.join("flow.spec.ts")).unwrap_or_default());
    let gen = json_file(&project.join("traceforge-report.json"));

    let (code, text, r) = verify(&project, "http://localhost:3000", &[], &[("TF_SECRET_STEP_2", "s3cret")]);
    println!("=== verify (exit {code}) ===\n{text}\n=== traceforge-replay.json ===\n{}", serde_json::to_string_pretty(&r).unwrap());

    // ── Day 6 diagnostic, NOT TraceForge output: the generated test with each step TraceForge could not generate
    // written by hand, as a person finishing the test would, using the selectors this test drove the recording
    // with and no recorded-element evidence (target null). The steps TraceForge did generate stay exactly as
    // generated. Run through `traceforge verify` with the API still stopped, it shows what the recorded fixtures do
    // once every step can run: request matching and the frontend environment, apart from locator verification. ──
    let script = [("fill", "#username", "Heath93"), ("fill", "#password", "s3cret"), ("click", "[data-test=signin-submit]", ""), ("click", "[data-test=sidenav-bankaccounts]", ""),
        ("click", "[data-test=bankaccount-new]", ""), ("fill", "#bankaccount-bankName-input", "TraceForge Bank"), ("fill", "#bankaccount-routingNumber-input", "987654321"),
        ("fill", "#bankaccount-accountNumber-input", "123456789"), ("click", "[data-test=bankaccount-submit]", ""), ("click", "[data-test=sidenav-home]", ""),
        ("click", "[data-test=nav-personal-tab]", ""), ("click", "[data-test=nav-top-notifications-link]", ""), ("click", "[data-test^=notification-mark-read]", "")];
    assert_eq!(script.len(), actions.len(), "one hand-written step per recorded action");
    let diag_dir = write_steps_by_hand(&project, &gen, &script);
    let (dcode, dtext, d) = verify(&diag_dir, "http://localhost:3000", &[], &[("TF_SECRET_STEP_2", "s3cret")]);
    let ids = |v: &Value| v.as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_u64().or_else(|| x["fixture"].as_u64())).collect::<Vec<_>>());
    println!("=== diagnostic replay, unresolved steps written by hand (exit {dcode}) ===\n{dtext}\nserved fixtures {:?} of {}; missing {:?}; unexpected requests {}; timeouts {}; failures {}",
        ids(&d["served_fixtures"]), gen["fixtures"].as_array().map_or(0, Vec::len), ids(&d["missing_fixtures"]), d["unexpected_requests"], d["timeouts"], strings(&d["failures"]));
    // With every step able to run, every recorded call is made and answered from the recording, nothing else is asked
    // for, and the steps TraceForge generated still prove their targets are the recorded elements.
    assert_eq!(ids(&d["served_fixtures"]).len(), gen["fixtures"].as_array().unwrap().len(), "every fixture served: missing {:?}, unexpected {}", ids(&d["missing_fixtures"]), d["unexpected_requests"]);
    assert!(d["unexpected_requests"].as_array().unwrap().is_empty() && d["failures"].as_array().unwrap().is_empty() && d["timeouts"].as_array().unwrap().is_empty(), "{}", dtext);
    assert!(dtext.contains(&format!("{n} of {n} executed targets proven to be the recorded element", n = gen["generated_actions"].as_array().map_or(0, Vec::len))), "{dtext}");
    let after = frontend_hits();
    let count = |v: &Value, k: &str| v[k].as_array().map_or(0, Vec::len);
    println!("=== run summary ===\nsession {} | recorded actions {} | generated actions {} | expected requests {} | fixtures served {} | failed or unmatched requests {} | connections to port 3001 {} | requests to the file server that were not files or pages {} | status {}",
        session.id, actions.len(), count(&gen, "generated_actions"), count(&r, "expected_requests"), count(&r, "served_fixtures"), count(&r, "unexpected_requests") + count(&r, "missing_fixtures"),
        trap.hits(), after["unexpected"].as_u64().unwrap() - recorded_unexpected, r["status"]);
    // Whatever the replay's verdict, nothing may have reached where the API was, or asked the file server for anything but files.
    assert_eq!(trap.hits(), 0, "port 3001 was contacted: {:?}", trap.said());
    assert_eq!(after["unexpected"].as_u64().unwrap(), recorded_unexpected, "the file server was asked for something that is not a file or a page: {}", after["last"]);
    // A30's press boundary (Day 8): every action of this flow has a verified locator, and the generated test passes
    // with the API stopped. The reports say which steps were verified on the page as it was when their press began.
    let at_press = actions.iter().filter(|a| matches!(a.resolution, Resolution::Verified { when: ResolvedWhen::AtPressStart, .. })).count();
    let reported = |v: &Value, k: &str| v[k].as_array().unwrap().iter().filter(|s| s["locator_verified"] == "at_press_start").count();
    println!("verified at the start of their press: {at_press} of {}", actions.len());
    assert_eq!((gen["status"].as_str(), r["status"].as_str()), (Some("complete"), Some("passed")), "{text}");
    assert!(at_press > 0 && reported(&gen, "generated_actions") == at_press && reported(&r, "executed_actions") == at_press, "{at_press} {gen} {r}");
    scan_dir(&project);
    drop(files);
}

/// The reference application, seeded and running: its own seed step, its API on port 3001 exactly as its
/// `start:api` script runs it (without coverage), its build on port 3000. Drop the first to stop the API.
fn rwa_up(name: &str) -> (Proc, Proc, PathBuf) {
    let rwa = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/rwa");
    assert!(rwa.join("build/index.html").exists(), "reference/rwa is not built");
    let commit = Command::new("git").args(["rev-parse", "--short", "HEAD"]).current_dir(&rwa).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&commit.stdout).trim(), "0729f68", "the pinned commit");
    std::fs::copy(rwa.join("data/database-seed.json"), rwa.join("data/database.json")).unwrap();
    let log = temp_root(&format!("{name}-log")).join("api.log");
    let api = Proc(Command::new("node").args(["node_modules/ts-node/dist/bin.js", "-P", "tsconfig.tsnode.json", "--files", "backend/app.ts"]).current_dir(&rwa).env("NODE_ENV", "development")
        .stdout(std::fs::File::create(&log).unwrap()).stderr(Stdio::null()).spawn().unwrap());
    let files = Proc(Command::new("node").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/static.js")).arg(rwa.join("build")).arg("3000").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    wait_up(3001, "/checkAuth");
    wait_up(3000, "/__hits");
    (api, files, log)
}

/// A reference workflow's drive within the testkit's drive deadline (`DRIVE_BUDGET`): every helper in it shares that
/// deadline, and when it passes the test fails and says so.
async fn reference_drive<F: Future<Output = ()>>(live: Live, what: &str, steps: impl FnOnce(Page) -> F) {
    let p = Page { cdp: live.cdp.clone(), session: live.page.clone() };
    p.clone().drive(what, steps(p)).await
}

/// Day 9, phase 0: the drive deadline of both reference workflows, made to pass mid-workflow by shortening it with
/// `TF_DRIVE_BUDGET_MS` (a deliberately failed run, not a stall). Each workflow runs as a child test process: it must
/// fail and say that the overall drive deadline expired; nothing it started may still run after it ends; a process
/// this test started outside it must survive.
/// `cargo test -p tf-cli --test replay reference_drive_deadline -- --ignored --nocapture`
#[test]
#[ignore = "needs reference/rwa built; run alone"]
fn reference_drive_deadline_fails_the_workflow_and_leaves_nothing_running() {
    let bystander = Proc(Command::new("node").args(["-e", "setInterval(() => {}, 1000)"]).spawn().unwrap());
    let dir = temp_root("replay-rwa-deadline");
    for name in ["independent_reference_application", "independent_reference_payment_flow"] {
        let started = Instant::now();
        // A file, not a pipe: a process that outlived the run and inherited a pipe would hold it open.
        let log = dir.join(format!("{name}.txt"));
        let file = std::fs::File::create(&log).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap()).args([name, "--exact", "--ignored", "--nocapture"]).env("TF_DRIVE_BUDGET_MS", "8000")
            .stdout(Stdio::from(file.try_clone().unwrap())).stderr(Stdio::from(file)).spawn().unwrap();
        let mut seen: Vec<OsProcess> = Vec::new();
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(120) {
                let _ = child.kill();
                panic!("{name}: still running after 120 s with an 8 s drive deadline");
            }
            for p in descendants(child.id()).0 { if !seen.contains(&p) { seen.push(p); } }
        }
        let (code, took, text) = (child.wait().unwrap().code(), started.elapsed(), std::fs::read_to_string(&log).unwrap());
        // Prefixed: an unprefixed "test result: FAILED" would read as this binary's own result.
        let said: Vec<String> = text.lines().filter(|l| l.contains("testkit:") || l.trim_start().starts_with("chain:") || l.trim_start().starts_with('>') || l.contains("test result")).map(|l| format!("  child| {l}")).collect();
        println!("{name}: exit {code:?} after {took:?}; {} processes seen while it ran\n{}", seen.len(), said.join("\n"));
        assert!(code != Some(0) && text.contains("test result: FAILED"), "{name}: the run was meant to fail:\n{text}");
        assert!(text.contains("the overall drive deadline expired after") && text.contains("(budget 8.0 s): reference workflow"), "{name}:\n{text}");
        assert!(!text.contains("s3cret"), "{name}: the password typed in the workflow is in what it printed");
        assert!(seen.iter().any(|p| p.role == "browser") && seen.iter().filter(|p| p.role.starts_with("node")).count() >= 2, "{name}: the browser and both servers were running: {seen:#?}");
        let mut alive = still_running(&seen).0;
        for _ in 0..20 {
            if alive.is_empty() { break; }
            std::thread::sleep(Duration::from_millis(250));
            alive = still_running(&seen).0;
        }
        assert!(alive.is_empty(), "{name}: left running after the failed run: {alive:#?}");
        assert!(http_get(3000, "/").is_none() && http_get(3001, "/checkAuth").is_none(), "{name}: something still serves on port 3000 or 3001");
        assert!(tf_capture::testkit::pid_alive(bystander.0.id()), "{name}: a process this test owns, outside the failed run, was ended");
    }
}

/// Signs in as the seeded user, as a person would, and waits for the home page with its list.
async fn sign_in(p: &Page) {
    person_types(p, "#username", "Heath93").await;
    person_types(p, "#password", "s3cret").await;
    person_clicks(p, "[data-test=signin-submit]").await;
    p.wait_for("location.pathname === '/' && !!document.querySelector('[data-test=sidenav-username]') && !!document.querySelector('[data-test^=transaction-item]')").await;
}

/// Day 6 diagnostic, NOT TraceForge output: a copy of the generated project in which each step TraceForge did not
/// generate is written by hand from `script` (one `(fill|click, selector, value)` per recorded action), with no
/// recorded-element evidence (target null). The generated steps stay exactly as generated.
fn write_steps_by_hand(project: &Path, gen: &Value, script: &[(&str, &str, &str)]) -> PathBuf {
    let diag_dir = copy_project(project, "handwritten-steps");
    let generated = std::fs::read_to_string(project.join("flow.spec.ts")).unwrap();
    let waits = |step: u64| -> Vec<u64> { gen["fixtures"].as_array().unwrap().iter().filter(|f| f["step"] == step && f["waited_for"] == true).map(|f| f["id"].as_u64().unwrap()).collect() };
    let (mut spec, mut step, mut written) = (String::new(), 0usize, vec![]);
    for line in generated.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("await test.step(\"") { step = rest.split(' ').next().unwrap().parse().unwrap_or(0); }
        if let Some(rest) = line.trim_start().strip_prefix("notGenerated(") {
            let (act, sel, value) = script[step - 1];
            let call = if act == "fill" { format!("fill({})", serde_json::to_string(value).unwrap()) } else { "click()".into() };
            let record = rest.split(',').next().unwrap();
            spec += &format!("    await tf.step({{ step: {step}, record: {record}, waits: {:?} }}, page.locator({}), el => el.{call}, null); // hand-written\n", waits(step as u64), serde_json::to_string(sel).unwrap());
            written.push(step);
        } else {
            spec += line;
            spec += "\n";
        }
    }
    println!("=== diagnostic: steps written by hand {written:?}; the others as generated ===");
    std::fs::write(diag_dir.join("flow.spec.ts"), &spec).unwrap();
    diag_dir
}

/// Day 7: a second workflow on the same application, unlike the first one: a payment to a contact found with the
/// search box, typed in two parts at a person's pace, so that the page asks the API twice with different queries
/// (the box searches on every change, 200 ms debounced) where the recorder may see one fill; then an amount, a
/// note, the payment, and back to the list. Same method as above: real input, generated through the binary,
/// replayed with the API stopped, then the diagnostic with the unresolved steps written by hand. What it measures
/// is printed; what it asserts is isolation and that the verdicts agree with what was generated.
///
/// `cargo test -p tf-cli --test replay independent_reference_payment -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs reference/rwa built; run alone"]
async fn independent_reference_payment_flow() {
    let (api, files, log) = rwa_up("replay-rwa-pay");
    let frontend_hits = || -> Value { serde_json::from_str(http_get(3000, "/__hits").unwrap().split("\r\n\r\n").nth(1).unwrap()).unwrap() };
    let has = |sel: &str| format!("!!document.querySelector('{sel}')");
    let diag = std::env::var_os("TF_DIAG").is_some(); // see diag.js
    let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: "http://localhost:3000/".into(), data_dir: temp_root("replay-rwa-pay"), limits: Default::default(), write_delay: Duration::ZERO }, |live| reference_drive(live, "reference workflow 2 (payment)", |p| async move {
        p.call("Emulation.setDeviceMetricsOverride", json!({"width": 1280, "height": 720, "deviceScaleFactor": 1, "mobile": false})).await.unwrap();
        p.wait_for(&has("#username")).await;
        if diag { p.eval(include_str!("diag.js")).await; }
        p.settle().await;
        sign_in(&p).await;
        person_clicks(&p, "[data-test=nav-top-new-transaction]").await;
        p.wait_for(&format!("location.pathname === '/transaction/new' && {}", has("[data-test^=user-list-item]"))).await;
        person_types(&p, "#user-list-search-input", "Da").await;
        person_types(&p, "#user-list-search-input", "rrel").await;
        // Darrel Ortiz (seeded user Dina20): the search is fuzzy, so others may be listed with him.
        p.wait_for(&has("[data-test=user-list-item-_XblMqbuoP]")).await;
        person_clicks(&p, "[data-test=user-list-item-_XblMqbuoP]").await;
        p.wait_for(&has("#amount")).await;
        person_types(&p, "#amount", "25").await;
        person_types(&p, "#transaction-create-description-input", "Day 7 lunch").await;
        person_clicks(&p, "[data-test=transaction-create-submit-payment]").await;
        p.wait_for(&has("[data-test=new-transaction-return-to-transactions]")).await;
        person_clicks(&p, "[data-test=new-transaction-return-to-transactions]").await;
        p.wait_for(&format!("location.pathname === '/' && {}", has("[data-test^=transaction-item]"))).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if diag { println!("=== diagnosis ===\n{}", serde_json::to_string_pretty(&p.eval("window.__diag").await).unwrap()); }
    }))
    .await
    .unwrap();
    println!("handlers (A29, 2 ms): capturing {:.2} ms max, intent {:.2} ms max (the press's own work included); verified at the start of a press {}", o.stats.capture_ms_max, o.stats.intent_ms_max, o.stats.locators_at_press);
    // A recording that did not end normally measures nothing: fail rather than pass on its empty verdicts.
    assert_eq!(o.reason, EndReason::Stopped, "the recording ended as {:?} after {} records", o.reason, o.records);
    let api_log = std::fs::read_to_string(&log).unwrap();
    let recorded_unexpected = frontend_hits()["unexpected"].as_u64().unwrap();
    drop(api);
    let trap = Trap::listen(3001);

    let session = FileStore::new(o.session_dir.parent().unwrap()).load(o.session_dir.file_name().unwrap().to_str().unwrap()).unwrap();
    let actions: Vec<&Action> = session.records.iter().filter_map(|r| match &r.event { Event::Action(a) => Some(a), _ => None }).collect();
    println!("=== recording {} ===\n{} records, {} actions, the API served {} requests", session.id, session.records.len(), actions.len(), api_log.lines().filter(|l| l.contains(" /")).count());
    for l in api_log.lines().filter(|l| l.contains(" /")) {
        println!("  api: {}", l.trim());
    }
    for a in &actions {
        println!("  {} {:?} {:?} {:<40} {:?} | target {:?}", a.id, a.action, a.value, a.locator().map_or("(no verified locator)", |l| l.code.as_str()), a.resolution, a.target.as_ref().map(|t| (&t.tag, &t.attrs, &t.text)));
    }
    for r in &session.records {
        if let Event::Exchange(e) = &r.event {
            if tf_analyze::is_api(e) || e.method != "GET" {
                println!("  {:<7} {} {:?} {:?} issued during the dispatch of action {:?} | {:?}", e.method, e.url, e.status, e.body, e.issued_by, e.attribution);
            }
        }
    }

    let (code, text, project) = generate(&o.session_dir, &[]);
    println!("=== generate (exit {code}) ===\n{text}\n=== flow.spec.ts ===\n{}", std::fs::read_to_string(project.join("flow.spec.ts")).unwrap_or_default());
    let gen = json_file(&project.join("traceforge-report.json"));
    let (code, text, r) = verify(&project, "http://localhost:3000", &[], &[("TF_SECRET_STEP_2", "s3cret")]);
    println!("=== verify (exit {code}) ===\n{text}");

    // The diagnostic: each unresolved step written as a person would, from what the recording says about it
    // (the element's id, or the control this test pressed for the element's text) and the recorded value.
    let pressed = [("Sign In", "[data-test=signin-submit]"), ("New", "[data-test=nav-top-new-transaction]"), ("P: 887-309-1593", "[data-test=user-list-item-_XblMqbuoP]"),
        ("Pay", "[data-test=transaction-create-submit-payment]"), ("Return To Transactions", "[data-test=new-transaction-return-to-transactions]")];
    let script: Vec<(&str, String, String)> = actions.iter().map(|a| {
        let t = a.target.as_ref().expect("the recording describes every target");
        let sel = t.attrs.get("id").map(|id| format!("#{id}")).or_else(|| pressed.iter().find(|(k, _)| t.text.trim().starts_with(k)).map(|(_, s)| s.to_string()))
            .unwrap_or_else(|| panic!("no hand-written selector for {t:?}"));
        let act = if a.action == ActionKind::Fill { "fill" } else { "click" };
        (act, sel, if a.secret { "s3cret".into() } else { a.value.clone().unwrap_or_default() })
    }).collect();
    let script: Vec<(&str, &str, &str)> = script.iter().map(|(a, s, v)| (*a, s.as_str(), v.as_str())).collect();
    let diag_dir = write_steps_by_hand(&project, &gen, &script);
    let (dcode, dtext, d) = verify(&diag_dir, "http://localhost:3000", &[], &[("TF_SECRET_STEP_2", "s3cret")]);
    let ids = |v: &Value| v.as_array().map_or(vec![], |a| a.iter().filter_map(|x| x.as_u64().or_else(|| x["fixture"].as_u64())).collect::<Vec<_>>());
    let total = gen["fixtures"].as_array().map_or(0, Vec::len);
    println!("=== diagnostic replay, unresolved steps written by hand (exit {dcode}) ===\n{dtext}\nserved fixtures {:?} of {total}; missing {}; unexpected requests {}; timeouts {}; failures {}",
        ids(&d["served_fixtures"]), d["missing_fixtures"], d["unexpected_requests"], d["timeouts"], strings(&d["failures"]));
    let after = frontend_hits();
    let count = |v: &Value, k: &str| v[k].as_array().map_or(0, Vec::len);
    println!("=== run summary ===\nsession {} | recorded actions {} | generated actions {} | fixtures {total} | generated replay: status {}, served {} | diagnostic: status {}, served {}, missing {}, unexpected {} | connections to port 3001 {} | requests to the file server that were not files or pages {}",
        session.id, actions.len(), count(&gen, "generated_actions"), r["status"], count(&r, "served_fixtures"), d["status"], count(&d, "served_fixtures"), count(&d, "missing_fixtures"), count(&d, "unexpected_requests"),
        trap.hits(), after["unexpected"].as_u64().unwrap() - recorded_unexpected);
    // Neither replay may pass with steps TraceForge did not generate, and nothing may reach where the API was.
    assert!(gen["blocked_actions"].as_array().unwrap().is_empty() || (r["status"] != "passed" && d["status"] != "passed"), "a replay with steps that were not generated passed");
    assert_eq!(trap.hits(), 0, "port 3001 was contacted: {:?}", trap.said());
    assert_eq!(after["unexpected"].as_u64().unwrap(), recorded_unexpected, "the file server was asked for something that is not a file or a page: {}", after["last"]);
    scan_dir(&project);
    scan_dir(&diag_dir);
    drop(files);
}

/// Every file under `dir` (recursively) whose bytes hold `needle`.
fn files_holding(dir: &Path, needle: &str) -> Vec<PathBuf> {
    let mut hits = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            hits.extend(files_holding(&p, needle));
        } else if std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())) {
            hits.push(p);
        }
    }
    hits
}

/// Day 8, priority 1. A value supplied for a secret field (`TF_SECRET_STEP_n`) is typed into the page. When the
/// replay then fails, Playwright's snapshot of the failed page (`error-context.md`, also in the HTML report)
/// recorded every field's value, the password field's included. Shown first with the guard taken out of the
/// generated config (the leak), then as generated: a failure at the step right after the secret (the page changed)
/// and the test's own time limit while it waits after the secret leave no file and print nothing that holds the
/// value, and the failure is still described. `traceforge verify` keeps none of Playwright's output and switches
/// the snapshot and tracing off itself whenever a secret is supplied, even with the guard removed.
/// Not covered, by design (DAY8.md): a trace a developer switches on, and an assertion a person writes on the field.
#[tokio::test(flavor = "multi_thread")]
async fn a_supplied_secret_is_in_no_failure_artefact() {
    const SECRET: &str = "tfSynthetic-7f3a9c-Q2xVb8"; // synthetic; never a real credential
    let password = seeds().into_iter().find(|(k, _)| k == "password").unwrap().1;
    let backend = Server::start(4620);
    let session = record_flow("replay-secret", &backend, |p| async move {
        p.type_into("#username", "demo").await;
        p.type_into("#password", &password).await;
        p.click_like_a_user("[data-testid=signin]").await;
        p.wait_for(&format!("{OUT}.startsWith('Signed in')")).await;
    })
    .await;
    drop(backend);
    let (code, text, project) = generate(&session, &[]);
    assert!(code == 0 && text.starts_with("COMPLETE"), "{text}");
    let guard = "process.env.PLAYWRIGHT_NO_COPY_PROMPT = '1';";
    assert!(std::fs::read_to_string(project.join("playwright.config.ts")).unwrap().contains(guard));

    // The application as it is now, two ways. Sign-in renamed: step 3 finds nothing, right after the secret was typed.
    // Sign-in that does nothing: step 3 waits for the sign-in answer until the test's own limit ends it.
    let public = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/app/public");
    let page_as = |name: &str, change: &dyn Fn(String) -> String| {
        let dir = temp_root(&format!("replay-secret-{name}"));
        for f in std::fs::read_dir(&public).unwrap().flatten() {
            std::fs::copy(f.path(), dir.join(f.file_name())).unwrap();
        }
        let index = std::fs::read_to_string(dir.join("index.html")).unwrap();
        std::fs::write(dir.join("index.html"), change(index)).unwrap();
        dir
    };
    let renamed = Server::start_in(4621, true, &page_as("renamed", &|s| s.replace(r#"data-testid="signin""#, r#"data-testid="sign-in""#)));
    let inert = Server::start_in(4622, true, &page_as("inert", &|s| s.replace(r#"<script src="/app.js">"#, r#"<script>document.querySelector('[data-testid=signin]').addEventListener('click', e => e.stopImmediatePropagation());</script><script src="/app.js">"#)));

    let without_guard = |name: &str| {
        let dir = copy_project(&project, name);
        let config = std::fs::read_to_string(dir.join("playwright.config.ts")).unwrap();
        std::fs::write(dir.join("playwright.config.ts"), config.lines().filter(|l| !l.contains(guard)).collect::<Vec<_>>().join("\n")).unwrap();
        dir
    };
    // As a developer runs the project: Playwright's own command, the generated config, the secret supplied.
    let run = |dir: &Path, base: &str, args: &[&str], step_ms: &str| -> String {
        let out = Command::new("node").arg(modules().join("@playwright/test/cli.js")).arg("test").args(args).current_dir(dir)
            .env("TF_BASE", base).env("NODE_PATH", modules()).env("TF_SECRET_STEP_2", SECRET).env("TF_STEP_TIMEOUT_MS", step_ms)
            .env("PLAYWRIGHT_HTML_OPEN", "never").env_remove("PLAYWRIGHT_NO_COPY_PROMPT").output().unwrap();
        assert!(!out.status.success(), "the replay was meant to fail");
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
    };
    let context = |dir: &Path| std::fs::read_to_string(dir.join("test-results/flow-recorded-flow/error-context.md")).unwrap_or_default();

    // The leak, as it was: the snapshot of the failed page holds the typed secret.
    let before = without_guard("secret-unguarded");
    run(&before, &renamed.url(), &["--reporter=line"], "1500");
    let leaked = context(&before).lines().any(|l| l.trim_start().starts_with(r#"- textbox "Password""#) && l.ends_with(&format!(": {SECRET}")));
    assert!(leaked && !files_holding(&before, SECRET).is_empty(),
        "without the guard, the failed page's snapshot records the password field's value:\n{}", context(&before));

    // As generated: failing right after the secret, then by time limit while waiting after it; line and HTML reports.
    // (The step waits longer than the test may last, so the test's own limit is what ends the second one.)
    for (name, base, args, step_ms, says) in [
        ("secret-step-after", renamed.url(), vec!["--reporter=line"], "1500", "step 3 (record"),
        ("secret-timeout-after", inert.url(), vec!["--reporter=html", "--timeout", "4000"], "20000", "Test timeout of 4000ms exceeded"),
    ] {
        let dir = copy_project(&project, name);
        let printed = run(&dir, &base, &args, step_ms);
        assert!(printed.contains(says) || context(&dir).contains(says), "{name}: the failure is still described:\n{printed}");
        assert!(context(&dir).contains("# Error details"), "{name}: error-context.md is still written, with the error:\n{}", context(&dir));
        assert!(!printed.contains(SECRET), "{name}: printed:\n{printed}");
        assert_eq!(files_holding(&dir, SECRET), Vec::<PathBuf>::new(), "{name}: a file the run left holds the secret");
    }

    // `traceforge verify`, with the guard removed from the config: it turns the snapshot and tracing off itself,
    // only while a secret is supplied, and leaves none of Playwright's output in the project.
    let spied = without_guard("secret-verify");
    let spy = spied.join("spy.ndjson"); // a line from each process that loads the config: the runner, then its worker
    let mut config = std::fs::read_to_string(spied.join("playwright.config.ts")).unwrap();
    config = format!("require('fs').appendFileSync({}, JSON.stringify({{ snapshotOff: process.env.PLAYWRIGHT_NO_COPY_PROMPT ?? null, argv: process.argv }}) + '\\n');\n{config}", serde_json::to_string(&spy.to_string_lossy()).unwrap());
    std::fs::write(spied.join("playwright.config.ts"), config).unwrap();
    for (env, off) in [(vec![("TF_STEP_TIMEOUT_MS", "1500"), ("TF_SECRET_STEP_2", SECRET)], true), (vec![("TF_STEP_TIMEOUT_MS", "1500")], false)] {
        let _ = std::fs::remove_file(&spy);
        let (code, text, r) = verify(&spied, &renamed.url(), &[], &env);
        let seen: Vec<Value> = std::fs::read_to_string(&spy).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let traced_off = seen.iter().any(|p| p["argv"].as_array().unwrap().windows(2).any(|w| w[0] == "--trace" && w[1] == "off"));
        assert!(seen.len() >= 2 && seen.iter().all(|p| (p["snapshotOff"] == "1") == off) && traced_off == off, "secret supplied: {off}; {seen:?}");
        assert!(code == 1 && r["status"] == "failed" && !text.contains(SECRET), "{text}");
        assert!(!spied.join("test-results").exists() && files_holding(&spied, SECRET).is_empty(), "nothing of Playwright's output is in the project");
    }
    drop((renamed, inert));
}

/// A button in the T1 item row named `name`, located by reading the page only.
async fn person_clicks_in_row(p: &Page, name: &str, button: &str) {
    tokio::time::sleep(Duration::from_millis(400)).await;
    let at = p.eval(&format!(
        "(() => {{ const row = [...document.querySelectorAll('.item')].find(r => r.querySelector('.name').textContent.trim() === {}); \
           const b = row.querySelector({}).getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; }})()",
        serde_json::to_string(name).unwrap(), serde_json::to_string(button).unwrap())).await;
    person_presses(p, at[0].as_f64().unwrap(), at[1].as_f64().unwrap()).await;
}
/// `node <args>`: (exit code, what it printed).
fn node(args: &[&dyn AsRef<std::ffi::OsStr>]) -> (i32, String) {
    let o = Command::new("node").args(args.iter().map(|a| -> &std::ffi::OsStr { (*a).as_ref() })).output().unwrap();
    (o.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

/// Reference flow T1 of `docs/proposals/reference-flows.md` (a draft): `docker/getting-started-app` at `6b025fc`, a
/// React page and its same-origin `/items` API on SQLite, checked out outside Git (`TF_REFERENCE_TODO`; setup in
/// `tests/reference-t1/README.md`). Reset by `seed.mjs`, recorded with real input, generated through the binary;
/// then the generated project runs once, unchanged, with the API process stopped and only the app's files served.
/// A validation-only observer (`observer.cjs`, through `NODE_OPTIONS`) reads the replay page before it closes, and
/// `check.cjs` holds its record to the outcome frozen from a live run (`expected-t1.json`): without exactly one
/// record of this run and of the expected page, validation fails whatever Playwright says. The negative controls
/// below show that: the record withheld, twice, from another run, of another page, and the page after step 3.
///
/// `TF_REFERENCE_TODO=<checkout> cargo test -p tf-cli --test replay reference_flow_t1 -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the pinned todo app (TF_REFERENCE_TODO, see tests/reference-t1/README.md); run alone"]
async fn reference_flow_t1() {
    const COMMIT: &str = "6b025fc53bc7b9bef435d6b09bcd1da5a871c9cc";
    const FROZEN_SHA256: &str = "815c05e8617610425f6067ca5c3f657c431971069a825f14802a37555ce4c1a5";
    const PAGE: &str = "http://localhost:3000/";
    let t1 = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference-t1");
    let (expected, check, manifest_js) = (t1.join("expected-t1.json"), t1.join("check.cjs"), t1.join("manifest.cjs"));
    let app = PathBuf::from(std::env::var_os("TF_REFERENCE_TODO").expect("TF_REFERENCE_TODO: the todo app's checkout (tests/reference-t1/README.md)"));
    let head = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&app).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), COMMIT, "the pinned commit");
    assert!(app.join("node_modules/sqlite3").is_dir(), "npm ci has not been run in {}", app.display());
    assert_eq!(node(&[&manifest_js, &expected]).1.trim(), FROZEN_SHA256, "expected-t1.json is the file frozen from the live run");
    let frozen = json_file(&expected);
    let playwright = json_file(&modules().join("@playwright/test/package.json"))["version"].as_str().unwrap().to_string();
    let manifest = |dir: &Path| -> Value {
        let (code, text) = node(&[&manifest_js, &dir]);
        assert_eq!(code, 0, "{text}");
        serde_json::from_str(&text).unwrap()
    };
    let body = |path: &str| -> Value { serde_json::from_str(http_get(3000, path).unwrap().split("\r\n\r\n").nth(1).unwrap()).unwrap() };
    assert!(http_get(3000, "/").is_none(), "port 3000 is in use");

    // Reset, then the app with its API on the seeded database: the frozen starting state.
    let root = temp_root("reference-t1");
    let db = root.join("todo.db");
    let (code, seeded) = node(&[&t1.join("seed.mjs"), &db]);
    assert_eq!(code, 0, "{seeded}");
    let api = Proc(Command::new("node").arg(app.join("src/index.js")).env("SQLITE_DB_LOCATION", &db).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    wait_up(3000, "/items");
    assert_eq!(body("/items"), frozen["api_exchanges_in_order"][0]["response"], "the reset gives the frozen starting state");

    // Record T1: a person adds an item, completes one, removes one.
    let probe = format!("(() => {{ const module = {{}}; {}; return module.exports(); }})()", std::fs::read_to_string(t1.join("outcome.js")).unwrap());
    let after_step_3 = root.join("page-after-step-3.json");
    let saved = after_step_3.clone();
    let rows = |pred: &str| format!("(() => {{ const r = [...document.querySelectorAll('.item')].map(e => [e.querySelector('.name').textContent.trim(), e.classList.contains('completed')]); return {pred}; }})()");
    let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: PAGE.into(), data_dir: root.join("recording"), limits: Default::default(), write_delay: Duration::ZERO }, |live| async move {
        let p = Page { cdp: live.cdp.clone(), session: live.page.clone() };
        p.call("Emulation.setDeviceMetricsOverride", json!({"width": 1280, "height": 720, "deviceScaleFactor": 1, "mobile": false})).await.unwrap();
        p.wait_for(&rows("r.length === 2")).await;
        p.settle().await;
        person_types(&p, "input[placeholder='New Item']", "Pay rent").await;
        person_clicks(&p, "form button[type='submit']").await;
        p.wait_for(&rows("r.length === 3 && r[2][0] === 'Pay rent' && document.querySelector(\"input[placeholder='New Item']\").value === ''")).await;
        person_clicks_in_row(&p, "Buy milk", "button.toggles").await;
        p.wait_for(&rows("r[0][0] === 'Buy milk' && r[0][1] === true")).await;
        // The page a replay that stopped here would leave: a negative control below.
        std::fs::write(&saved, p.eval(&probe).await.to_string()).unwrap();
        person_clicks_in_row(&p, "Walk the dog", ".remove button").await;
        p.wait_for(&rows("r.length === 2 && !r.some(x => x[0] === 'Walk the dog')")).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
    })
    .await
    .unwrap();
    let s = &o.stats;
    println!("=== T1 recorded: {} records, {} API exchanges; {} actions: {} verified before the action, {} at its press, {} after, {} unresolved ===", o.records, s.api_closed, s.actions, s.locators_before, s.locators_at_press, s.locators_after, s.locators_unresolved);
    let (code, text, project) = generate(&o.session_dir, &[]);
    println!("=== generate (exit {code}) ===\n{text}");
    assert_eq!(code, 0, "T1 generates completely");
    let before = manifest(&project);

    // The API process stops; a server with only the app's files takes its port.
    drop(api);
    for _ in 0..50 {
        if http_get(3000, "/").is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(http_get(3000, "/").is_none(), "the API process is gone");
    let _files = Proc(Command::new("node").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/static.js")).arg(app.join("src/static")).arg("3000").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    wait_up(3000, "/__hits");

    // The generated project, unchanged, once, with the observer; Playwright's output and the logs outside the project.
    let run = format!("t1-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis());
    let observed = root.join("observer.ndjson");
    let observer = t1.join("observer.cjs").to_string_lossy().replace('\\', "/");
    let out = Command::new("node").arg(modules().join("@playwright/test/cli.js")).args(["test", "--reporter=json", "--output"]).arg(root.join("results")).current_dir(&project)
        .env("TF_BASE", "http://localhost:3000").env("TF_REPLAY_LOG", root.join("replay.ndjson")).env("NODE_PATH", modules())
        .env("NODE_OPTIONS", format!("--require \"{observer}\"")).env("TF_OBSERVER_OUT", &observed).env("TF_OBSERVER_RUN", &run)
        .output().unwrap();
    let report: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("no JSON report ({e}):\n{}", String::from_utf8_lossy(&out.stderr)));
    println!("=== replay, once, unchanged: Playwright {} (installed @playwright/test {playwright}), exit {:?}, stats {} ===", report["config"]["version"], out.status.code(), report["stats"]);
    let validate = |log: &Path| node(&[&check, &expected, &log, &run, &PAGE]);
    let (valid, text) = validate(&observed);
    println!("=== validation (run {run}) ===\n{text}");
    let hits = body("/__hits");
    let (escaped, other): (Vec<&str>, Vec<&str>) = hits["last"].as_array().unwrap().iter().filter_map(Value::as_str).partition(|l| l.split(' ').nth(1).is_some_and(|p| p == "/items" || p.starts_with("/items/")));
    println!("file server: {} files, {} pages, {} unexpected: {} escaped /items API request(s) {escaped:?}, {} other {other:?}", hits["files"], hits["pages"], hits["unexpected"], escaped.len(), other.len());
    let after = manifest(&project);
    println!("generated files (SHA-256), before and after the replay:");
    for (f, h) in before.as_object().unwrap() {
        println!("  {}  {f}{}", h.as_str().unwrap(), if after[f] == *h { "" } else { "  CHANGED" });
    }
    assert_eq!(report["config"]["version"], playwright.as_str(), "the Playwright that ran is the one installed");
    assert!(out.status.success() && report["stats"]["expected"] == 1 && report["stats"]["unexpected"] == 0, "the generated test passed");
    assert_eq!(valid, 0, "the observed replay page holds the frozen outcome");
    assert_eq!(hits["unexpected"].as_u64().unwrap() as usize, escaped.len() + other.len(), "the file server remembers every unexpected request");
    assert!(escaped.is_empty(), "no /items request reached the file server");
    assert_eq!(before, after, "the replay changed no generated file and added none");

    // Validation must fail without exactly one record of this run's page holding the outcome, though Playwright passed.
    let records: Vec<Value> = std::fs::read_to_string(&observed).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let is_final = |r: &Value| r["t"] == "final" && r["run"] == run.as_str();
    let with = |f: &dyn Fn(&Value) -> Vec<Value>| -> Vec<Value> { records.iter().flat_map(|r| if is_final(r) { f(r) } else { vec![r.clone()] }).collect() };
    let edit = |k: &'static str, v: Value| move |r: &Value| {
        let mut r = r.clone();
        r[k] = v.clone();
        vec![r]
    };
    let controls: [(&str, Vec<Value>); 5] = [
        ("the outcome record withheld", with(&|_| vec![])),
        ("the outcome record twice", with(&|r| vec![r.clone(), r.clone()])),
        ("the outcome record from another run (stale)", with(&edit("run", json!("an-earlier-run")))),
        ("the outcome record of another page", with(&edit("url", json!("http://localhost:3000/elsewhere")))),
        ("the page as it was after step 3", with(&edit("outcome", json_file(&after_step_3)))),
    ];
    for (i, (name, lines)) in controls.into_iter().enumerate() {
        let file = root.join(format!("negative-control-{i}.ndjson"));
        std::fs::write(&file, lines.iter().map(|l| l.to_string() + "\n").collect::<String>()).unwrap();
        let (code, text) = validate(&file);
        let failed: Vec<&str> = text.lines().filter(|l| l.starts_with("FAIL")).collect();
        println!("negative control, {name}: exit {code}; {}", failed.join(" | "));
        assert_ne!(code, 0, "validation fails with {name}");
    }
}

#[test]
fn allow_recovered_consumes_no_argument() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_traceforge"))
        .args(["verify", "--allow-recovered", "missing-project", "--timeout", "5"])
        .output().unwrap();
    assert_eq!(output.status.code(), Some(1), "valid options must reach verification");
}
