//! Async CDP client against a real Chrome. Evidence for increment 4 and the client half of A21.
use serde_json::json;
use std::time::{Duration, Instant};
use tf_capture::browser::{chrome_path, Browser};
use tf_capture::cdp::{Cdp, CdpError};
use tf_capture::testkit::{pid_alive, resume, suspend, temp_root};
use tokio::sync::mpsc::UnboundedReceiver;

fn connect(name: &str) -> (Browser, Cdp, UnboundedReceiver<serde_json::Value>) {
    let mut b = Browser::launch(&chrome_path().unwrap(), true, &temp_root(name)).unwrap();
    let (cdp, events) = Cdp::connect(b.to_browser.take().unwrap(), b.from_browser.take().unwrap());
    (b, cdp, events)
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_sessions_and_events() {
    let (_b, cdp, mut events) = connect("cdp-basic");
    let v = cdp.call("Browser.getVersion", json!({}), None).await.unwrap();
    assert!(v["product"].as_str().unwrap().starts_with("Chrome/"));

    let targets = cdp.call("Target.getTargets", json!({}), None).await.unwrap();
    let page = targets["targetInfos"].as_array().unwrap().iter().find(|t| t["type"] == "page").expect("a page target");
    let s = cdp.call("Target.attachToTarget", json!({"targetId": page["targetId"], "flatten": true}), None).await.unwrap();
    let sid = s["sessionId"].as_str().unwrap();
    cdp.call("Page.enable", json!({}), Some(sid)).await.unwrap();
    cdp.call("Page.navigate", json!({"url": "data:text/html,<h1>hi</h1>"}), Some(sid)).await.unwrap();

    let got = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(e) = events.recv().await {
            if e["method"] == "Page.frameNavigated" && e["sessionId"] == sid {
                return true;
            }
        }
        false
    })
    .await;
    assert_eq!(got, Ok(true), "no Page.frameNavigated event for the session");
    assert_eq!(cdp.pending(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_hundred_concurrent_calls_all_resolve() {
    let (_b, cdp, _events) = connect("cdp-concurrent");
    let mut set = tokio::task::JoinSet::new();
    for i in 0..200u64 {
        let cdp = cdp.clone();
        set.spawn(async move {
            let v = cdp.call("Runtime.evaluate", json!({"expression": format!("{i}*2"), "returnByValue": true}), None).await;
            (i, v)
        });
    }
    let mut ok = 0;
    while let Some(r) = set.join_next().await {
        let (_i, v) = r.unwrap();
        // Browser-level Runtime.evaluate is rejected by Chrome; what matters is that each call gets ITS reply.
        match v {
            Ok(_) | Err(CdpError::Protocol { .. }) => ok += 1,
            Err(e) => panic!("{e}"),
        }
    }
    assert_eq!(ok, 200);
    assert_eq!(cdp.pending(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn replies_are_matched_to_their_calls() {
    let (_b, cdp, _events) = connect("cdp-match");
    let targets = cdp.call("Target.getTargets", json!({}), None).await.unwrap();
    let page = targets["targetInfos"].as_array().unwrap().iter().find(|t| t["type"] == "page").unwrap();
    let s = cdp.call("Target.attachToTarget", json!({"targetId": page["targetId"], "flatten": true}), None).await.unwrap();
    let sid = s["sessionId"].as_str().unwrap().to_string();
    let mut set = tokio::task::JoinSet::new();
    for i in 0..100u64 {
        let (cdp, sid) = (cdp.clone(), sid.clone());
        set.spawn(async move {
            let v = cdp.call("Runtime.evaluate", json!({"expression": format!("{i}*2"), "returnByValue": true}), Some(&sid)).await.unwrap();
            (i, v["result"]["value"].as_u64())
        });
    }
    while let Some(r) = set.join_next().await {
        let (i, v) = r.unwrap();
        assert_eq!(v, Some(i * 2));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn protocol_errors_are_reported() {
    let (_b, cdp, _events) = connect("cdp-error");
    match cdp.call("No.SuchMethod", json!({}), None).await {
        Err(CdpError::Protocol { method, message }) => assert!(method == "No.SuchMethod" && !message.is_empty()),
        other => panic!("expected a protocol error, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hung_browser_times_out_then_recovers() {
    let (b, cdp, _events) = connect("cdp-hung");
    cdp.call("Browser.getVersion", json!({}), None).await.unwrap();

    suspend(b.pid());
    let t = Instant::now();
    let r = cdp.call_with("Browser.getVersion", json!({}), None, Duration::from_secs(1)).await;
    let waited = t.elapsed();
    println!("hung browser: call returned {r:?} after {} ms", waited.as_millis());
    assert_eq!(r, Err(CdpError::Timeout { method: "Browser.getVersion".into() }));
    assert!(waited >= Duration::from_millis(950) && waited < Duration::from_millis(1500), "{waited:?}");
    assert_eq!(cdp.pending(), 0, "a timed-out call must leave nothing behind");

    // The late reply to the timed-out call arrives after resume and must be ignored, not mis-delivered.
    resume(b.pid());
    let v = cdp.call("Browser.getVersion", json!({}), None).await.unwrap();
    assert!(v["product"].as_str().unwrap().starts_with("Chrome/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelled_call_leaves_nothing_behind() {
    let (b, cdp, _events) = connect("cdp-cancel");
    suspend(b.pid());
    let c = cdp.clone();
    let task = tokio::spawn(async move { c.call_with("Browser.getVersion", json!({}), None, Duration::from_secs(60)).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(cdp.pending(), 1);
    task.abort();
    let _ = task.await;
    assert_eq!(cdp.pending(), 0);
    resume(b.pid());
    cdp.call("Browser.getVersion", json!({}), None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_browser_fails_waiting_calls_at_once() {
    let (mut b, cdp, mut events) = connect("cdp-kill");
    let pid = b.pid();
    suspend(pid);
    let c = cdp.clone();
    let waiting = tokio::spawn(async move { c.call_with("Browser.getVersion", json!({}), None, Duration::from_secs(60)).await });
    tokio::time::sleep(Duration::from_millis(200)).await;

    let t = Instant::now();
    b.kill();
    let r = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("waiting call did not return").unwrap();
    println!("killed browser: waiting call returned {r:?} after {} ms", t.elapsed().as_millis());
    assert_eq!(r, Err(CdpError::Closed));
    assert!(t.elapsed() < Duration::from_secs(2));

    assert!(tokio::time::timeout(Duration::from_secs(2), async { while events.recv().await.is_some() {} }).await.is_ok(), "event stream must end");
    assert!(cdp.is_closed());
    assert_eq!(cdp.call("Browser.getVersion", json!({}), None).await, Err(CdpError::Closed));
    assert_eq!(cdp.notify("Browser.close", json!({}), None), Err(CdpError::Closed));
    assert!(!pid_alive(pid));
}
