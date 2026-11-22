//! A13 budgets and the A14 soak, through the production pipeline (capture + redaction + session file).
//! Timing-sensitive and long, so ignored by default. Run in release:
//!   cargo test -p tf-cli --release --test perf budgets -- --ignored --nocapture
//!   cargo test -p tf-cli --release --test perf soak -- --ignored --nocapture     (30 minutes; TF_SOAK_SECS overrides)
use serde_json::json;
use std::io::{BufRead, BufReader};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tf_capture::browser::{chrome_path, Browser};
use tf_capture::cdp::Cdp;
use tf_capture::testkit::{memory_mb, temp_root, Page, Server};
use tf_model::*;
use traceforge::record::{record, RecordOptions};

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s[s.len() / 2]
}
fn p95(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s[((s.len() as f64 * 0.95) as usize).min(s.len() - 1)]
}

/// What else the machine is doing, so a result can be read as idle or contended: (CPU load %, other chrome.exe processes).
fn machine_load() -> (f64, usize) {
    let ps = |cmd: &str| std::process::Command::new("powershell").args(["-NoProfile", "-Command", cmd]).output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok()).unwrap_or(-1.0);
    (ps("(Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average"), ps("(Get-Process chrome -ErrorAction SilentlyContinue | Measure-Object).Count") as usize)
}

/// One page load and one 40-request burst (2.2 MB of JSON); returns (load ms, burst ms) as the page measured them.
async fn measure(p: &Page, url: &str) -> (f64, f64) {
    p.eval("window.__old = 1").await;
    p.call("Page.navigate", json!({"url": url})).await.unwrap();
    p.wait_for("!window.__old && document.readyState==='complete' && performance.getEntriesByType('navigation')[0].loadEventEnd > 0").await;
    let load = p.eval("(() => { const n = performance.getEntriesByType('navigation')[0]; return n.loadEventEnd - n.startTime; })()").await.as_f64().unwrap();
    p.eval("document.querySelector('[data-testid=burst]').click(); 1").await;
    p.wait_for("window.__burstMs").await;
    (load, p.eval("window.__burstMs").await.as_f64().unwrap())
}

/// A13: at most +10 ms per page load and +2 ms per API call, against a browser with no recorder.
/// Same conditions as the spike baseline (SPIKES.md): same machine, app and server; one browser alive at a
/// time; baseline and recording blocks alternated; 15 measured runs per block after 3 warm-up runs.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "timing-sensitive; run alone in release"]
async fn budgets_page_load_and_per_api_call() {
    const ROUNDS: usize = 2;
    const RUNS: usize = 15;
    let server = Server::start(4481);
    let url = server.url() + "/";
    let (mut bl, mut bb, mut rl, mut rb) = (vec![], vec![], vec![], vec![]);
    let (mut cold_base, mut cold_rec) = (vec![], vec![]); // first load of each fresh browser
    let (cpu_before, other_chromes) = machine_load();
    let mut records = 0;
    for round in 0..ROUNDS {
        // Baseline: same Chrome, same flags, nothing attached beyond what is needed to drive the page.
        {
            let mut browser = Browser::launch(&chrome_path().unwrap(), true, &temp_root(&format!("perf-base{round}"))).unwrap();
            let (cdp, _events) = Cdp::connect(browser.to_browser.take().unwrap(), browser.from_browser.take().unwrap());
            let targets = cdp.call("Target.getTargets", json!({}), None).await.unwrap();
            let target = targets["targetInfos"].as_array().unwrap().iter().find(|t| t["type"] == "page").unwrap()["targetId"].clone();
            let sid = cdp.call("Target.attachToTarget", json!({"targetId": target, "flatten": true}), None).await.unwrap()["sessionId"].as_str().unwrap().to_string();
            let base = Page { cdp, session: sid };
            base.call("Page.enable", json!({})).await.unwrap();
            base.call("Runtime.enable", json!({})).await.unwrap();
            for i in 0..RUNS + 3 {
                let (l, b) = measure(&base, &url).await;
                if i == 0 { cold_base.push(l); }
                if i >= 3 { bl.push(l); bb.push(b); }
            }
        }
        // Recording: the full production pipeline.
        let out: Arc<Mutex<Vec<(f64, f64)>>> = Arc::default();
        let cold: Arc<Mutex<Vec<f64>>> = Arc::default();
        let (o2, c2, u) = (out.clone(), cold.clone(), url.clone());
        let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: url.clone(), data_dir: temp_root(&format!("perf-rec{round}")), limits: Default::default(), write_delay: Duration::ZERO }, |live| async move {
            let rec = Page { cdp: live.cdp.clone(), session: live.page.clone() };
            rec.wait_for("document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
            for i in 0..RUNS + 3 {
                // The recorder's cold load is the one `record` itself made; the page still holds its timing.
                if i == 0 { c2.lock().unwrap().push(rec.eval("(() => { const n = performance.getEntriesByType('navigation')[0]; return n.loadEventEnd - n.startTime; })()").await.as_f64().unwrap()); }
                let m = measure(&rec, &u).await;
                if i >= 3 { o2.lock().unwrap().push(m); }
            }
        })
        .await
        .unwrap();
        records += o.records;
        for (l, b) in out.lock().unwrap().iter() { rl.push(*l); rb.push(*b); }
        cold_rec.extend(cold.lock().unwrap().iter());
    }
    let (cpu_after, _) = machine_load();
    let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    // Contended = something else is competing for CPU. A contended result says nothing about the budget either way.
    let contended = cpu_before.max(cpu_after) > 15.0;
    let load_delta = median(&rl) - median(&bl);
    let per_call = (median(&rb) - median(&bb)) / 40.0;
    println!("A13 ({} runs each, blocks alternated, {records} records written, release build = {})", bl.len(), !cfg!(debug_assertions));
    println!("  page load   baseline median {:.1} ms (p95 {:.1})   recording median {:.1} ms (p95 {:.1})   added {:.1} ms   budget 10 ms", median(&bl), p95(&bl), median(&rl), p95(&rl), load_delta);
    println!("  page load p95 added {:.1} ms (reported, not asserted)", p95(&rl) - p95(&bl));
    println!("  cold (first load of a fresh browser, {} each)   baseline {:.1} ms   recording {:.1} ms   added {:.1} ms (reported, not asserted)", cold_base.len(), avg(&cold_base), avg(&cold_rec), avg(&cold_rec) - avg(&cold_base));
    println!("  conditions: CPU load {cpu_before:.0}% before, {cpu_after:.0}% after; {other_chromes} other chrome.exe processes; {}", if contended { "CONTENDED: not valid as acceptance evidence" } else { "idle" });
    println!("  the figures above the cold line are WARMED runs (3 warm-up loads discarded). One passing median is not acceptance: see DESIGN.md A13");
    println!("  40-call burst   baseline median {:.1} ms (p95 {:.1})   recording median {:.1} ms (p95 {:.1})   added {:.2} ms per call   budget 2 ms", median(&bb), p95(&bb), median(&rb), p95(&rb), per_call);
    assert!(load_delta <= 10.0, "page load budget exceeded: +{load_delta:.1} ms");
    assert!(per_call <= 2.0, "per-call budget exceeded: +{per_call:.2} ms");
}

/// A14: a long recording with continuous traffic. Memory stays bounded and flat, nothing is lost.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "30 minutes by default; run alone in release"]
async fn soak_recording() {
    let secs: u64 = std::env::var("TF_SOAK_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(1800);
    let server = Server::start(4482);
    let samples: Arc<Mutex<Vec<f64>>> = Arc::default();
    let s = samples.clone();
    let started = Instant::now();
    let drive_done: Arc<Mutex<Option<Instant>>> = Arc::default();
    let dd = drive_done.clone();
    let o = record(RecordOptions { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", data_dir: temp_root("soak"), limits: Default::default(), write_delay: Duration::ZERO }, |live| async move {
        let p = Page { cdp: live.cdp.clone(), session: live.page.clone() };
        p.wait_for("document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
        p.eval("window.__burstSize = 2000").await;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut n = 0u64;
        while started.elapsed() < Duration::from_secs(secs) {
            tick.tick().await;
            // Each second: 40 API calls of ~2 KB and one response carrying a fresh random token.
            p.eval("document.querySelector('[data-testid=burst]').click(); fetch('/api/token').then(r => r.text()); 1").await;
            n += 1;
            if n % 30 == 0 {
                let (now, peak) = memory_mb();
                s.lock().unwrap().push(now);
                println!("  t={:>5}s  recorder working set {now:.1} MB (peak {peak:.1})", started.elapsed().as_secs());
            }
        }
        p.wait_for("window.__burstMs").await;
        tokio::time::sleep(Duration::from_millis(800)).await;
        *dd.lock().unwrap() = Some(Instant::now());
    })
    .await
    .unwrap();
    let finalize = drive_done.lock().unwrap().unwrap().elapsed();
    let (_, peak) = memory_mb();
    let sent: serde_json::Value = serde_json::from_str(&server.get("/__hits").unwrap()).unwrap();

    // Count what reached the finalised session, streaming (the file is large).
    let (mut blobs, mut tokens, mut bad) = (0u64, 0u64, 0u64);
    for line in BufReader::new(std::fs::File::open(&o.session_file).unwrap()).lines() {
        match serde_json::from_str::<Record>(&line.unwrap()) {
            Ok(Record { event: Event::Exchange(e), .. }) if e.body == BodyState::Captured && e.url.contains("/api/blob") => blobs += 1,
            Ok(Record { event: Event::Exchange(e), .. }) if e.body == BodyState::Captured && e.url.contains("/api/token") => tokens += 1,
            Ok(_) => {}
            Err(_) => bad += 1,
        }
    }
    let size_mb = std::fs::metadata(&o.session_file).unwrap().len() as f64 / 1048576.0;
    let v = samples.lock().unwrap().clone();
    println!("A14 soak: {secs} s; server sent {} blob responses; session has {blobs} with body, {tokens} token responses; {} records; {bad} unparsable", sent["blobHits"], o.records);
    println!("  recorder peak working set {peak:.1} MB (includes finalisation); session file {size_mb:.1} MB; {} distinct secret values; finalisation took {:.1} s; copy timeouts {}", o.secrets_replaced, finalize.as_secs_f64(), o.stats.copy_timeouts);
    assert_eq!(Some(blobs), sent["blobHits"].as_u64(), "requests lost");
    assert_eq!(bad, 0);
    assert_eq!(o.stats.copy_timeouts, 0, "the recorder fell behind: bodies timed out");
    assert!(peak < 250.0, "peak {peak:.1} MB");
    if v.len() >= 6 {
        let third = v.len() / 3;
        let avg = |x: &[f64]| x.iter().sum::<f64>() / x.len() as f64;
        let (mid, last) = (avg(&v[third..2 * third]), avg(&v[2 * third..]));
        println!("  working set, middle third avg {mid:.1} MB, last third avg {last:.1} MB");
        assert!(last <= mid * 1.25 + 10.0, "memory is still growing: {mid:.1} -> {last:.1} MB");
    }
}
