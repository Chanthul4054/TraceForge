//! The generator, tested through the files it writes. Nothing here runs a browser: whether a generated test
//! passes is Day 4's question. What is checked is that the files are what the recording supports, that
//! Playwright's own loader accepts them, and that the generated route helper answers as recorded.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tf_codegen::*;
use tf_model::*;
use tf_store::Session;

const ORIGIN: &str = "http://app.test:3000";

/// A session under construction. `seq` is the record number; an action's id is seq + 1000.
struct B(Vec<Record>);
impl B {
    fn new() -> B {
        let mut b = B(vec![]);
        b.push(Event::SessionStarted { schema_version: SCHEMA_VERSION, browser: "chrome".into(), target_url: format!("{ORIGIN}/"), locator_engine: "playwright 1.65.1".into() });
        b.push(Event::Navigation { url: format!("{ORIGIN}/") });
        b
    }
    fn push(&mut self, event: Event) -> u64 {
        let seq = self.0.len() as u64 + 1;
        self.0.push(Record { seq, wall_ms: 1_794_000_000_000.0 + seq as f64 * 100.0, event });
        seq
    }
    /// A button named `name`, clicked, with the locator Playwright's engine would verify for it.
    fn act(&mut self, action: ActionKind, name: &str, value: Option<&str>) -> u64 {
        let l = role(name);
        self.raw(action, vec![l], verified(), value)
    }
    fn raw(&mut self, action: ActionKind, locators: Vec<Locator>, resolution: Resolution, value: Option<&str>) -> u64 {
        let id = self.0.len() as u64 + 1001;
        self.push(Event::Action(Action { id, action, locators, resolution, value: value.map(String::from), url: format!("{ORIGIN}/"), top_frame: true, ..Default::default() }))
    }
    fn api(&mut self, method: &str, path: &str, req_body: Option<&str>, res_body: &str, attribution: Attribution) -> u64 {
        self.push(Event::Exchange(Exchange {
            request_id: format!("r{}", self.0.len()), resource_type: "Fetch".into(), method: method.into(), url: format!("{ORIGIN}{path}"),
            req_headers: Headers::from([("accept".into(), "application/json".into())]), req_body: req_body.map(String::from), status: Some(200),
            res_headers: Headers::from([("content-type".into(), "application/json".into()), ("content-length".into(), "999".into()), ("Content-Encoding".into(), "gzip".into())]),
            mime: "application/json".into(), res_body: Some(res_body.into()), body: BodyState::Captured, completion: Completion::Finished, attribution, ended_ms: None, issued_by: None,
        }))
    }
    /// An API call the browser reported while `action` (a record seq) was being dispatched, left for finalisation to attribute.
    fn exchange_issued(&mut self, action: u64, method: &str, path: &str, res_body: &str) -> u64 {
        let seq = self.api(method, path, None, res_body, Attribution::Unanalyzed);
        self.exchange(seq).issued_by = Some(action + 1000);
        seq
    }
    fn exchange(&mut self, seq: u64) -> &mut Exchange {
        match &mut self.0[seq as usize - 1].event { Event::Exchange(e) => e, _ => panic!() }
    }
    fn action(&mut self, seq: u64) -> &mut Action {
        match &mut self.0[seq as usize - 1].event { Event::Action(a) => a, _ => panic!() }
    }
    fn end(mut self) -> Session {
        self.push(Event::SessionEnded { reason: EndReason::Stopped });
        Session { id: "s1".into(), records: self.0 }
    }
}
fn role(name: &str) -> Locator {
    Locator { kind: LocatorKind::Preferred, selector: format!("internal:role=button[name={}i]", serde_json::to_string(name).unwrap()), code: format!("getByRole('button', {{ name: '{name}' }})"), matches: 1, hits_target: true }
}
fn verified() -> Resolution {
    Resolution::Verified { when: ResolvedWhen::BeforeAction, resolve_ms: 1.0, queued_ms: 0.0 }
}
fn by(action_seq: u64) -> Attribution {
    Attribution::Action { action_seq, confidence: 0.95, basis: Basis::Sync }
}
fn gen(s: &Session) -> Generation {
    generate(s, &Options::default())
}
fn file<'a>(g: &'a Generation, path: &str) -> &'a str {
    &g.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path} was not generated")).text
}
fn fixtures(g: &Generation) -> Vec<Value> {
    serde_json::from_str(file(g, "flow.fixtures.json")).unwrap()
}
/// The lines of the test body that do something, in order, trimmed.
/// A generated step is one line: `tf.step({ step, record, waits: [ids] }, page.locator(..), el => el.<call>, <target>)`.
/// It is shown here as the action followed by the answers it then waits for.
fn steps(g: &Generation) -> Vec<String> {
    let mut out = Vec::new();
    for l in file(g, "flow.spec.ts").lines().map(str::trim) {
        if let Some((head, rest)) = l.split_once("] }, page.locator(").filter(|_| l.starts_with("await test.step(")) {
            let (locator, call) = rest.split_once(", el => el").unwrap();
            let call = &call[..call.rfind(", null));").or_else(|| call.rfind(", {\"tag\":")).unwrap()];
            out.push(format!("await page.locator({locator}{call}"));
            out.extend(head.rsplit_once("waits: [").unwrap().1.split(", ").filter(|w| !w.is_empty()).map(|id| format!("tf.served({id})")));
        } else if l.starts_with("await page.") || l.starts_with("notGenerated(") {
            out.push(l.trim_end_matches(';').to_string());
        }
    }
    out
}
fn click(name: &str) -> String {
    format!("await page.locator({}).click()", js(&role(name).selector))
}

fn replay_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/replay") // where @playwright/test is installed
}
fn write(g: &Generation, name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tf-codegen-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in &g.files {
        std::fs::write(dir.join(f.path), &f.text).unwrap();
    }
    dir
}
/// Playwright's own loader compiles the spec, the helper and the config and lists the test. No browser starts.
fn playwright_accepts(g: &Generation, name: &str) {
    let dir = write(g, name);
    let out = std::process::Command::new("node").arg(replay_dir().join("node_modules/@playwright/test/cli.js")).args(["test", "--list"])
        .current_dir(&dir).env("NODE_PATH", replay_dir().join("node_modules")).output().expect("node not found");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && text.contains("flow.spec.ts") && text.contains("recorded flow") && text.contains("Total: 1 test in 1 file"), "{name}: Playwright did not accept the generated project:\n{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
/// The generated helper, given these requests in this order, with its generated fixtures.
fn drive(g: &Generation, name: &str, requests: Value) -> Value {
    let dir = write(g, name);
    std::fs::write(dir.join("requests.json"), requests.to_string()).unwrap();
    let out = std::process::Command::new("node").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/drive-routes.mjs")).arg(&dir).arg(ORIGIN).output().expect("node not found");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn t01_simple_complete_session() {
    let mut b = B::new();
    let save = b.act(ActionKind::Click, "Save", None);
    b.api("POST", "/api/items?x=1", Some(r#"{"name":"a"}"#), r#"{"id":7}"#, by(save));
    let g = gen(&b.end());
    assert_eq!((g.status, g.report.coverage, g.report.replay_verified), (Status::Complete, "complete", false));
    assert_eq!(g.files.iter().map(|f| f.path).collect::<Vec<_>>(), ["flow.spec.ts", "flow.fixtures.json", "traceforge-routes.ts", "playwright.config.ts", "package.json", "README.md", ".gitignore", "traceforge-report.json"]);
    assert_eq!(steps(&g), [r#"await page.goto("/")"#.to_string(), click("Save"), "tf.served(1)".into()]);
    let spec = file(&g, "flow.spec.ts");
    assert!(spec.contains(r#"await test.step("1 click getByRole('button', { name: 'Save' })", () => tf.step({ step: 1, record: 3, waits: [1] }, page.locator("#) && spec.contains("  await tf.finish();\n  expect(tf.problems).toEqual([]);") && spec.contains("NOT been run"), "{spec}");
    assert!(!spec.contains("waitForTimeout") && spec.contains("replayVerified: false") && !spec.contains("replayVerified: true") && !spec.to_lowercase().contains("passing"), "no sleeps, and no claim that it was run");
    assert!(file(&g, "flow.fixtures.json").contains("\"confidence\": 0.95,"), "numbers are written as recorded");
    assert_eq!(fixtures(&g), vec![json!({
        "id": 1, "seq": 4, "method": "POST", "url": "/api/items?x=1", "requestHeaders": {"accept": "application/json"}, "requestBody": "{\"name\":\"a\"}",
        "response": {"status": 200, "headers": {"content-type": "application/json"}, "body": "{\"id\":7}"}, "abort": null, "unavailable": null,
        "attribution": {"outcome": "action", "action_seq": 3, "confidence": 0.95, "basis": "sync"}, "step": 1, "volatile": [], "required": true })]);
    assert!(file(&g, "playwright.config.ts").contains(r#"process.env.TF_BASE ?? "http://app.test:3000""#));
    assert_eq!(serde_json::from_str::<Value>(file(&g, "package.json")).unwrap()["devDependencies"]["@playwright/test"], "1.65.1", "the version whose engine checked the locators");
    let report: Value = serde_json::from_str(file(&g, REPORT)).unwrap();
    assert_eq!((&report["status"], &report["replay_verified"], &report["session"]["trust"]), (&json!("complete"), &json!(false), &json!("finalized")));
    assert_eq!(report["generated_actions"], json!([{"step": 1, "seq": 3, "action": "click", "locator": "getByRole('button', { name: 'Save' })", "locator_verified": "before_action", "waits_for": [1], "note": ""}]));
    playwright_accepts(&g, "t01");
}

#[test]
fn t02_every_action_kind_in_recorded_order() {
    let mut b = B::new();
    b.act(ActionKind::Fill, "Name", Some("Ada"));
    b.act(ActionKind::Select, "Colour", Some("g"));
    b.act(ActionKind::Check, "News", None);
    b.act(ActionKind::Uncheck, "News", None);
    b.act(ActionKind::Press, "Name", Some("Enter"));
    b.act(ActionKind::Click, "Next page", None);
    b.push(Event::Navigation { url: format!("{ORIGIN}/?page=2#top") }); // the link navigated
    b.act(ActionKind::Click, "Done", None);
    let pw = b.act(ActionKind::Fill, "Password", None);
    b.action(pw).secret = true;
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Complete);
    let on = |name: &str, call: &str| format!("await page.locator({}){call}", js(&role(name).selector));
    assert_eq!(steps(&g), [
        r#"await page.goto("/")"#.to_string(),
        on("Name", r#".fill("Ada")"#), on("Colour", r#".selectOption("g")"#), on("News", ".check()"), on("News", ".uncheck()"), on("Name", r#".press("Enter")"#),
        on("Next page", ".click()"),
        r#"await page.waitForURL(u => u.pathname + u.search === "/?page=2")"#.to_string(),
        on("Done", ".click()"),
        on("Password", r#".fill(process.env.TF_SECRET_STEP_8 ?? "tf-redacted")"#),
    ]);
    assert_eq!(g.report.generated_actions.iter().map(|s| (s.step, s.action.as_str())).collect::<Vec<_>>(), [(1, "fill"), (2, "select"), (3, "check"), (4, "uncheck"), (5, "press"), (6, "click"), (7, "click"), (8, "fill")]);
    assert!(g.report.generated_actions[7].note.contains("never recorded"), "a stand-in value is said to be one");
    playwright_accepts(&g, "t02");
}

#[test]
fn t03_duplicate_labels_use_each_actions_own_verified_locator() {
    let mut b = B::new();
    // Two buttons both labelled Delete: the engine verified a different locator for each.
    let row = |i: u32| Locator { kind: LocatorKind::Preferred, selector: format!("internal:role=row[name=\"Row {i} Delete\"i] >> internal:role=button"), code: format!("getByRole('row', {{ name: 'Row {i} Delete' }}).getByRole('button')"), matches: 1, hits_target: true };
    b.raw(ActionKind::Click, vec![row(1)], verified(), None);
    b.raw(ActionKind::Click, vec![row(2)], verified(), None);
    // The preferred locator matched both; only the structural one was verified. The first VERIFIED one is used.
    let css = Locator { kind: LocatorKind::Css, selector: "tr:nth-child(3) > td > button".into(), code: "locator('tr:nth-child(3) > td > button')".into(), matches: 1, hits_target: true };
    b.raw(ActionKind::Click, vec![Locator { matches: 2, ..role("Delete") }, Locator { hits_target: false, ..role("Delete") }, css.clone()], verified(), None);
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Complete);
    assert_eq!(steps(&g)[1..], [format!("await page.locator({}).click()", js(&row(1).selector)), format!("await page.locator({}).click()", js(&row(2).selector)), format!("await page.locator({}).click()", js(&css.selector))]);
    assert!(!file(&g, "flow.spec.ts").contains(&js(&role("Delete").selector)), "the ambiguous locator must not appear as code");
    playwright_accepts(&g, "t03");
}

#[test]
fn t04_unresolved_action_stops_the_test_where_it_happened() {
    let mut b = B::new();
    b.act(ActionKind::Click, "One", None);
    let lost = b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: "the page changed before the target could be verified".into() }, None);
    b.act(ActionKind::Click, "Three", None);
    let g = gen(&b.end());
    assert_eq!((g.status, g.report.coverage), (Status::Incomplete, "incomplete"));
    assert_eq!(steps(&g)[1..], [format!("{}", click("One")), format!(r#"notGenerated({lost}, "Click has no verified locator: the page changed before the target could be verified")"#), format!("{}", click("Three"))]);
    assert_eq!(g.report.blocked_actions, vec![Problem { step: Some(2), seq: lost, what: "click".into(), reason: "Click has no verified locator: the page changed before the target could be verified".into() }]);
    assert_eq!(g.report.locator_problems, g.report.blocked_actions);
    assert_eq!(g.report.generated_actions.iter().map(|s| s.step).collect::<Vec<_>>(), [1, 3], "numbering keeps the gap visible");
    assert!(file(&g, "flow.spec.ts").contains(r#"await test.step("2 NOT GENERATED click", async () => {"#));
    playwright_accepts(&g, "t04");
}

#[test]
fn t05_several_blockers_are_all_reported_and_all_in_the_test() {
    let mut b = B::new();
    let unresolved = b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: "too many actions were waiting for a locator".into() }, None);
    let upload = b.push(Event::Warning { code: WarningCode::UnsupportedFeature, detail: "file upload".into() });
    let pending = b.raw(ActionKind::Fill, vec![role("Name")], Resolution::Pending, Some("x"));
    let framed = b.act(ActionKind::Click, "In frame", None);
    b.action(framed).top_frame = false;
    let escape = b.act(ActionKind::Press, "Name", Some("Escape"));
    let valueless = b.act(ActionKind::Select, "Colour", None);
    let ok = b.act(ActionKind::Click, "Save", None);
    let gone = b.api("GET", "/api/slow", None, "", by(ok));
    (b.exchange(gone).body, b.exchange(gone).res_body) = (BodyState::Unavailable { reason: "timeout".into() }, None);
    b.push(Event::Warning { code: WarningCode::WebSocketNotRecorded, detail: "ws://app.test/ws".into() });
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Incomplete);
    assert_eq!(g.report.blocked_actions.iter().map(|p| p.seq).collect::<Vec<_>>(), [unresolved, pending, framed, escape, valueless]);
    assert_eq!(g.report.locator_problems.iter().map(|p| p.seq).collect::<Vec<_>>(), [unresolved, pending]);
    assert_eq!(g.report.unsupported_interactions.iter().map(|p| p.seq).collect::<Vec<_>>(), [upload]);
    assert_eq!(g.report.unavailable_response_bodies.iter().map(|p| (p.seq, p.reason.as_str())).collect::<Vec<_>>(), [(gone, "body could not be recorded (timeout)")]);
    assert_eq!(g.report.warnings.iter().map(|w| w.what.as_str()).collect::<Vec<_>>(), ["web_socket_not_recorded"]);
    assert_eq!(g.report.generated_actions.iter().map(|s| (s.seq, s.waits_for.clone())).collect::<Vec<_>>(), [(ok, vec![])], "a response that is not there is not waited for");
    let order: Vec<String> = steps(&g)[1..].iter().map(|l| l.split(',').next().unwrap().to_string()).collect();
    assert_eq!(order, [format!("notGenerated({unresolved}"), format!("notGenerated({upload}"), format!("notGenerated({pending}"), format!("notGenerated({framed}"), format!("notGenerated({escape}"), format!("notGenerated({valueless}"), format!("{}", click("Save"))]);
    playwright_accepts(&g, "t05");
}

#[test]
fn t06_unsupported_interaction_is_a_failing_step_not_a_gap() {
    let mut b = B::new();
    b.act(ActionKind::Click, "Open", None);
    let multi = b.push(Event::Warning { code: WarningCode::UnsupportedFeature, detail: "multi-select".into() });
    b.act(ActionKind::Click, "Close", None);
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Incomplete);
    assert_eq!(steps(&g)[1..], [format!("{}", click("Open")), format!(r#"notGenerated({multi}, "the recorder saw an interaction it does not record: multi-select")"#), format!("{}", click("Close"))]);
    assert_eq!(g.report.unsupported_interactions, vec![Problem { step: Some(2), seq: multi, what: "unsupported interaction".into(), reason: "the recorder saw an interaction it does not record: multi-select".into() }]);
    assert!(g.report.blocked_actions.is_empty());
}

#[test]
fn t07_a_step_waits_only_for_requests_the_recording_gives_it_with_confidence() {
    let mut b = B::new();
    let a = b.act(ActionKind::Click, "A", None);
    let click_b = b.act(ActionKind::Click, "B", None);
    // Issued during A's dispatch but recorded after B's click: it belongs to A, not to the nearest action.
    let a_req = b.api("GET", "/api/a", None, "1", by(a));
    let ambiguous = b.api("GET", "/api/late", None, "2", Attribution::Ambiguous { candidates: vec![Candidate { action_seq: a, score: 0.4 }, Candidate { action_seq: click_b, score: 0.6 }] });
    let weak = b.api("GET", "/api/weak", None, "3", Attribution::Action { action_seq: click_b, confidence: 0.5, basis: Basis::Window });
    let orphan = b.api("GET", "/api/orphan", None, "4", Attribution::Unattributed);
    b.api("GET", "/api/poll", None, "5", Attribution::Background);
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Complete, "uncertain causes do not remove anything from the test: every call still has its recorded answer");
    assert_eq!(steps(&g)[1..], [click("A"), "tf.served(1)".to_string(), click("B")]);
    assert_eq!(g.report.fixtures.iter().map(|f| (f.seq, f.step, f.waited_for)).collect::<Vec<_>>(), [(a_req, Some(1), true), (ambiguous, None, false), (weak, Some(2), false), (orphan, None, false), (orphan + 1, None, false)]);
    assert_eq!(g.report.attribution_review.iter().map(|p| p.seq).collect::<Vec<_>>(), [ambiguous, weak, orphan]);
    assert!(g.report.attribution_review[0].reason.contains(&format!("[{a}, {click_b}]")), "{}", g.report.attribution_review[0].reason);
    assert_eq!(fixtures(&g)[1]["attribution"]["outcome"], "ambiguous", "the uncertainty is kept in the fixture, not resolved");
    assert_eq!(fixtures(&g).len(), 5);
}

#[test]
fn t08_repeated_requests_to_one_endpoint_get_their_own_answers_in_order() {
    let mut b = B::new();
    let load = b.act(ActionKind::Click, "Load", None);
    b.api("GET", "/api/items", None, r#"["a"]"#, by(load));
    let add = b.act(ActionKind::Click, "Add", None);
    b.api("POST", "/api/items", Some(r#"{"name":"b"}"#), r#"{"id":2}"#, by(add));
    b.api("GET", "/api/items", None, r#"["a","b"]"#, Attribution::Action { action_seq: add, confidence: 0.9, basis: Basis::Chain });
    b.api("POST", "/api/items", Some(r#"{"name":"c"}"#), r#"{"id":3}"#, Attribution::Unattributed);
    let g = gen(&b.end());
    assert_eq!(steps(&g)[1..], [click("Load"), "tf.served(1)".to_string(), click("Add"), "tf.served(2)".into(), "tf.served(3)".into()]);
    let get = |body: Option<&str>| json!({"method": if body.is_some() { "POST" } else { "GET" }, "url": format!("{ORIGIN}/api/items"), "body": body});
    // list, create, list again, list a third time (recorded twice: refused, Day 4), then the two creates told apart by body.
    let out = drive(&g, "t08", json!([get(None), get(Some(r#"{"name":"b"}"#)), get(None), get(None), get(Some(r#"{"name":"c"}"#)), get(Some(r#"{"name":"zzz"}"#))]));
    assert_eq!(out["got"].as_array().unwrap().iter().map(|r| r["body"].as_str().unwrap_or("-")).collect::<Vec<_>>(), [r#"["a"]"#, r#"{"id":2}"#, r#"["a","b"]"#, "-", r#"{"id":3}"#, "-"]);
    assert_eq!((&out["got"][3], &out["got"][5]), (&json!({"abort": "failed"}), &json!({"abort": "failed"})), "a request that was never recorded is failed, not answered");
    assert_eq!(out["problems"], json!(["GET /api/items was made 3 times; the recording has it 2 time(s)", "no recorded answer for POST /api/items (recorded call 2: body /name: differs from the recording; recorded call 4: body /name: differs from the recording)"]));
    assert_eq!(out["served"], json!([1, 2, 3, 4]));
    assert_eq!(out["got"][0]["headers"], json!({"content-type": "application/json"}), "length and encoding of the original transfer are not replayed");
}

#[test]
fn overlapping_calls_receive_responses_in_request_start_order() {
    let mut b = B::new();
    let fast = b.api("GET", "/items", None, "second", Attribution::PageLoad);
    let slow = b.api("GET", "/items", None, "first", Attribution::PageLoad);
    b.0[slow as usize - 1].wall_ms = b.0[fast as usize - 1].wall_ms - 10.0;
    let g = gen(&b.end());
    let call = json!({"method": "GET", "url": format!("{ORIGIN}/items")});
    let out = drive(&g, "overlap", json!([call, call]));
    assert_eq!(out["got"][0]["body"], "first");
    assert_eq!(out["got"][1]["body"], "second");
}

#[test]
fn t09_matching_is_exact_except_where_the_recording_was_redacted() {
    let mut b = B::new();
    let go = b.act(ActionKind::Click, "Go", None);
    b.api("GET", "/api/user/{{secret:1}}/items?token={{secret:2}}&page=1", None, "first", by(go));
    b.api("POST", "/api/login", Some(r#"{"user":"ada","password":"{{secret:3}}"}"#), r#"{"token":"{{secret:2}}"}"#, by(go));
    let other = b.api("GET", "/api/x", None, "cross", Attribution::PageLoad);
    b.exchange(other).url = "https://cdn.other.test/api/x#frag".into();
    let failed = b.api("GET", "/api/down", None, "", Attribution::PageLoad);
    (b.exchange(failed).status, b.exchange(failed).body, b.exchange(failed).res_body, b.exchange(failed).completion) = (None, BodyState::NoResponse, None, Completion::Failed { error: "net::ERR_CONNECTION_REFUSED".into() });
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Complete);
    assert_eq!(fixtures(&g)[2]["url"], "https://cdn.other.test/api/x");
    assert_eq!((&fixtures(&g)[3]["response"], &fixtures(&g)[3]["abort"]), (&Value::Null, &json!("the call failed in the recording (net::ERR_CONNECTION_REFUSED)")));
    let r = |method: &str, url: &str, body: Option<&str>| json!({"method": method, "url": url, "body": body});
    let out = drive(&g, "t09", json!([
        r("GET", &format!("{ORIGIN}/api/user/42/items?token=abc.def&page=1"), None),          // redacted parts may differ
        r("GET", &format!("{ORIGIN}/api/user/42/items?token=abc&page=2"), None),              // anything else may not
        r("POST", &format!("{ORIGIN}/api/login"), Some("{ \"password\": \"hunter2\",
  \"user\": \"ada\" }")), // same JSON, other spelling
        r("POST", &format!("{ORIGIN}/api/login"), Some(r#"{"user":"bob","password":"hunter2"}"#)),
        r("GET", "https://cdn.other.test/api/x", None),
        r("GET", &format!("{ORIGIN}/api/x"), None),                                           // same path, wrong origin
        r("GET", &format!("{ORIGIN}/api/down"), None),                                        // failed in the recording: fails again
        json!({"method": "GET", "url": format!("{ORIGIN}/app.js"), "type": "script"}),        // the application itself
        json!({"method": "GET", "url": "https://tracker.test/t.js", "type": "script"}),       // nothing else leaves
    ]));
    let got: Vec<String> = out["got"].as_array().unwrap().iter().map(|r| r["body"].as_str().map(String::from).unwrap_or_else(|| r.to_string())).collect();
    assert_eq!(got, ["first", r#"{"abort":"failed"}"#, r#"{"token":"{{secret:2}}"}"#, r#"{"abort":"failed"}"#, "cross", r#"{"abort":"failed"}"#, r#"{"abort":"failed"}"#, r#"{"continue":true}"#, r#"{"abort":"blockedbyclient"}"#]);
    assert_eq!(out["problems"].as_array().unwrap().len(), 3, "{}", out["problems"]);
    assert_eq!(out["served"], json!([1, 2, 3, 4]), "a call that failed as recorded counts as answered");
}

#[test]
fn t10_unavailable_response_body_is_never_replaced_by_an_invented_one() {
    let mut b = B::new();
    let go = b.act(ActionKind::Click, "Go", None);
    let mut seqs = vec![];
    for (i, state) in [BodyState::Unavailable { reason: "timeout".into() }, BodyState::TooLarge, BodyState::SkippedStreaming, BodyState::SkippedDownload, BodyState::SkippedBinary].into_iter().enumerate() {
        let seq = b.api("GET", &format!("/api/case{i}"), None, "", by(go));
        (b.exchange(seq).body, b.exchange(seq).res_body) = (state, None);
        seqs.push(seq);
    }
    let redirect = b.api("GET", "/api/old", None, "", by(go));
    (b.exchange(redirect).status, b.exchange(redirect).completion, b.exchange(redirect).body, b.exchange(redirect).res_body) = (Some(302), Completion::Redirect, BodyState::NotRecorded, None);
    let lost = b.api("GET", "/api/lost", None, "", by(go));
    b.exchange(lost).res_body = None; // says captured, holds nothing
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Incomplete);
    assert_eq!(g.report.unavailable_response_bodies.iter().map(|p| p.seq).collect::<Vec<_>>(), seqs);
    assert_eq!(g.report.missing_fixtures.iter().map(|p| p.seq).collect::<Vec<_>>(), [redirect, lost]);
    for f in fixtures(&g) {
        assert!(f["response"].is_null() && f["abort"].is_null() && f["unavailable"].as_str().is_some_and(|r| !r.is_empty()), "{f}");
    }
    assert_eq!(steps(&g)[1..], [format!("{}", click("Go"))], "nothing waits for an answer that cannot come");
    let out = drive(&g, "t10", json!([{"method": "GET", "url": format!("{ORIGIN}/api/case0")}, {"method": "GET", "url": format!("{ORIGIN}/api/old")}]));
    assert_eq!(out["got"], json!([{"abort": "failed"}, {"abort": "failed"}]));
    assert_eq!(out["problems"], json!([format!("GET /api/case0 (record {}): the recorded response is not available: body could not be recorded (timeout)", seqs[0]), format!("GET /api/old (record {redirect}): the recorded response is not available: a redirect answered this call; redirects are not replayed")]));
    assert_eq!(out["served"], json!([]));
}

fn recovered() -> Session {
    let mut b = B::new();
    b.act(ActionKind::Click, "Save", None);
    b.push(Event::Warning { code: WarningCode::RecoveredSession, detail: "rebuilt from an interrupted recording; review before sharing".into() });
    b.push(Event::SessionEnded { reason: EndReason::Interrupted });
    Session { id: "crashed".into(), records: b.0 }
}

#[test]
fn t11_recovered_session_is_refused_unless_asked_for_and_then_marked() {
    let g = gen(&recovered());
    assert_eq!(g.status, Status::Blocked);
    assert_eq!(g.files.iter().map(|f| f.path).collect::<Vec<_>>(), [REPORT], "no project from a recovered session by default");
    assert!(g.report.blocked_reasons.len() == 1 && g.report.blocked_reasons[0].contains("recovered") && g.report.blocked_reasons[0].contains("--allow-recovered"));
    assert_eq!((g.report.session.trust, g.report.files.clone()), ("recovered", vec![REPORT]));
    assert_eq!(g.report.generated_actions.len(), 1, "the report still says what the session holds");

    let g = generate(&recovered(), &Options { allow_recovered: true });
    assert_eq!((g.status, g.report.coverage, g.report.session.trust, g.report.session.end_reason), (Status::Untrusted, "incomplete", "recovered", Some(EndReason::Interrupted)));
    assert!(file(&g, "flow.spec.ts").contains(r#"trust: "recovered", coverage: "incomplete", replayVerified: false"#));
    assert!(g.report.warnings.iter().any(|w| w.what == "session end" && w.reason.contains("did not end normally")));
    let report: Value = serde_json::from_str(file(&g, REPORT)).unwrap();
    assert_eq!(report["status"], "untrusted");
}

#[test]
fn t12_session_with_no_network_traffic() {
    let mut b = B::new();
    b.act(ActionKind::Click, "Toggle", None);
    let g = gen(&b.end());
    assert_eq!((g.status, file(&g, "flow.fixtures.json")), (Status::Complete, "[]\n"));
    assert_eq!(steps(&g)[1..], [format!("{}", click("Toggle"))]);
    assert_eq!(drive(&g, "t12", json!([{"method": "GET", "url": format!("{ORIGIN}/api/anything")}]))["got"], json!([{"abort": "failed"}]), "with no fixtures, every API call is refused");
    playwright_accepts(&g, "t12");
}

#[test]
fn t13_session_with_no_user_interactions() {
    let mut b = B::new();
    b.api("GET", "/api/boot", None, "{}", Attribution::PageLoad);
    b.push(Event::Navigation { url: format!("{ORIGIN}/home") }); // the page redirected itself
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Complete);
    assert_eq!(steps(&g), [r#"await page.goto("/")"#, r#"await page.waitForURL(u => u.pathname + u.search === "/home")"#]);
    assert!(g.report.generated_actions.is_empty() && g.report.fixtures.len() == 1);
    playwright_accepts(&g, "t13");
}

#[test]
fn t14_same_session_same_bytes() {
    let build = || {
        let mut b = B::new();
        let a = b.act(ActionKind::Click, "A", None);
        for i in 0..40 {
            let seq = b.api("GET", &format!("/api/{}", i % 7), None, &format!("{i}"), if i % 3 == 0 { by(a) } else { Attribution::Unattributed });
            b.exchange(seq).req_headers = (0..9).map(|h| (format!("x-h{}", (h * 7) % 9), format!("{h}"))).collect();
        }
        b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: "r".into() }, None);
        b.push(Event::Warning { code: WarningCode::UnsupportedFeature, detail: "file upload".into() });
        b.end()
    };
    let (first, again, rebuilt) = (gen(&build()), gen(&build()), gen(&build().clone()));
    assert_eq!(first, again);
    assert_eq!(first.files, rebuilt.files);
    let all: String = first.files.iter().map(|f| f.text.as_str()).collect();
    assert!(!all.contains("\r") && !all.contains(&std::env::temp_dir().to_string_lossy().to_string()), "no line-ending or machine-specific content");
}

#[test]
fn t15_verified_action_without_a_usable_locator_is_blocked() {
    let mut b = B::new();
    let none = b.raw(ActionKind::Click, vec![], verified(), None); // e.g. its locator quoted a secret and was redacted
    let two = b.raw(ActionKind::Click, vec![Locator { matches: 2, ..role("Save") }], verified(), None);
    let miss = b.raw(ActionKind::Click, vec![Locator { hits_target: false, ..role("Save") }], verified(), None);
    let quoted = b.raw(ActionKind::Click, vec![Locator { selector: "internal:text=\"{{secret:4}}\"i".into(), ..role("Save") }], verified(), None);
    let session = b.end();
    assert_eq!(tf_analyze::step_blockers(&session.records).iter().map(|x| x.0).collect::<Vec<_>>(), [none, two, miss], "what the analysis reports");
    let g = gen(&session);
    assert_eq!(g.status, Status::Incomplete);
    assert_eq!(g.report.blocked_actions.iter().map(|p| p.seq).collect::<Vec<_>>(), [none, two, miss, quoted]);
    assert!(g.report.generated_actions.is_empty());
    assert!(!file(&g, "flow.spec.ts").contains("page.locator("), "no locator is written for any of them");
}

/// The central promise. Every combination of six kinds of trouble: whatever the analysis reports must be in
/// the report, must stop the test at its place, and must never be answered or acted on.
#[test]
fn no_blocker_is_ever_silently_ignored() {
    let mut checked = 0;
    for mask in 0u32..64 {
        let mut b = B::new();
        let first = b.act(ActionKind::Click, "First", None);
        if mask & 1 != 0 { b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: "page changed".into() }, None); }
        if mask & 2 != 0 { b.raw(ActionKind::Fill, vec![role("N")], Resolution::Pending, Some("v")); }
        if mask & 4 != 0 { b.raw(ActionKind::Click, vec![Locator { matches: 3, ..role("Dup") }], verified(), None); }
        if mask & 8 != 0 { b.push(Event::Warning { code: WarningCode::UnsupportedFeature, detail: "file upload".into() }); }
        if mask & 16 != 0 {
            let seq = b.api("GET", "/api/gone", None, "", by(first));
            (b.exchange(seq).body, b.exchange(seq).res_body) = (BodyState::Unavailable { reason: "timeout".into() }, None);
        }
        if mask & 32 != 0 {
            let seq = b.api("GET", "/api/stream", None, "", Attribution::PageLoad);
            (b.exchange(seq).body, b.exchange(seq).res_body) = (BodyState::SkippedStreaming, None);
        }
        b.act(ActionKind::Click, "Last", None);
        let session = b.end();
        let g = gen(&session);
        let spec = file(&g, "flow.spec.ts");
        let steps = tf_analyze::step_blockers(&session.records);
        let bodies = tf_analyze::replay_blockers(&session.records);
        assert_eq!(g.status == Status::Complete, steps.is_empty() && bodies.is_empty(), "mask {mask}");
        for (seq, reason) in &steps {
            let in_report = g.report.blocked_actions.iter().chain(&g.report.unsupported_interactions).filter(|p| p.seq == *seq).count();
            assert_eq!(in_report, 1, "mask {mask}: record {seq} ({reason}) is not in the report exactly once");
            assert_eq!(spec.matches(&format!("    notGenerated({seq}, ")).count(), 1, "mask {mask}: the test does not stop at record {seq}");
            assert!(!g.report.generated_actions.iter().any(|s| s.seq == *seq), "mask {mask}: record {seq} was generated anyway");
            checked += 1;
        }
        for x in &bodies {
            assert_eq!(g.report.unavailable_response_bodies.iter().filter(|p| p.seq == x.seq).count(), 1, "mask {mask}");
            let f = fixtures(&g).into_iter().find(|f| f["seq"] == x.seq).unwrap();
            assert!(f["response"].is_null() && f["unavailable"].is_string(), "mask {mask}: {f}");
            assert!(!g.report.generated_actions.iter().any(|s| s.waits_for.contains(&(f["id"].as_u64().unwrap() as usize))), "mask {mask}");
            checked += 1;
        }
        // Every recorded action is accounted for exactly once, in order.
        let recorded: Vec<u64> = session.records.iter().filter(|r| matches!(r.event, Event::Action(_) | Event::Warning { code: WarningCode::UnsupportedFeature, .. })).map(|r| r.seq).collect();
        let mut accounted: Vec<u64> = g.report.generated_actions.iter().map(|s| s.seq).chain(g.report.blocked_actions.iter().map(|p| p.seq)).chain(g.report.unsupported_interactions.iter().map(|p| p.seq)).collect();
        accounted.sort();
        assert_eq!(accounted, recorded, "mask {mask}");
    }
    assert_eq!(checked, 32 * 6, "each of the six kinds, in each of the 32 sessions that contain it");
}

/// DESIGN.md 5.7 and A10: text from the page or the network becomes a string literal and nothing else.
#[test]
fn hostile_recorded_text_stays_inside_string_literals() {
    let benign = |text: &str| {
        let mut b = B::new();
        let l = Locator { kind: LocatorKind::Preferred, selector: format!("internal:text={text}"), code: format!("getByText({text})"), matches: 1, hits_target: true };
        let a = b.raw(ActionKind::Fill, vec![l], verified(), Some(text));
        b.api("POST", &format!("/api/x?q={text}"), Some(text), text, by(a));
        b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: text.into() }, None);
        b.push(Event::Warning { code: WarningCode::UnsupportedFeature, detail: text.into() });
        b.push(Event::Navigation { url: format!("{ORIGIN}/p?{text}") });
        let mut s = b.end();
        s.id = text.into();
        gen(&s)
    };
    let shape = |g: &Generation| file(g, "flow.spec.ts").lines().map(|l| l.split('"').next().unwrap().to_string()).collect::<Vec<_>>();
    let plain = benign("plain");
    for (i, hostile) in ["\"); process.exit(1); (\"", "'); process.exit(1); ('", "`${process.exit(1)}`", "\n}); process.exit(1); test('x', async () => {\n", "*/ process.exit(1) /*", "\\\"); process.exit(1); //", "\u{2028}process.exit(1)\u{2029}", "</script><script>alert(1)</script>", "\r\n\t\0\u{7f}"].into_iter().enumerate() {
        let g = benign(hostile);
        assert_eq!(shape(&g), shape(&plain), "{hostile:?} changed the structure of the generated code");
        assert_eq!(file(&g, "flow.spec.ts").lines().count(), file(&plain, "flow.spec.ts").lines().count());
        assert!(serde_json::from_str::<Value>(file(&g, "flow.fixtures.json")).is_ok() && serde_json::from_str::<Value>(file(&g, REPORT)).is_ok());
        if i < 5 {
            playwright_accepts(&g, &format!("hostile{i}"));
        }
    }
}

#[test]
fn a_session_that_is_not_well_formed_generates_nothing() {
    let good = || { let mut b = B::new(); let a = b.act(ActionKind::Click, "Save", None); b.api("GET", "/api/x", None, "1", by(a)); b.end() };
    let cases: Vec<(&str, Box<dyn Fn(&mut Session)>)> = vec![
        ("does not begin with", Box::new(|s| { s.records.remove(0); })),
        ("does not end with", Box::new(|s| { s.records.pop(); })),
        ("schema version", Box::new(|s| if let Event::SessionStarted { schema_version, .. } = &mut s.records[0].event { *schema_version += 1 })),
        ("not in order", Box::new(|s| s.records.swap(2, 3))),
        ("start URL", Box::new(|s| if let Event::SessionStarted { target_url, .. } = &mut s.records[0].event { *target_url = "about:blank".into() })),
        ("which Playwright version", Box::new(|s| if let Event::SessionStarted { locator_engine, .. } = &mut s.records[0].event { *locator_engine = "playwright 1.0'; evil".into() })),
        ("never analysed", Box::new(|s| if let Event::Exchange(e) = &mut s.records[3].event { e.attribution = Attribution::Unanalyzed })),
        ("which is not an action", Box::new(|s| if let Event::Exchange(e) = &mut s.records[3].event { e.attribution = by(1) })),
        ("share an id", Box::new(|s| { let dup = s.records[2].clone(); s.records.insert(3, Record { seq: 3, ..dup }); for (i, r) in s.records.iter_mut().enumerate() { r.seq = i as u64 + 1; } })),
    ];
    assert_eq!(gen(&good()).status, Status::Complete);
    for (expect, damage) in cases {
        let mut s = good();
        damage(&mut s);
        let g = gen(&s);
        assert_eq!(g.status, Status::Blocked, "{expect}");
        assert!(g.report.blocked_reasons.iter().any(|r| r.contains(expect)), "{expect}: {:?}", g.report.blocked_reasons);
        assert_eq!(g.files.len(), 1, "{expect}: only the report is produced");
    }
    assert_eq!(gen(&Session { id: "empty".into(), records: vec![] }).status, Status::Blocked);
}

/// Not a budget from DESIGN.md, a measurement: generation is a few passes over the records.
#[test]
fn large_session_is_generated_quickly() {
    let mut b = B::new();
    for i in 0..500 {
        let a = b.act(ActionKind::Click, &format!("Button {i}"), None);
        for j in 0..10 {
            b.api("GET", &format!("/api/items/{i}?page={j}"), None, &"x".repeat(2000), if j == 0 { by(a) } else { Attribution::Unattributed });
        }
    }
    let session = b.end();
    let started = std::time::Instant::now();
    let g = gen(&session);
    let took = started.elapsed();
    let bytes: usize = g.files.iter().map(|f| f.text.len()).sum();
    println!("500 actions and 5,000 exchanges: generated {} files, {:.1} MB, in {} ms ({} build)", g.files.len(), bytes as f64 / 1e6, took.as_millis(), if cfg!(debug_assertions) { "debug" } else { "release" });
    assert_eq!((g.status, g.report.generated_actions.len(), g.report.fixtures.len()), (Status::Complete, 500, 5000));
    assert!(took.as_secs() < 5, "{took:?}");

    // Day 4, also a measurement: the generated helper finding the recorded answer among 5,000, 1,000 times over.
    let requests: Vec<Value> = (0..1000).map(|n| json!({"method": "GET", "url": format!("{ORIGIN}/api/items/{}?page={}", (n * 7) % 500, n / 500)})).collect();
    let out = drive(&g, "large", Value::Array(requests));
    let answered = out["got"].as_array().unwrap().iter().filter(|r| r["status"] == 200).count();
    println!("1,000 calls matched against 5,000 fixtures in {:.0} ms ({:.2} ms per call), {answered} answered", out["ms"].as_f64().unwrap(), out["ms"].as_f64().unwrap() / 1000.0);
    assert_eq!((answered, out["problems"].as_array().unwrap().len()), (1000, 0));
}

/// Day 4: what makes a replayed call "the recorded one". The ten cases of the brief, through the generated helper.
#[test]
fn t16_matching_regressions() {
    let mut b = B::new();
    let go = b.act(ActionKind::Click, "Go", None);
    // The clock, read 1 ms before the request that carries it (records are 100 ms apart in this builder).
    let now = |b: &B| 1_794_000_000_000u64 + (b.0.len() as u64 + 1) * 100 - 1;
    let (t1, t2) = (now(&b), now(&b) + 100);
    b.api("GET", &format!("/api/items?cause=load&_={t1}"), None, "first", by(go));
    b.api("GET", &format!("/api/items?cause=load&_={t2}"), None, "second", by(go));
    b.api("GET", "/api/items?cause=add&page=1", None, "p1", by(go));
    b.api("GET", "/api/items?cause=add&page=2", None, "p2", by(go));
    let ts = now(&b);
    b.api("POST", "/api/items?x=1", Some(&format!(r#"{{"name":"a","ts":{ts}}}"#)), "created-a", by(go));
    b.api("DELETE", "/api/items?x=1", None, "deleted", by(go));
    let ts = now(&b);
    b.api("POST", "/api/items?x=1", Some(&format!(r#"{{"name":"b","ts":{ts}}}"#)), "created-b", by(go));
    b.api("GET", "/api/me?token={{secret:1}}", None, "me", by(go));
    b.api("GET", "/api/u/{{secret:2}}/x", None, "u2", by(go));
    b.api("GET", "/api/u/{{secret:3}}/x", None, "u3", by(go));
    let poll = b.api("GET", "/api/ping", None, "pong", Attribution::Background);
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Complete);

    // The classification and its evidence are in the fixture and in the report; the recorded request is kept whole.
    let f = fixtures(&g);
    assert_eq!(f[0]["url"], format!("/api/items?cause=load&_={t1}"));
    assert_eq!((&f[0]["volatile"][0]["place"], &f[0]["volatile"][0]["name"], &f[0]["volatile"][0]["recorded"]), (&json!("query"), &json!("_"), &json!(t1.to_string())));
    assert!(f[0]["volatile"][0]["why"].as_str().unwrap().contains("clock"), "{}", f[0]["volatile"]);
    assert_eq!((&f[2]["volatile"], &f[4]["volatile"][0]["name"], &f[10]["required"], &f[0]["required"]), (&json!([]), &json!("/ts"), &json!(false), &json!(true)));
    assert_eq!(g.report.volatile_fields.len(), 4);
    assert!(g.report.fixtures.iter().all(|x| x.required == (x.seq != poll)));

    let r = |method: &str, path: &str, body: Option<&str>| json!({"method": method, "url": format!("{ORIGIN}{path}"), "body": body});
    let cases = [
        // 1 different cache-busting timestamps, 5 repeated identical requests in recorded order, then one too many
        (r("GET", "/api/items?cause=load&_=1999999999999", None), "first"),
        (r("GET", "/api/items?cause=load&_=1999999999998", None), "second"),
        (r("GET", "/api/items?cause=load&_=1999999999997", None), "extra"),
        (r("GET", "/api/items?cause=load&_=soon", None), "unmatched"), // not a clock value
        // 2 different meaningful query parameters
        (r("GET", "/api/items?cause=add&page=2", None), "p2"),
        (r("GET", "/api/items?cause=add&page=3", None), "unmatched"),
        (r("GET", "/api/items?cause=other&_=1999999999999", None), "unmatched"),
        // 6 query parameter ordering
        (r("GET", "/api/items?page=1&cause=add", None), "p1"),
        // 7 missing, 8 additional query parameters
        (r("GET", "/api/items?cause=load", None), "unmatched"),
        (r("GET", "/api/items?cause=add&page=1&debug=1", None), "unmatched"),
        // 3 different request methods
        (r("DELETE", "/api/items?x=1", None), "deleted"),
        (r("PUT", "/api/items?x=1", None), "unmatched"),
        // 4 different request bodies; the clock field may differ, nothing else may
        (r("POST", "/api/items?x=1", Some(r#"{"ts":1999999999999,"name":"b"}"#)), "created-b"),
        (r("POST", "/api/items?x=1", Some(r#"{"name":"a","ts":1999999999999}"#)), "created-a"),
        (r("POST", "/api/items?x=1", Some(r#"{"name":"c","ts":1999999999999}"#)), "unmatched"),
        (r("POST", "/api/items?x=1", Some(r#"{"name":"a","ts":"later"}"#)), "unmatched"),
        (r("POST", "/api/items?x=1", Some(r#"{"name":"a","ts":1999999999999,"admin":true}"#)), "unmatched"),
        // 9 redacted values: the redacted part may be anything, but it does not swallow another parameter
        (r("GET", "/api/me?token=whatever-it-is-now", None), "me"),
        (r("GET", "/api/me?token=a&as=admin", None), "unmatched"),
        // 10 ambiguous: two different recorded calls fit; neither is served
        (r("GET", "/api/u/77/x", None), "ambiguous"),
        // background polling: any number of times, the last answer repeats
        (r("GET", "/api/ping", None), "pong"), (r("GET", "/api/ping", None), "pong"), (r("GET", "/api/ping", None), "pong"),
    ];
    let out = drive(&g, "t16", Value::Array(cases.iter().map(|c| c.0.clone()).collect()));
    let kinds: Vec<&str> = out["log"].as_array().unwrap().iter().filter(|e| e["t"] == "problem").map(|e| e["kind"].as_str().unwrap()).collect();
    let mut problems = kinds.iter();
    for (i, (req, want)) in cases.iter().enumerate() {
        let got = &out["got"][i];
        match *want {
            "unmatched" | "ambiguous" | "extra" => {
                assert_eq!(got, &json!({"abort": "failed"}), "case {i} {req}: must not be answered");
                assert_eq!(problems.next(), Some(want), "case {i} {req}");
            }
            body => assert_eq!(got["body"], body, "case {i} {req}"),
        }
    }
    assert_eq!(problems.next(), None, "{}", out["problems"]);
    let text = out["problems"].to_string();
    assert!(text.contains("fits recorded calls 9, 10, which are different calls") && text.contains("was made 3 times; the recording has it 2 time(s)") && text.contains("query parameter page: recorded 1, got 3"), "{text}");
    assert!(!text.contains("1999999999997") && !text.contains("whatever"), "values the replayed page made up are not repeated in diagnostics: {text}");
    assert_eq!(out["served"], json!([1, 2, 3, 4, 5, 6, 7, 8, 11]), "the ambiguous pair was never served");
}

/// Day 5: the generator reads a `Session`; where it was kept must not show in a single generated byte.
#[test]
fn the_storage_backend_does_not_show_in_what_is_generated() {
    use tf_store::{file::FileStore, sqlite::SqliteStore, SessionSink, SessionStore};
    let mut b = B::new();
    let go = b.act(ActionKind::Click, "Go", None);
    b.exchange_issued(go, "GET", "/api/items?cause=load&_=1794000000399", r#"["a"]"#);
    b.act(ActionKind::Fill, "Name", Some("Ada"));
    let add = b.act(ActionKind::Click, "Add", None);
    b.exchange_issued(add, "POST", "/api/items?token=tok_Zq81LmNp04XyTvB7", r#"{"id":7}"#);
    b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: "the page changed".into() }, None);
    let session = b.end();

    let dir = std::env::temp_dir().join(format!("tf-codegen-{}-backends", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    fn keep(store: &impl SessionStore, session: &Session) -> Session {
        let (mut sink, mut red) = (store.create("s1").unwrap(), tf_redact::Redactor::new());
        for r in &session.records {
            let mut r = r.clone();
            red.event(&mut r.event);
            sink.append(&red.seal(&r)).unwrap();
        }
        sink.finalize(&mut red).unwrap();
        store.load("s1").unwrap()
    }
    let (from_files, from_sqlite) = (keep(&FileStore::new(dir.join("files")), &session), keep(&SqliteStore::new(dir.join("sessions.db")), &session));
    assert_eq!(from_files, from_sqlite);
    let (a, s) = (gen(&from_files), gen(&from_sqlite));
    assert_eq!(a.files, s.files, "same session, same bytes, whichever backend held it");
    assert_eq!((a.status, a.report.generated_actions.len(), a.report.blocked_actions.len(), a.report.fixtures.len()), (Status::Incomplete, 3, 1, 2));
    assert_eq!(a.report.fixtures.iter().filter(|f| f.waited_for).count(), 2, "finalisation attributed both calls from the dispatch evidence");
    assert!(file(&a, "flow.fixtures.json").contains("{{secret:") && !file(&a, "flow.fixtures.json").contains("tok_Zq81"), "redacted before either backend saw it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Day 6: a cross-origin API call comes with the browser's CORS preflight. The preflight is not a resource the
/// replay blocks (it is never replayed; the call itself is answered from its fixture), so it raises no "other
/// origin" warning and is not a fixture. A real resource from another origin still raises the warning.
#[test]
fn t17_a_cors_preflight_is_not_reported_as_a_blocked_resource() {
    let mut b = B::new();
    let other = |b: &mut B, kind: &str, method: &str, url: &str, headers: Headers| b.push(Event::Exchange(Exchange {
        request_id: format!("r{}", b.0.len()), resource_type: kind.into(), method: method.into(), url: url.into(), req_headers: headers,
        req_body: None, status: Some(204), res_headers: Headers::new(), mime: String::new(), res_body: None, body: BodyState::NotRecorded,
        completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: None, issued_by: None,
    }));
    let sign_in = b.act(ActionKind::Click, "Sign in", None);
    other(&mut b, "Other", "OPTIONS", "http://api.test:3001/login", Headers::from([("access-control-request-method".into(), "POST".into()), ("origin".into(), ORIGIN.into())]));
    let call = b.api("POST", "/login", Some("{}"), "{}", by(sign_in));
    b.exchange(call).url = "http://api.test:3001/login".into();
    other(&mut b, "Image", "GET", "https://cdn.test/avatar.svg", Headers::new());
    let g = gen(&b.end());
    assert_eq!(g.report.warnings.iter().map(|w| (w.what.as_str(), w.reason.as_str())).collect::<Vec<_>>(),
        [("other origin", "the page loaded resources from https://cdn.test; replay blocks every origin but the one under test")]);
    assert_eq!(fixtures(&g).iter().map(|f| (f["method"].as_str().unwrap(), f["url"].as_str().unwrap())).collect::<Vec<_>>(), [("POST", "http://api.test:3001/login")], "the preflight is not a fixture");
    assert!(g.report.missing_fixtures.is_empty(), "{:?}", g.report.missing_fixtures);
}

/// Day 7: a step that was not generated says what the recording holds about it, so a person can write it by hand:
/// the action, the element's recorded evidence and the value. It is a comment, not a locator; a secret is named by
/// its variable, never shown; and nothing the page recorded can end the comment and become code.
#[test]
fn t18_a_step_that_was_not_generated_shows_what_was_recorded() {
    let mut b = B::new();
    let changed = || Resolution::Unresolved { reason: "the page changed before the target could be verified".into() };
    let el = |tag: &str, attrs: &[(&str, &str)], text: &str| Some(Target { tag: tag.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), text: text.into(), path: vec![1, 0] });
    let fill = b.raw(ActionKind::Fill, vec![], changed(), Some("123456789"));
    b.action(fill).target = el("input", &[("id", "account"), ("placeholder", "Account \"no\"")], "");
    let secret = b.raw(ActionKind::Fill, vec![], changed(), None);
    (b.action(secret).secret, b.action(secret).target) = (true, el("input", &[("type", "password")], ""));
    let save = b.raw(ActionKind::Click, vec![], changed(), None);
    b.action(save).target = el("button", &[("type", "submit")], "Save");
    let hostile = b.raw(ActionKind::Click, vec![], changed(), None);
    b.action(hostile).target = el("x\u{2028}globalThis.ranFromAComment = 1;\nfoo", &[("aria-label", "a\r\nb")], "c\u{2029}d");
    let undescribed = b.raw(ActionKind::Click, vec![], changed(), None);
    let g = gen(&b.end());
    assert_eq!(g.status, Status::Incomplete);
    let spec = file(&g, "flow.spec.ts");
    let notes: Vec<&str> = spec.lines().filter(|l| l.contains("// Recorded:")).map(str::trim).collect();
    let tail = ". Evidence for writing this step by hand; no locator for it was verified.";
    assert_eq!(notes, [
        format!("// Recorded: fill <input id=\"account\" placeholder=\"Account \\\"no\\\"\">, value \"123456789\"{tail}"),
        format!("// Recorded: fill <input type=\"password\">, typing the secret from TF_SECRET_STEP_2 (never recorded){tail}"),
        format!("// Recorded: click <button type=\"submit\"> with text \"Save\"{tail}"),
        format!("// Recorded: click <x\\u2028globalThis.ranFromAComment = 1;\\nfoo aria-label=\"a\\r\\nb\"> with text \"c\\u2029d\"{tail}"),
        format!("// Recorded: click an element the recorder did not describe{tail}"),
    ]);
    // Each note sits in its own step, right before the line that stops the test there, and is one line.
    for seq in [fill, secret, save, hostile, undescribed] {
        let at = spec.find(&format!("    notGenerated({seq}, ")).unwrap();
        assert!(spec[..at].trim_end().lines().last().unwrap().trim_start().starts_with("// Recorded: "), "record {seq}");
    }
    assert!(!spec.contains(['\u{2028}', '\u{2029}', '\r']) && !spec.lines().any(|l| l.contains("ranFromAComment") && !l.trim_start().starts_with("//")), "nothing recorded ended the comment");
    assert!(!spec.contains("page.locator("), "still no locator for any of them");
    assert_eq!(g.report.blocked_actions.len(), 5);
    playwright_accepts(&g, "t18");
}

/// Day 7, found on the reference application: a search box asks the API on every change, a person typed in two
/// parts, and the recorder holds one fill. Replay types the value once, so the first recorded search is never
/// made. No step waits on it (its cause is ambiguous), so only the end of the replay can notice: it must report
/// it, by name, and must not report a background poll the page may or may not repeat.
#[test]
fn t19_a_recorded_call_that_no_step_waits_on_and_replay_never_makes_is_reported() {
    let mut b = B::new();
    let open = b.act(ActionKind::Click, "New", None);
    let search = b.act(ActionKind::Fill, "Search", Some("Darrel"));
    let either = || Attribution::Ambiguous { candidates: vec![Candidate { action_seq: open, score: 0.5 }, Candidate { action_seq: search, score: 0.5 }] };
    let first = b.api("GET", "/api/users/search?q=Da", None, r#"[{"name":"Darrel"},{"name":"Dina"}]"#, either());
    b.api("GET", "/api/users/search?q=Darrel", None, r#"[{"name":"Darrel"}]"#, either());
    b.api("GET", "/api/poll", None, "{}", Attribution::Background);
    let g = gen(&b.end());
    assert_eq!(fixtures(&g).iter().map(|f| (f["url"].as_str().unwrap(), f["required"].as_bool().unwrap(), f["step"].is_null())).collect::<Vec<_>>(),
        [("/api/users/search?q=Da", true, true), ("/api/users/search?q=Darrel", true, true), ("/api/poll", false, true)], "required, and no step waits on either search");
    let get = |q: &str| json!({"method": "GET", "url": format!("{ORIGIN}/api/users/search?q={q}")});

    // As the generated fill replays it: one search, for the whole value.
    let out = drive(&g, "t19-once", json!([get("Darrel")]));
    assert_eq!(out["got"][0]["body"], r#"[{"name":"Darrel"}]"#, "the call that is made is answered as recorded");
    assert_eq!((&out["problems"], &out["served"]), (&json!([]), &json!([2])), "nothing is wrong while it runs");
    assert_eq!(out["finished"], json!([format!("recorded call 1 (GET /api/users/search?q=Da, record {first}) was never made in replay")]), "the end names the call that was never made, and only that one");

    // As the person typed it: both searches, and nothing is reported.
    let out = drive(&g, "t19-both", json!([get("Da"), get("Darrel")]));
    assert_eq!((&out["problems"], &out["finished"], &out["served"]), (&json!([]), &json!([]), &json!([1, 2])));
}

/// Day 8: the README says what this project is and how to run it, with its own facts: its status, the steps that
/// were not generated and why, the variable for each secret step, the recorded origin as the default base, the
/// pinned Playwright version. Every file it describes is one the project has. `.gitignore` keeps out what a run writes.
#[test]
fn t20_the_readme_describes_this_project() {
    let mut b = B::new();
    let pw = b.act(ActionKind::Fill, "Password", None);
    b.action(pw).secret = true;
    let lost = b.raw(ActionKind::Click, vec![], Resolution::Unresolved { reason: "the target was removed before it could be verified".into() }, None);
    let g = gen(&b.end());
    let readme = file(&g, "README.md");
    assert!(readme.starts_with("<!-- Generated by TraceForge") && readme.contains(GENERATED_MARK), "marked, so a regeneration knows it may replace it");
    for want in [
        "the recorded session `s1`".to_string(),
        "**Status when generated: incomplete: 1 of 2 recorded actions are steps;".into(),
        "- step 1: `TF_SECRET_STEP_1`".into(),
        format!("- step 2 (record {lost}): Click has no verified locator: the target was removed before it could be verified"),
        format!("$env:TF_BASE = \"{ORIGIN}\""),
        format!("TF_BASE={ORIGIN} npx playwright test"),
        "`@playwright/test` 1.65.1".into(),
        "npx playwright test --headed".into(),
        "Do not switch tracing on while a secret is supplied".into(),
    ] {
        assert!(readme.contains(&want), "README lacks {want:?}:\n{readme}");
    }
    assert!(!["%SESSION%", "%STATUS%", "%SECRETS%", "%NOT_GENERATED%", "%ORIGIN%", "%PLAYWRIGHT%"].iter().any(|p| readme.contains(p)), "a placeholder is left");
    // The files it describes are the project's.
    let files_section = readme.split("## Files").nth(1).unwrap().split("\n## ").next().unwrap();
    let listed: Vec<&str> = files_section.lines().filter_map(|l| l.strip_prefix("| `")).filter_map(|l| l.split('`').next()).collect();
    assert!(listed.len() >= 6 && listed.iter().all(|f| g.files.iter().any(|o| o.path == *f)), "{listed:?}");
    assert!(readme.contains("`TF_STEP_TIMEOUT_MS`") && file(&g, "traceforge-routes.ts").contains("process.env.TF_STEP_TIMEOUT_MS") && file(&g, "playwright.config.ts").contains("channel: 'chrome'") && file(&g, "playwright.config.ts").contains("timeout: 60000") && readme.contains("Test timeout of 60000ms"));
    let ignore = file(&g, ".gitignore");
    assert!(ignore.starts_with("# Generated by TraceForge"));
    for want in ["node_modules/", "test-results/", "playwright-report/", "traceforge-replay.json"] {
        assert!(ignore.lines().any(|l| l == want), "{want}");
    }
    assert!(!ignore.lines().any(|l| FILES.contains(&l)), "no source file of the project is ignored");

    // A complete project with no secret step says so.
    let mut b = B::new();
    b.act(ActionKind::Click, "Save", None);
    let readme = file(&gen(&b.end()), "README.md").to_string();
    assert!(readme.contains("**Status when generated: complete: all 1 recorded actions are steps.**") && readme.contains("No recorded step typed") && readme.contains("None: every recorded action is a step."), "{readme}");
}
