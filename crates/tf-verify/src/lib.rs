//! Replay verification: run a generated Playwright project and say, from evidence, whether it reproduced the
//! recording. Playwright judges the test (DESIGN.md D11); this crate judges the replay.
//!
//! The evidence is the log the generated route helper writes while the test runs (every step, every request,
//! every problem), set against the generation report (what the recording holds). `judge` is pure.
//!
//! * `passed` needs every check to have run and held. Anything checked and wrong is `failed`; anything that
//!   could not be checked is `incomplete`. An unexplained Playwright failure is never rounded up.
//! * Nothing here talks to a network. Playwright must already be installed; it is never downloaded.
pub mod job;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const REPORT: &str = "traceforge-replay.json";
const GENERATION_REPORT: &str = "traceforge-report.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// The replay ran to its end and every required check held.
    Passed,
    /// The replay ran and at least one check did not hold.
    Failed,
    /// Nothing checked was wrong, but part of the recording could not be checked.
    Incomplete,
    /// The replay could not be started.
    Blocked,
    /// A project exists and has not been replayed since it was generated.
    NotRun,
}

#[derive(Debug, Clone)]
pub struct Options {
    /// Where the application's own files are served. Default: where it was recorded.
    pub base: Option<String>,
    /// A `node_modules` directory holding `@playwright/test`. Default: the project's own.
    pub modules: Option<PathBuf>,
    /// The whole run is stopped, every process of it, after this long.
    pub timeout: Duration,
    pub allow_recovered: bool,
    /// Extra environment for the test process (`TF_STEP_TIMEOUT_MS`, `TF_SECRET_STEP_n`).
    pub env: Vec<(String, String)>,
}
impl Default for Options {
    fn default() -> Self {
        Options { base: None, modules: None, timeout: Duration::from_secs(120), allow_recovered: false, env: Vec::new() }
    }
}

/// What running Playwright gave back.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub base: String,
    pub playwright: String,
    /// The run exceeded `Options::timeout` and its job object was ended.
    pub killed_after: Option<Duration>,
    /// How long ending the replay's job took until none of its processes was left.
    pub stop_ms: Option<u64>,
    /// Processes of the replay still running after the runner had exited, which were then ended.
    pub left_running: usize,
    /// The replay's processes could not be confirmed stopped: what is known about them. A failure.
    pub not_stopped: Option<String>,
    /// Playwright's own verdict on the test: `passed`, `failed`, `timedOut`... `None` when it reported nothing.
    pub outcome: Option<String>,
    pub errors: Vec<String>,
    pub startup_ms: Option<u64>,
    pub execution_ms: Option<u64>,
    pub total_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub status: Status,
    /// True only for `passed`: the test was executed and everything the recording holds was checked.
    pub replay_verified: bool,
    pub session: Value,
    /// `finalized` or `recovered`. A recovered session is never `passed`.
    pub trust: Value,
    pub generator_version: Value,
    pub playwright_version: String,
    pub base_url: String,
    /// Why the replay could not start. Empty unless `blocked`.
    pub blocked_reasons: Vec<String>,
    pub executed_actions: Vec<Value>,
    /// Executed, and the element acted on was proven to be the recorded one.
    pub verified_actions: Vec<Value>,
    pub failed_actions: Vec<Value>,
    /// Recorded actions that were not executed: not generated, or the replay stopped before them.
    pub missing_actions: Vec<Value>,
    pub expected_requests: Vec<Value>,
    /// Every call the page made that was a recorded one, with how many times.
    pub matched_requests: Vec<Value>,
    pub served_fixtures: Vec<Value>,
    pub missing_fixtures: Vec<Value>,
    pub unexpected_requests: Vec<Value>,
    /// Everything that was allowed to reach a server, and everything that was stopped from reaching one.
    pub external_requests: Value,
    pub locator_failures: Vec<Value>,
    pub timeouts: Vec<Value>,
    pub documents: Value,
    pub warnings: Vec<String>,
    /// What was checked and found wrong.
    pub failures: Vec<String>,
    /// What could not be checked.
    pub gaps: Vec<String>,
    /// What supports the status.
    pub evidence: Vec<String>,
    /// The four kinds of checking, kept apart: replaying clicks is not asserting that the application is right.
    pub checks: Value,
    pub timing_ms: Value,
}

fn empty(gen: &Value, run: &Run, status: Status) -> Report {
    Report {
        status, replay_verified: false, session: gen["session"]["id"].clone(), trust: gen["session"]["trust"].clone(), generator_version: gen["generator_version"].clone(),
        playwright_version: run.playwright.clone(), base_url: run.base.clone(), blocked_reasons: vec![], executed_actions: vec![], verified_actions: vec![], failed_actions: vec![],
        missing_actions: vec![], expected_requests: vec![], matched_requests: vec![], served_fixtures: vec![], missing_fixtures: vec![], unexpected_requests: vec![],
        external_requests: Value::Null, locator_failures: vec![], timeouts: vec![], documents: Value::Null, warnings: vec![], failures: vec![], gaps: vec![], evidence: vec![],
        checks: Value::Null, timing_ms: json!({"startup": run.startup_ms, "execution": run.execution_ms, "stop": run.stop_ms, "total": run.total_ms}),
    }
}

fn list(v: &Value, key: &str) -> Vec<Value> {
    v[key].as_array().cloned().unwrap_or_default()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn plus(mut v: Value, key: &str, value: Value) -> Value {
    v[key] = value;
    v
}

/// The verdict. `gen`: the generation report. `log`: the helper's log, in order.
pub fn judge(gen: &Value, log: &[Value], run: &Run) -> Report {
    let mut r = empty(gen, run, Status::Incomplete);
    let (mut failures, mut gaps, mut warnings): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let of = |t: &'static str| log.iter().filter(move |e| e["t"] == t);
    let (started, ended) = (of("install").next().is_some(), of("end").next().is_some());
    if !started && run.outcome.is_none() && run.killed_after.is_none() {
        r.status = Status::Blocked;
        r.blocked_reasons = vec![format!("Playwright did not run the test: {}", run.errors.first().map_or("it reported nothing", |e| e.as_str()))];
        return r;
    }

    // Actions.
    let generated = list(gen, "generated_actions");
    for a in &generated {
        let n = &a["step"];
        let entry = json!({"step": n, "record": a["seq"], "action": a["action"], "locator": a["locator"], "locator_verified": a["locator_verified"]});
        let Some(last) = of("step").filter(|e| e["step"] == *n).last() else {
            r.missing_actions.push(plus(entry, "reason", json!("the replay stopped before this step")));
            continue;
        };
        r.executed_actions.push(entry.clone());
        match text(&last["state"]) {
            "ok" if last["target"] == "verified" => r.verified_actions.push(entry),
            "ok" => gaps.push(format!("step {n}: the recording holds no evidence of this step's target, so the element acted on could not be proven to be the recorded one")),
            "failed" => {
                let (kind, error) = (text(&last["kind"]), text(&last["error"]));
                let item = plus(plus(entry, "kind", json!(kind)), "error", json!(error));
                if kind.starts_with("locator") {
                    r.locator_failures.push(item.clone());
                }
                r.failed_actions.push(item);
                if kind != "answer_timeout" { // that one is listed with the call that was not answered
                    failures.push(format!("step {n}: {error}"));
                }
            }
            _ => {
                r.timeouts.push(json!({"step": n, "what": "the step began and never finished"}));
                r.failed_actions.push(plus(entry, "error", json!("the step began and never finished")));
                if run.killed_after.is_none() {
                    failures.push(format!("step {n} began and never finished"));
                }
            }
        }
    }
    for (key, why) in [("blocked_actions", "not generated"), ("unsupported_interactions", "not recorded")] {
        for p in list(gen, key) {
            gaps.push(format!("step {} (record {}) was {why}: {}", p["step"], p["seq"], text(&p["reason"])));
            r.missing_actions.push(json!({"step": p["step"], "record": p["seq"], "action": p["what"], "reason": p["reason"]}));
        }
    }
    let begun: Vec<u64> = of("step").filter(|e| e["state"] == "begin").filter_map(|e| e["step"].as_u64()).collect();
    if begun.windows(2).any(|w| w[0] >= w[1]) {
        failures.push(format!("steps ran out of recorded order: {begun:?}"));
    }

    // Requests.
    let fixtures = list(gen, "fixtures");
    let fixture = |id: &Value| fixtures.iter().find(|f| f["id"] == *id).map(|f| json!({"fixture": f["id"], "record": f["seq"], "call": format!("{} {}", text(&f["method"]), text(&f["url"]))})).unwrap_or(json!({"fixture": id}));
    r.expected_requests = fixtures.iter().filter(|f| f["required"] != false && f["response"] != "unavailable").map(|f| plus(fixture(&f["id"]), "waited_for_by_step", if f["waited_for"] == true { f["step"].clone() } else { Value::Null })).collect();
    let mut served: Vec<Value> = Vec::new();
    for e in of("request").filter(|e| matches!(text(&e["outcome"]), "served" | "failed_as_recorded")) {
        match r.matched_requests.iter_mut().find(|m| m["fixture"] == e["fixture"]) {
            Some(m) => m["times"] = json!(m["times"].as_u64().unwrap_or(0) + 1),
            None => {
                r.matched_requests.push(plus(plus(fixture(&e["fixture"]), "times", json!(1)), "answer", if e["outcome"] == "served" { json!("the recorded response") } else { json!("failed, as it did when recorded") }));
                served.push(e["fixture"].clone());
            }
        }
    }
    r.served_fixtures = served.clone();
    for p in of("problem") {
        let (kind, what) = (text(&p["kind"]), text(&p["text"]).to_string());
        match kind {
            "timeout" => {
                r.timeouts.push(json!({"fixture": p["fixture"], "the_page_made_the_call": p["made"], "what": what}));
                failures.push(what);
            }
            "never_made" => {
                r.missing_fixtures.push(plus(fixture(&p["fixture"]), "reason", json!("the page never made this call in replay")));
                failures.push(what);
            }
            "unavailable" => gaps.push(what),
            // No recorded answer, an ambiguous one, a call too many, or a request replay refuses on principle.
            _ => {
                r.unexpected_requests.push(json!({"kind": kind, "what": what}));
                failures.push(what);
            }
        }
    }
    for f in &r.expected_requests.clone() {
        if !served.contains(&f["fixture"]) && !r.missing_fixtures.iter().any(|m| m["fixture"] == f["fixture"]) {
            r.missing_fixtures.push(plus(f.clone(), "reason", json!("the replay stopped before this call was made")));
        }
    }
    for (key, why) in [("unavailable_response_bodies", "its response was not recorded"), ("missing_fixtures", "it has no replayable answer")] {
        for p in list(gen, key) {
            gaps.push(format!("{} (record {}): {why}: {}", text(&p["what"]), p["seq"], text(&p["reason"])));
            r.missing_fixtures.push(json!({"record": p["seq"], "call": p["what"], "reason": p["reason"]}));
        }
    }
    let required_served: Vec<u64> = served.iter().filter(|id| r.expected_requests.iter().any(|f| f["fixture"] == **id)).filter_map(Value::as_u64).collect();
    if required_served.windows(2).any(|w| w[0] > w[1]) {
        warnings.push(format!("recorded calls were answered in another order than they were recorded ({required_served:?}); each call still got its own recorded answer"));
    }
    let unique = |outcome: &str| {
        let mut v: Vec<String> = of("request").filter(|e| e["outcome"] == outcome).map(|e| format!("{} {}", text(&e["method"]), text(&e["url"]))).collect();
        v.sort();
        v.dedup();
        v
    };
    let (frontend, blocked) = (unique("frontend"), unique("blocked_origin"));
    let mut unrecorded: Vec<String> = of("request").filter(|e| e["outcome"] == "frontend" && e["recorded"] == false).map(|e| format!("{} {} ({})", text(&e["method"]), text(&e["url"]), text(&e["type"]))).collect();
    unrecorded.sort();
    unrecorded.dedup();
    r.external_requests = json!({
        "fetch_or_xhr_calls_passed_to_a_server": 0,
        "application_files_fetched_from_the_base_url": frontend,
        "of_which_not_seen_in_the_recording": unrecorded,
        "refused": r.unexpected_requests.iter().filter(|u| ["api_like", "unsupported", "unexpected", "redirect", "websocket"].contains(&text(&u["kind"]))).map(|u| u["what"].clone()).collect::<Vec<_>>(),
        "requests_to_other_origins_blocked": blocked,
        "note": "The replay answers or refuses every fetch/XHR call itself. Only GET requests for the application's own files go to the base URL, and not under a path the recording shows used by API calls. Server-sent events, beacons, WebSockets, other windows, other origins and unchecked redirects are refused.",
    });
    if !unrecorded.is_empty() {
        warnings.push(format!("{} file(s) were fetched from the base URL that the recording did not see: {}", unrecorded.len(), unrecorded.join(", ")));
    }
    if !blocked.is_empty() {
        // Counted like the evidence line counts them (every request), with the distinct addresses beside: the log
        // hides query values, so many requests can share one address (Day 6: 11 avatars, 1 address, reported as "1").
        let all = of("request").filter(|e| e["outcome"] == "blocked_origin").count();
        warnings.push(format!("{all} request(s) to other origins were blocked ({} distinct address(es)); a page that needs them behaves differently", blocked.len()));
    }

    // Documents.
    let expected: Vec<String> = list(gen, "expected_documents").iter().map(|d| text(d).to_string()).collect();
    let loaded: Vec<String> = of("document").map(|e| text(&e["url"]).to_string()).collect();
    let comparable = !expected.iter().any(|d| d.contains("{{secret:"));
    r.documents = json!({"expected": expected, "loaded": loaded, "compared": comparable && ended});
    if !comparable {
        gaps.push("a document URL was redacted in the recording; the documents loaded could not be compared".into());
    } else if ended && expected != loaded {
        failures.push(format!("the page loaded other documents than were recorded: expected {expected:?}, loaded {loaded:?}"));
    }

    // What generation already knew it could not reproduce.
    for w in list(gen, "warnings") {
        let reason = match (text(&w["what"]), text(&w["reason"])) {
            ("cross_origin_frame", "") => "the page embedded a frame from another origin; what happened inside it was not recorded",
            ("web_socket_not_recorded", "") => "the page used a WebSocket; its traffic was not recorded",
            (_, reason) => reason,
        };
        let line = format!("{} (record {}): {reason}", text(&w["what"]), w["seq"]);
        if ["web_socket_not_recorded", "cross_origin_frame", "renderer_crashed", "session end"].contains(&text(&w["what"])) {
            gaps.push(line);
        } else {
            warnings.push(line);
        }
    }
    if gen["session"]["trust"] != "finalized" {
        gaps.push("the session was recovered from an interrupted recording; a replay of it is never a trusted pass".into());
    }
    if gen["coverage"] != "complete" && gaps.is_empty() {
        gaps.push("the generation report says the project does not cover the whole recording".into());
    }

    // Playwright's own verdict. A failure nothing above explains is a failure, not a gap.
    if let Some(after) = run.killed_after {
        let stopped = match (run.stop_ms, &run.not_stopped) {
            (Some(ms), _) => format!("its job object was ended, and none of its processes was left {ms} ms later"),
            (None, Some(_)) => "its job object was ended, but its processes could not be confirmed stopped".to_string(),
            (None, None) => "its processes were stopped".to_string(),
        };
        r.timeouts.push(json!({"what": format!("the whole replay did not finish within {} s; {stopped}", after.as_secs())}));
        gaps.push(format!("the replay did not finish within {} s and was stopped", after.as_secs()));
    } else if run.outcome.as_deref() != Some("passed") {
        if run.outcome.as_deref() == Some("timedOut") {
            r.timeouts.push(json!({"what": "Playwright's own time limit for the test was reached"}));
        }
        if failures.is_empty() && gaps.is_empty() {
            failures.push(format!("Playwright reported {}: {}", run.outcome.as_deref().unwrap_or("no result"), run.errors.first().map_or("no message", |e| e.lines().next().unwrap_or(""))));
        }
    } else if !ended {
        gaps.push("the test passed without reaching its final check".into());
    }

    if run.left_running > 0 {
        warnings.push(format!("{} process(es) of the replay were still running after Playwright had exited; they were ended with the replay's job object", run.left_running));
    }
    if let Some(e) = &run.not_stopped {
        failures.push(e.clone());
    }

    let (steps, calls) = (generated.len() + list(gen, "blocked_actions").len() + list(gen, "unsupported_interactions").len(), r.expected_requests.len());
    r.checks = json!({
        "interaction_replay": format!("{} of {steps} recorded actions executed, in recorded order", r.executed_actions.len() - r.failed_actions.len()),
        "network_fixture_verification": format!("{} of {calls} required recorded calls made by the page and answered from the recording; {} call(s) without a recorded answer", required_served.len(), r.unexpected_requests.len()),
        "recorded_state_verification": format!("{} of {} executed targets proven to be the recorded element (tag, attributes, text, position); documents loaded {}", r.verified_actions.len(), r.executed_actions.len(), if !comparable || !ended { "not compared" } else if expected == loaded { "as recorded" } else { "differ" }),
        "application_assertions": "none: the recording holds no evidence of what the application should show (no DOM snapshots, no assertions chosen by a person), so none is generated. A pass means the recorded interaction and traffic were reproduced, not that the application is correct.",
    });
    r.evidence = vec![
        format!("Playwright {} ran the generated test against {}: {}", run.playwright, run.base, run.outcome.as_deref().unwrap_or("no result")),
        r.checks["interaction_replay"].as_str().unwrap().to_string(),
        r.checks["recorded_state_verification"].as_str().unwrap().to_string(),
        r.checks["network_fixture_verification"].as_str().unwrap().to_string(),
        format!("0 fetch/XHR calls were passed to a server; {} request(s) for the application's own files went to the base URL; {} request(s) to other origins were blocked", of("request").filter(|e| e["outcome"] == "frontend").count(), of("request").filter(|e| e["outcome"] == "blocked_origin").count()),
    ];
    r.status = if !failures.is_empty() { Status::Failed } else if !gaps.is_empty() { Status::Incomplete } else { Status::Passed };
    r.replay_verified = r.status == Status::Passed;
    (r.failures, r.gaps, r.warnings) = (failures, gaps, warnings);
    r
}

/// `http://host:port/x` -> (`http://host:port`, `host:port`), with the scheme's default port.
fn origin(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next().filter(|h| !h.is_empty())?;
    let port = match scheme { "http" => 80, "https" => 443, _ => return None };
    Some((format!("{scheme}://{host}"), if host.rsplit(']').next().is_some_and(|h| h.contains(':')) { host.to_string() } else { format!("{host}:{port}") }))
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() { break; }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Every test result in Playwright's JSON report: the worst status and all error messages.
fn results(v: &Value, outcome: &mut Option<String>, errors: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                if k == "results" {
                    for res in v.as_array().into_iter().flatten() {
                        let status = text(&res["status"]).to_string();
                        if outcome.as_deref().map_or(true, |o| o == "passed") {
                            *outcome = Some(status);
                        }
                        errors.extend(res["errors"].as_array().into_iter().flatten().map(|e| strip_ansi(text(&e["message"]))));
                    }
                } else if k == "errors" {
                    errors.extend(v.as_array().into_iter().flatten().map(|e| strip_ansi(text(&e["message"]))));
                } else {
                    results(v, outcome, errors);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| results(v, outcome, errors)),
        _ => {}
    }
}

/// The status of a project without running anything: its last replay report, if it still has one.
pub fn status(project: &Path) -> Status {
    let read = std::fs::read_to_string(project.join(REPORT)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    match read.as_ref().map(|v| text(&v["status"])) {
        Some("passed") => Status::Passed,
        Some("failed") => Status::Failed,
        Some("incomplete") => Status::Incomplete,
        Some("blocked") => Status::Blocked,
        _ => Status::NotRun,
    }
}

/// Run the generated project in `project` and write `traceforge-replay.json` beside it.
pub fn verify(project: &Path, opts: &Options) -> Report {
    let started = Instant::now();
    let gen: Value = std::fs::read_to_string(project.join(GENERATION_REPORT)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut run = Run::default();
    let mut reasons: Vec<String> = Vec::new();
    if gen.is_null() {
        reasons.push(format!("{} is not a project TraceForge generated (no readable {GENERATION_REPORT})", project.display()));
    } else if gen["status"] == "blocked" || !project.join("flow.spec.ts").exists() {
        reasons.push("generation was blocked: there is no test to replay".into());
    }
    if !gen.is_null() && gen["session"]["trust"] != "finalized" && !opts.allow_recovered {
        reasons.push("the project comes from a recovered session; replay it only with explicit permission (--allow-recovered). The result is never a trusted pass".into());
    }
    let modules = opts.modules.clone().unwrap_or_else(|| project.join("node_modules"));
    let modules = match std::path::absolute(&modules) {
        Ok(path) => path,
        Err(e) => {
            reasons.push(format!("could not resolve the Playwright modules directory: {e}"));
            modules
        }
    };
    let cli = modules.join("@playwright/test/cli.js");
    run.playwright = std::fs::read_to_string(modules.join("@playwright/test/package.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| text(&v["version"]).to_string()).unwrap_or_default();
    let wanted = text(&gen["session"]["locator_engine"]).strip_prefix("playwright ").unwrap_or("");
    if !cli.exists() {
        reasons.push(format!("@playwright/test is not installed in {} (run npm install in the project, or pass --playwright <node_modules>)", modules.display()));
    } else if !gen.is_null() && run.playwright != wanted {
        reasons.push(format!("the locators were checked by Playwright {wanted}; the installed version is {}. Its selectors may mean something else", run.playwright));
    }
    match opts.base.as_deref().or(gen["session"]["target_url"].as_str()).and_then(origin) {
        Some((base, addr)) => {
            let up = addr.to_socket_addrs().ok().into_iter().flatten().any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(2)).is_ok());
            if !up {
                reasons.push(format!("nothing is serving the application at {base}. Replay needs the application's own files (not its API); serve them and pass --base <url>"));
            }
            run.base = base;
        }
        None if !gen.is_null() => reasons.push("the base URL is not an http or https URL".into()),
        None => {}
    }

    let mut report = if reasons.is_empty() {
        let (log, finished) = execute(project, &cli, &modules, opts, &mut run);
        run.total_ms = started.elapsed().as_millis() as u64;
        let mut r = judge(&gen, &log, &run);
        r.timing_ms = json!({"startup": run.startup_ms, "execution": run.execution_ms, "stop": run.stop_ms, "total": run.total_ms});
        if !finished && r.status == Status::Passed { // cannot happen: `judge` treats a killed run as a gap
            r.status = Status::Incomplete;
            r.replay_verified = false;
        }
        r
    } else {
        let mut r = empty(&gen, &run, Status::Blocked);
        r.blocked_reasons = reasons;
        r
    };
    // A value a person supplied for a secret field is theirs: it must not come back out in a report.
    redact_report(&mut report, &supplied_secrets(opts));
    let out = serde_json::to_string_pretty(&report).unwrap();
    if let Err(e) = std::fs::write(project.join(REPORT), out + "\n") {
        report.warnings.push(format!("the replay report could not be written: {e}"));
    }
    report
}

fn redact_report(report: &mut Report, secrets: &[String]) {
    if secrets.is_empty() {
        return;
    }
    fn redact(value: &mut Value, secrets: &[String]) {
        match value {
            Value::String(text) => {
                let mut rest = text.as_str();
                let mut clean = String::new();
                while let Some((at, secret)) = secrets.iter().filter_map(|s| rest.find(s).map(|i| (i, s)))
                    .min_by_key(|(i, s)| (*i, std::cmp::Reverse(s.len()))) {
                    clean.push_str(&rest[..at]);
                    clean.push_str("{{secret:supplied}}");
                    rest = &rest[at + secret.len()..];
                }
                clean.push_str(rest);
                *text = clean;
            }
            Value::Array(items) => items.iter_mut().for_each(|v| redact(v, secrets)),
            Value::Object(fields) => fields.values_mut().for_each(|v| redact(v, secrets)),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(&*report).expect("report serializes");
    for (key, field) in value.as_object_mut().unwrap() {
        if key != "status" {
            redact(field, secrets);
        }
    }
    *report = serde_json::from_value(value).expect("redaction preserves report types");
}

/// Values supplied for secret fields (`TF_SECRET_*`), from this process's environment or the options.
fn supplied_secrets(opts: &Options) -> Vec<String> {
    std::env::vars().chain(opts.env.iter().cloned()).filter(|(k, v)| k.starts_with("TF_SECRET_") && !v.is_empty()).map(|(_, v)| v).collect()
}

/// How long the replay's processes may take to be gone once its job has been ended.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// How long the replay's other processes may take to exit after the runner has. Playwright closes its browser
/// before node exits, so normally nothing is left by then.
const LINGER: Duration = Duration::from_secs(2);

/// Run Playwright in a job object of its own (see `job`), wait within the limit, end the job if it is exceeded.
/// Returns the helper's log, read once no process of the replay is left.
fn execute(project: &Path, cli: &Path, modules: &Path, opts: &Options, run: &mut Run) -> (Vec<Value>, bool) {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    // Outside the project: Playwright's failure artefacts (page snapshots) can hold what was typed into fields.
    let tmp = std::env::temp_dir().join(format!("traceforge-verify-{}-{stamp}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let (log_path, out_path, err_path) = (tmp.join("log.ndjson"), tmp.join("out.json"), tmp.join("err.txt"));
    let spawned = (|| {
        let job = job::Job::new()?;
        let mut c = Command::new("node");
        c.arg(cli).args(["test", "--reporter=json", "--output"]).arg(tmp.join("results")).current_dir(project)
            .env("TF_REPLAY_LOG", &log_path).env("TF_BASE", &run.base).env("NODE_PATH", modules).envs(opts.env.iter().cloned())
            .stdin(Stdio::null()).stdout(std::fs::File::create(&out_path)?).stderr(std::fs::File::create(&err_path)?);
        if !supplied_secrets(opts).is_empty() {
            // A supplied secret is typed into the page. Playwright's snapshot of a failed page and a trace would both
            // write it to disk (Day 8), and nothing here keeps them: neither is made, whatever the project's config says.
            c.env("PLAYWRIGHT_NO_COPY_PROMPT", "1").args(["--trace", "off"]);
        }
        // In the job before it runs; never started outside it.
        let child = job::start_in(&job, &mut c)?;
        Ok::<_, std::io::Error>((job, child))
    })();
    let (job, mut child) = match spawned {
        Ok(started) => started,
        Err(e) => {
            run.errors.push(format!("node could not be started inside the replay's own job object: {e}"));
            let _ = std::fs::remove_dir_all(&tmp);
            return (vec![], false);
        }
    };
    let began = Instant::now();
    let finished = loop {
        match child.try_wait() {
            Ok(Some(_)) => break true,
            Ok(None) if began.elapsed() < opts.timeout => std::thread::sleep(Duration::from_millis(50)),
            _ => break false,
        }
    };
    // Every process of the replay is in `job`, and nothing else is: it is stopped by ending the job, never by
    // following parent process ids (Windows reuses them).
    if !finished {
        run.killed_after = Some(opts.timeout);
        match job.stop(STOP_LIMIT) {
            Ok(took) => run.stop_ms = Some(took.as_millis() as u64),
            Err(e) => run.not_stopped = Some(e),
        }
    } else if !job.wait_empty(LINGER).unwrap_or(false) {
        run.left_running = job.active_processes().unwrap_or(0) as usize;
        if let Err(e) = job.stop(STOP_LIMIT) {
            run.not_stopped = Some(e);
        }
    }
    // Kill-on-close: whatever happened above, nothing of the replay outlives this.
    drop(job);
    drop(child);
    let read = |p: &Path| { let mut s = String::new(); let _ = std::fs::File::open(p).and_then(|mut f| f.read_to_string(&mut s)); s };
    let log: Vec<Value> = read(&log_path).lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    if let Ok(v) = serde_json::from_str::<Value>(&read(&out_path)) {
        results(&v, &mut run.outcome, &mut run.errors);
    }
    if run.outcome.is_none() {
        run.errors.extend(Some(strip_ansi(read(&err_path).trim())).filter(|e| !e.is_empty()));
    }
    let at = |t: &str| log.iter().rev().find(|e| e["t"] == t).and_then(|e| e["at"].as_u64());
    run.startup_ms = at("install").map(|a| a.saturating_sub(stamp as u64));
    run.execution_ms = at("install").zip(log.last().and_then(|e| e["at"].as_u64())).map(|(a, b)| b.saturating_sub(a));
    let _ = std::fs::remove_dir_all(&tmp);
    (log, finished)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gen() -> Value {
        json!({
            "generator_version": 2, "status": "complete", "coverage": "complete", "session": {"id": "s1", "trust": "finalized"},
            "generated_actions": [{"step": 1, "seq": 3, "action": "click", "locator": "getByRole('button')", "waits_for": [1]}, {"step": 2, "seq": 5, "action": "click", "locator": "getByText('x')", "waits_for": []}],
            "blocked_actions": [], "unsupported_interactions": [], "missing_fixtures": [], "unavailable_response_bodies": [], "warnings": [],
            "fixtures": [{"id": 1, "seq": 4, "method": "GET", "url": "/api/a", "response": "recorded", "required": true, "waited_for": true, "step": 1},
                         {"id": 2, "seq": 6, "method": "GET", "url": "/api/ping", "response": "recorded", "required": false, "waited_for": false, "step": null}],
            "expected_documents": ["/"],
        })
    }
    fn good_log() -> Vec<Value> {
        vec![json!({"t": "install"}), json!({"t": "document", "url": "/"}), json!({"t": "request", "outcome": "frontend", "method": "GET", "url": "/"}),
             json!({"t": "step", "state": "begin", "step": 1}), json!({"t": "request", "outcome": "served", "fixture": 1}), json!({"t": "step", "state": "ok", "step": 1, "target": "verified"}),
             json!({"t": "step", "state": "begin", "step": 2}), json!({"t": "step", "state": "ok", "step": 2, "target": "verified"}), json!({"t": "end"})]
    }
    fn ran(outcome: &str) -> Run {
        Run { outcome: Some(outcome.into()), playwright: "1.65.1".into(), base: "http://localhost:1".into(), ..Default::default() }
    }

    #[test]
    fn how_the_replay_was_stopped_is_reported() {
        let mut run = ran("passed");
        run.left_running = 2;
        let r = judge(&gen(), &good_log(), &run);
        assert_eq!(r.status, Status::Passed, "processes ended after the runner had exited do not change the verdict: {:?}", r.failures);
        assert!(r.warnings.contains(&"2 process(es) of the replay were still running after Playwright had exited; they were ended with the replay's job object".to_string()), "{:?}", r.warnings);

        let mut log = good_log();
        log.truncate(4);
        let run = Run { outcome: None, killed_after: Some(Duration::from_secs(6)), stop_ms: Some(42), ..ran("passed") };
        let r = judge(&gen(), &log, &run);
        let whole = |r: &Report| r.timeouts.iter().find(|t| t["what"].as_str().unwrap_or("").starts_with("the whole replay")).map(|t| t["what"].clone());
        assert_eq!(whole(&r), Some(json!("the whole replay did not finish within 6 s; its job object was ended, and none of its processes was left 42 ms later")), "{:?}", r.timeouts);
        let run = Run { not_stopped: Some("the replay's processes could not be confirmed stopped: 1 still running 10000 ms after its job was ended (process ids [7])".into()), stop_ms: None, ..run };
        let r = judge(&gen(), &log, &run);
        assert_eq!(r.status, Status::Failed);
        assert_eq!(whole(&r), Some(json!("the whole replay did not finish within 6 s; its job object was ended, but its processes could not be confirmed stopped")), "{:?}", r.timeouts);
        assert!(r.failures.iter().any(|f| f.contains("process ids [7]")), "the diagnosis is kept: {:?}", r.failures);
    }

    #[test]
    fn blocked_requests_to_other_origins_are_counted_the_same_way_in_warning_and_evidence() {
        let mut log = good_log();
        for _ in 0..3 { log.insert(2, json!({"t": "request", "outcome": "blocked_origin", "method": "GET", "url": "https://cdn.test/avatar.svg?seed=x", "type": "image"})); }
        log.insert(2, json!({"t": "request", "outcome": "blocked_origin", "method": "GET", "url": "https://cdn.test/logo.png", "type": "image"}));
        let r = judge(&gen(), &log, &ran("passed"));
        assert!(r.warnings.contains(&"4 request(s) to other origins were blocked (2 distinct address(es)); a page that needs them behaves differently".to_string()), "{:?}", r.warnings);
        assert!(r.evidence.iter().any(|e| e.ends_with("4 request(s) to other origins were blocked")), "{:?}", r.evidence);
        assert_eq!(r.external_requests["requests_to_other_origins_blocked"].as_array().unwrap().len(), 2, "the report lists each address once");
    }

    #[test]
    fn passed_only_when_everything_was_checked_and_held() {
        let r = judge(&gen(), &good_log(), &ran("passed"));
        assert_eq!((r.status, r.replay_verified, r.failures.len(), r.gaps.len()), (Status::Passed, true, 0, 0), "{r:?}");
        assert_eq!((r.executed_actions.len(), r.verified_actions.len(), r.served_fixtures.clone(), r.expected_requests.len()), (2, 2, vec![json!(1)], 1), "background polling is not required");

        // Each of these alone must take `passed` away. (what changed, expected status)
        let cases: Vec<(&str, Box<dyn Fn(&mut Value, &mut Vec<Value>, &mut Run)>, Status)> = vec![
            ("a required action was skipped", Box::new(|g, _, _| g["blocked_actions"] = json!([{"step": 3, "seq": 9, "what": "click", "reason": "no verified locator"}])), Status::Incomplete),
            ("a step never ran", Box::new(|_, l, _| l.retain(|e| e["step"] != 2 && e["t"] != "end")), Status::Incomplete),
            ("a required fixture was missing", Box::new(|g, _, _| g["unavailable_response_bodies"] = json!([{"seq": 8, "what": "GET /api/big", "reason": "too large"}])), Status::Incomplete),
            ("a call had no recorded answer", Box::new(|_, l, _| l.insert(4, json!({"t": "problem", "kind": "unmatched", "text": "no recorded answer for GET /api/zzz"}))), Status::Failed),
            ("an ambiguous match", Box::new(|_, l, _| l.insert(4, json!({"t": "problem", "kind": "ambiguous", "text": "fits recorded calls 1, 2"}))), Status::Failed),
            ("a locator could not be verified", Box::new(|_, l, _| l[5] = json!({"t": "step", "state": "failed", "step": 1, "kind": "locator_mismatch", "error": "not the recorded element"})), Status::Failed),
            ("a target without evidence", Box::new(|_, l, _| l[5]["target"] = json!("no evidence recorded")), Status::Incomplete),
            ("a required response was never served", Box::new(|_, l, _| { l.remove(4); l.insert(7, json!({"t": "problem", "kind": "never_made", "fixture": 1, "text": "recorded call 1 was never made"})); }), Status::Failed),
            ("a wait that timed out", Box::new(|_, l, _| l[4] = json!({"t": "problem", "kind": "timeout", "fixture": 1, "made": false, "text": "recorded call 1 was not answered within 10000 ms: the page never made it"})), Status::Failed),
            ("another document", Box::new(|_, l, _| l[1]["url"] = json!("/login")), Status::Failed),
            ("the final check was not reached", Box::new(|_, l, _| { l.pop(); }), Status::Incomplete),
            ("Playwright failed for a reason of its own", Box::new(|_, _, r| { r.outcome = Some("failed".into()); r.errors = vec!["Error: browser closed".into()]; }), Status::Failed),
            ("the run was killed", Box::new(|_, l, r| { l.truncate(4); r.outcome = None; r.killed_after = Some(Duration::from_secs(5)); }), Status::Incomplete),
            ("the run was killed and its processes could not be confirmed stopped", Box::new(|_, l, r| { l.truncate(4); r.outcome = None; r.killed_after = Some(Duration::from_secs(5)); r.not_stopped = Some("the replay's processes could not be confirmed stopped: 1 still running".into()); }), Status::Failed),
            ("processes left after a passing run could not be confirmed stopped", Box::new(|_, _, r| { r.left_running = 1; r.not_stopped = Some("the replay's processes could not be confirmed stopped: 1 still running".into()); }), Status::Failed),
            ("a recovered session", Box::new(|g, _, _| g["session"]["trust"] = json!("recovered")), Status::Incomplete),
            ("generation said incomplete", Box::new(|g, _, _| g["coverage"] = json!("incomplete")), Status::Incomplete),
            ("a cross-origin frame", Box::new(|g, _, _| g["warnings"] = json!([{"seq": 7, "what": "cross_origin_frame", "reason": "http://other"}])), Status::Incomplete),
        ];
        for (what, change, want) in cases {
            let (mut g, mut l, mut run) = (gen(), good_log(), ran("passed"));
            change(&mut g, &mut l, &mut run);
            let r = judge(&g, &l, &run);
            assert_eq!((r.status, r.replay_verified), (want, false), "{what}: {:?} {:?}", r.failures, r.gaps);
            assert!(!r.failures.is_empty() || !r.gaps.is_empty(), "{what}: the status has a stated reason");
        }
    }

    #[test]
    fn a_test_that_never_started_is_blocked_not_failed() {
        let r = judge(&gen(), &[], &Run { errors: vec!["Error: Cannot find module".into()], ..Default::default() });
        assert_eq!(r.status, Status::Blocked);
        assert!(r.blocked_reasons[0].contains("Cannot find module"));
    }

    #[test]
    fn report_redaction_preserves_types_and_cleans_returned_diagnostics() {
        let mut report = empty(&gen(), &Run::default(), Status::Blocked);
        report.blocked_reasons.push("blocked at 0".into());
        redact_report(&mut report, &["0".into(), "blocked".into()]);
        assert_eq!(report.status, Status::Blocked);
        assert_eq!(report.timing_ms["total"], 0);
        assert_eq!(report.blocked_reasons, ["{{secret:supplied}} at {{secret:supplied}}"]);
    }

    #[test]
    fn origins() {
        assert_eq!(origin("http://localhost:4520/x?y"), Some(("http://localhost:4520".into(), "localhost:4520".into())));
        assert_eq!(origin("https://app.test"), Some(("https://app.test".into(), "app.test:443".into())));
        assert_eq!(origin("http://[::1]:8080/"), Some(("http://[::1]:8080".into(), "[::1]:8080".into())));
        assert_eq!(origin("about:blank"), None);
    }
}
