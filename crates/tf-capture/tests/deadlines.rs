//! Day 9, phase 0: the test helpers' deadlines (docs/proposals/page-liveness-detection.md, section 9).
//! A page whose script never returns makes every page command wait. Helpers must then fail within their budget, a
//! nested helper must get what its parent has left, the failure must say what it can without page data, and nothing
//! the failed test started may be left running.
mod common;
use base64::Engine;
use common::Session;
use serde_json::json;
use std::any::Any;
use std::future::Future;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tf_capture::cdp::Cdp;
use tf_capture::testkit::*;

fn text(p: Box<dyn Any + Send>) -> String {
    p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
}

/// The helpers fail a test by panicking: run `f` as a task of its own and return its panic message and how long it took.
async fn failure(f: impl Future<Output = ()> + Send + 'static) -> (String, Duration) {
    let t = Instant::now();
    let e = tokio::spawn(f).await.expect_err("meant to fail");
    (text(e.into_panic()), t.elapsed())
}

/// The seconds in "expired after N s".
fn expired_after(m: &str) -> f64 {
    m.split("expired after ").nth(1).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("no expiry time in: {m}"))
}

/// A script that never returns, in the page's main world.
fn stick(p: &Page) {
    p.cdp.notify("Runtime.evaluate", json!({"expression": "for(;;){}"}), Some(&p.session)).unwrap();
}
/// No read-only command interrupts it; this one does.
async fn unstick(p: &Page) {
    p.cdp.call_with("Runtime.terminateExecution", json!({}), Some(&p.session), Duration::from_secs(5)).await.unwrap();
}

async fn renderers(cdp: &Cdp) -> Vec<u32> {
    let v = cdp.call_with("SystemInfo.getProcessInfo", json!({}), None, Duration::from_secs(5)).await.unwrap();
    v["processInfo"].as_array().unwrap().iter().filter(|p| p["type"] == "renderer").map(|p| p["id"].as_u64().unwrap() as u32).collect()
}

/// Up to `max` for every pid to be gone; returns those still running.
fn gone_within(pids: &[u32], max: Duration) -> Vec<u32> {
    let t = Instant::now();
    loop {
        let alive: Vec<u32> = pids.iter().copied().filter(|p| pid_alive(*p)).collect();
        if alive.is_empty() || t.elapsed() > max {
            return alive;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_helpers_share_their_parents_deadline_and_calls_use_what_is_left() {
    let server = Server::start(4700);
    let s = Session::start("dl-nested", &server).await;
    let p = s.page.clone();
    // Healthy: the helpers answer as before and leave no deadline behind.
    assert_eq!(p.eval("6 * 7").await, json!(42));
    p.wait_for("document.readyState === 'complete'").await;
    p.settle().await;
    assert_eq!(time_left(), None);

    stick(&p);
    // A helper inside a 3 s scope fails at 3 s, not at the end of its own 30 s; so do the helpers it calls.
    let q = p.clone();
    let (m, took) = failure(async move { q.bounded("test", "a 3 s scope", Duration::from_secs(3), q.settle()).await }).await;
    println!("{m}({took:?})\n");
    let at = expired_after(&m);
    assert!(m.contains("the deadline of test expired") && m.contains("> settle (30.0 s budget, deadline inherited") && m.contains("> eval_recorder (30.0 s budget, deadline inherited"), "{m}");
    assert!((3.0..3.5).contains(&at) && took < Duration::from_secs(3) + SNAPSHOT_BUDGET + Duration::from_secs(1), "{at} {took:?}");

    // A helper that starts 2.5 s into a 4 s scope gets the 1.5 s left, not a fresh 30 s.
    let q = p.clone();
    let (m, _) = failure(async move {
        q.bounded("test", "a 4 s scope", Duration::from_secs(4), async {
            tokio::time::sleep(Duration::from_millis(2500)).await;
            q.hover_at(10.0, 10.0).await;
        })
        .await
    })
    .await;
    println!("{m}\n");
    let at = expired_after(&m);
    assert!(m.contains("the deadline of test expired") && m.contains("> hover_at (30.0 s budget, deadline inherited, started 1."), "{m}");
    assert!((4.0..4.5).contains(&at), "{at}");

    // One CDP call gets what is left: 1.5 s, not the client's 10 s.
    let q = p.clone();
    let (m, _) = failure(async move {
        q.bounded("test", "one call", Duration::from_millis(1500), async {
            let _ = q.call("Runtime.evaluate", json!({"expression": "1"})).await;
        })
        .await
    })
    .await;
    println!("{m}\n");
    let at = expired_after(&m);
    assert!((1.5..2.0).contains(&at) && m.contains("last error: Runtime.evaluate still waiting for its reply when the deadline passed"), "{at} {m}");
    // The snapshot's three commands said what the page's state is: the browser answers, the page's script does not.
    assert!(m.contains("Browser.getVersion: answered") && m.contains("Runtime.evaluate(\"1\") on the page: timed out") && m.contains("Browser.getWindowForTarget for the page: answered"), "{m}");
    assert!(m.contains("CPU gained in about 1 s, per Chrome process: ") && m.contains("renderer "), "{m}");

    // The calls the deadlines cut short are not left waiting (the recorder's own calls come and go).
    let t = Instant::now();
    while p.cdp.pending() > 0 && t.elapsed() < Duration::from_secs(3) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(p.cdp.pending(), 0);

    // After the failures the page and the helpers work again.
    unstick(&p).await;
    assert_eq!(p.eval("1 + 1").await, json!(2));
    p.settle().await;
    let (_, stats) = s.end().await;
    assert_eq!(p.cdp.pending(), 0, "{stats:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_snapshot_is_bounded_and_says_what_it_could_not_collect() {
    let server = Server::start(4701);
    let s = Session::start("dl-frozen", &server).await;
    let (p, pid) = (s.page.clone(), s.h.browser_pid);

    // The browser process itself frozen: every command of the snapshot runs into its own timeout.
    suspend(pid);
    let q = p.clone();
    let (m, took) = failure(async move { q.bounded("test", "a frozen browser", Duration::from_secs(1), async { q.eval("1").await; }).await }).await;
    resume(pid);
    println!("{m}({took:?})\n");
    for line in ["Browser.getVersion: timed out", "Runtime.evaluate(\"1\") on the page: timed out", "Browser.getWindowForTarget for the page: timed out", "SystemInfo.getProcessInfo timed out"] {
        assert!(m.contains(line), "{line}: {m}");
    }
    assert!(took < Duration::from_secs(1) + SNAPSHOT_BUDGET + Duration::from_secs(1), "{took:?}");

    // The browser gone: every command fails at once, and says so.
    let _ = p.cdp.notify("Browser.close", json!({}), None);
    let t = Instant::now();
    while !p.cdp.is_closed() && t.elapsed() < Duration::from_secs(15) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let q = p.clone();
    let (m, took) = failure(async move { q.bounded("test", "a closed connection", Duration::from_secs(1), async { q.eval("1").await; }).await }).await;
    println!("{m}({took:?})\n");
    for line in ["last error: Runtime.evaluate connection closed", "Browser.getVersion: connection closed", "Runtime.evaluate(\"1\") on the page: connection closed", "SystemInfo.getProcessInfo connection closed"] {
        assert!(m.contains(line), "{line}: {m}");
    }
    assert!(took < Duration::from_secs(3), "{took:?}");
    let Session { h, collector, .. } = s;
    collector.await.unwrap();
    h.finished().await;
    assert!(!pid_alive(pid) && p.cdp.pending() == 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deadline_message_holds_no_page_data_and_no_seeded_secret() {
    let server = Server::start(4702);
    let s = Session::start("dl-private", &server).await;
    let p = s.page.clone();
    let seed = |k: &str| seeds().into_iter().find(|(n, _)| n == k).unwrap().1;
    let (token, password) = (seed("token"), seed("password"));
    let leaks = |m: &str| -> Vec<String> {
        seeds().into_iter().filter(|(_, v)| {
            let pct: String = v.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
            [v.clone(), pct, base64::engine::general_purpose::STANDARD.encode(v)].iter().any(|f| m.contains(f.as_str()))
        }).map(|(k, _)| k).collect()
    };
    // Seeded secrets in the address, the title, a password field and the console.
    p.eval(&format!("history.replaceState(null, '', '/?token=' + encodeURIComponent({t})); document.title = {t}; document.body.insertAdjacentHTML('beforeend', '<input id=pw type=password>'); document.getElementById('pw').value = {pw}; console.log({t}, {pw}); 1",
        t = serde_json::to_string(&token).unwrap(), pw = serde_json::to_string(&password).unwrap())).await;

    // An expression that throws, with a secret in what it waits for and in the exception's message.
    let q = p.clone();
    let expr = format!("(() => {{ throw new TypeError({} + location.href + document.title) }})()", serde_json::to_string(&password).unwrap());
    let (m, _) = failure(async move { q.bounded("test", "an exception", Duration::from_secs(1), q.wait_for(&expr)).await }).await;
    println!("{m}\n");
    assert!(m.contains("last error: the expression threw TypeError") && m.contains("[seeded secret]"), "{m}");
    assert_eq!(leaks(&m), Vec::<String>::new(), "{m}");

    // The page stuck, waiting for an expression that holds a secret.
    stick(&p);
    let q = p.clone();
    let expr = format!("document.title === {}", serde_json::to_string(&token).unwrap());
    let (m, _) = failure(async move { q.bounded("test", "a stuck page", Duration::from_secs(2), q.wait_for(&expr)).await }).await;
    println!("{m}\n");
    assert!(m.contains("> wait_for (30.0 s budget, deadline inherited") && m.contains("document.title === \"[seeded secret]\""), "{m}");
    assert_eq!(leaks(&m), Vec::<String>::new(), "{m}");
    assert!(!m.contains("localhost") && !m.contains("token="), "no address of the page: {m}");
    unstick(&p).await;
    s.end().await;
}

/// The failed test's own unwinding ends what it started, without waiting for its process to exit: a failure at a
/// deadline leaves nothing for the other tests of the same binary to run beside.
#[test]
fn a_failed_helper_unwinds_its_test_and_leaves_nothing_running() {
    let bystander = Server::start(4703); // this test's own, outside the failing one: it must survive
    type Seen = (u32, u32, Vec<u32>, Cdp, Instant); // browser, server, renderers, the CDP client, when the page got stuck
    let seen: Arc<Mutex<Option<Seen>>> = Arc::default();
    let s2 = seen.clone();
    // A test of its own, on a runtime of its own, as #[tokio::test] runs one: its panic unwinds through all of it.
    let r = std::thread::spawn(move || {
        tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async move {
            let server = Server::start(4704);
            let s = Session::start("dl-unwind", &server).await;
            stick(&s.page);
            *s2.lock().unwrap() = Some((s.h.browser_pid, server.pid(), renderers(&s.h.cdp).await, s.h.cdp.clone(), Instant::now()));
            s.page.bounded("test", "a 3 s scope", Duration::from_secs(3), s.page.settle()).await;
        })
    })
    .join();
    let m = text(r.expect_err("the test was meant to fail"));
    let (chrome, node, renderers, cdp, stuck) = seen.lock().unwrap().take().unwrap();
    let took = stuck.elapsed(); // from the page getting stuck to the failed test having returned
    println!("failed {took:?} after the page got stuck; browser {chrome}, renderers {renderers:?}, server {node}\n{m}");
    assert!(m.contains("the deadline of test expired"), "{m}");
    assert!(took < Duration::from_secs(3) + SNAPSHOT_BUDGET + Duration::from_secs(10), "{took:?}");
    // Killed by the drops that ran as it unwound: the browser's (in the capture task) and the server's.
    assert_eq!(gone_within(&[chrome, node], Duration::ZERO), Vec::<u32>::new(), "still running as the failed test returned");
    assert_eq!(gone_within(&renderers, Duration::from_secs(10)), Vec::<u32>::new(), "renderers outlived their browser");
    // Not `is_closed`: a process another test started meanwhile may hold the browser's end of the pipe (browser.rs).
    assert_eq!(cdp.pending(), 0, "CDP calls left waiting");
    let profiles = std::env::temp_dir().join("tf-tests").join(format!("dl-unwind-{}", std::process::id()));
    assert_eq!(std::fs::read_dir(&profiles).map(|d| d.count()).unwrap_or(0), 0, "the browser profile was not deleted");
    assert!(pid_alive(bystander.pid()), "a process outside the failed test was ended");
}

/// Not a test on its own: the failing test that `a_test_past_its_deadline_fails_and_its_processes_end_with_it` runs.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "helper process for a_test_past_its_deadline_fails_and_its_processes_end_with_it"]
async fn stuck_child() {
    if std::env::var_os("TF_STUCK_CHILD").is_none() {
        return;
    }
    let server = Server::start(4705);
    let s = Session::start("dl-child", &server).await;
    let mut pids = vec![s.h.browser_pid, server.pid()];
    pids.extend(renderers(&s.h.cdp).await);
    println!("PIDS {}", pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" "));
    stick(&s.page);
    println!("STUCK");
    s.page.settle().await; // the default budget
    unreachable!("settle returned on a stuck page");
}

/// A test that runs past a helper's deadline fails, as a test, with the default budget; and whether it ends by
/// failing or is killed outright (no unwinding at all), the browser and server it started end with it, through the
/// kill-on-close job the testkit puts every test process in. A process outside it survives.
#[test]
fn a_test_past_its_deadline_fails_and_its_processes_end_with_it() {
    let bystander = Server::start(4706);
    let dir = temp_root("dl-parent");
    for killed in [false, true] {
        // Files, not pipes: a process that outlived the child and inherited a pipe would hold it open.
        let (out, err) = (dir.join(format!("out-{killed}.txt")), dir.join(format!("err-{killed}.txt")));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["stuck_child", "--exact", "--ignored", "--nocapture", "--test-threads=1"])
            .env("TF_STUCK_CHILD", "1")
            .stdout(Stdio::from(std::fs::File::create(&out).unwrap()))
            .stderr(Stdio::from(std::fs::File::create(&err).unwrap()))
            .spawn()
            .unwrap();
        let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default();
        let started = Instant::now();
        let stuck = loop {
            if read(&out).lines().any(|l| l == "STUCK") {
                break Instant::now();
            }
            if started.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                panic!("the child never got stuck:\n{}{}", read(&out), read(&err));
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        // The harness prints "test stuck_child ... " on the same line, before the child's own output.
        let pids: Vec<u32> = read(&out).lines().find_map(|l| l.split_once("PIDS ").map(|x| x.1.to_string())).unwrap().split(' ').map(|p| p.parse().unwrap()).collect();
        assert!(pids.len() >= 3 && pids.iter().all(|p| pid_alive(*p)), "{pids:?}");
        if killed {
            std::thread::sleep(Duration::from_secs(3));
            child.kill().unwrap(); // TerminateProcess: no destructor runs in the child
        }
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if stuck.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                panic!("the child was still running 60 s after its page got stuck");
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let (took, printed) = (stuck.elapsed(), read(&out) + &read(&err));
        println!("killed {killed}: exit {:?} {took:?} after the page got stuck; processes {pids:?}", status.code());
        if !killed {
            // Prefixed: an unprefixed "test result: FAILED" would read as this binary's own result.
            println!("{}", printed.lines().filter(|l| l.contains("testkit:") || l.contains("test result")).map(|l| format!("  child| {l}")).collect::<Vec<_>>().join("\n"));
            assert!(status.code() == Some(101) && printed.contains("test result: FAILED"), "the test was meant to fail:\n{printed}");
            assert!(printed.contains("the deadline of settle expired after 30.") && printed.contains("(budget 30.0 s)"), "{printed}");
            assert!(took >= HELPER_BUDGET && took < HELPER_BUDGET + SNAPSHOT_BUDGET + Duration::from_secs(10), "{took:?}");
        }
        assert_eq!(gone_within(&pids, Duration::from_secs(10)), Vec::<u32>::new(), "killed {killed}: left running after the test ended");
        assert!(pid_alive(bystander.pid()), "killed {killed}: a process outside the failed test was ended");
    }
}
