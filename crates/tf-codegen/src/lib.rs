//! Playwright test generation. Pure: a finalised `Session` in, files and a report out.
//!
//! The rules, in order of importance:
//!
//! * **Nothing recorded is left out silently.** Every action and every interaction the recorder flagged becomes
//!   either an executable step or a step that throws with the reason; every API response that cannot be
//!   replayed is listed and fails the test if the page asks for it. `generate` checks this itself before it
//!   returns (`self_check`).
//! * **No locator is guessed.** A step is executable only through `Action::locator()`; everything
//!   `tf_analyze::step_blockers` reports is blocked.
//! * **Recorded text reaches code only as a string literal** made by `js` (DESIGN.md 5.7).
//! * **Same session, same bytes.** No clocks, no random names, no unordered maps.
//!
//! What comes out has NOT been run. Whether it passes is for `tf-verify` to say, in a report of its own.
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use tf_model::*;
use tf_store::Session;

pub const GENERATOR_VERSION: u32 = 2;
const ROUTES: &str = include_str!("../assets/traceforge-routes.ts");
const PLACEHOLDER: &str = "{{secret:";

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Generate from a session rebuilt after a crash. The result is marked untrusted, never complete.
    pub allow_recovered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Every recorded action is an executable step and every API call the page made has its recorded answer.
    Complete,
    /// A project was written, but part of the recording is not in it. The test fails where that part belongs.
    Incomplete,
    /// Written from a recovered session at the caller's explicit request. See `Report::coverage` for the rest.
    Untrusted,
    /// Nothing was generated.
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub step: usize,
    pub seq: u64,
    pub action: String,
    /// The verified locator the step uses, as Playwright code.
    pub locator: String,
    /// The page the locator was verified against: as it was before the action, when the action's press began
    /// (the press then changed it; DESIGN.md A30), or after the action.
    pub locator_verified: Option<ResolvedWhen>,
    /// Fixture ids the step waits for: the calls the recording attributes to this action with confidence.
    pub waits_for: Vec<usize>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub step: Option<usize>,
    pub seq: u64,
    pub what: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FixtureInfo {
    pub id: usize,
    pub seq: u64,
    pub method: String,
    pub url: String,
    /// `recorded`, `none` (the page got no response; replay fails the call the same way) or `unavailable`.
    pub response: &'static str,
    pub attribution: Attribution,
    pub step: Option<usize>,
    pub waited_for: bool,
    /// False for background polling: replay may make the call any number of times, or not at all.
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionInfo {
    pub id: String,
    /// `finalized` or `recovered`.
    pub trust: &'static str,
    pub end_reason: Option<EndReason>,
    pub target_url: String,
    pub locator_engine: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub generator_version: u32,
    pub status: Status,
    /// `complete` or `incomplete`, whatever the trust in the session.
    pub coverage: &'static str,
    /// Always false here: generation does not run the test.
    pub replay_verified: bool,
    pub session: SessionInfo,
    /// Why nothing was generated. Empty unless `status` is `blocked`.
    pub blocked_reasons: Vec<String>,
    pub generated_actions: Vec<Step>,
    pub blocked_actions: Vec<Problem>,
    pub unsupported_interactions: Vec<Problem>,
    /// The subset of `blocked_actions` that `tf_analyze::step_blockers` reported: no verified locator.
    pub locator_problems: Vec<Problem>,
    pub fixtures: Vec<FixtureInfo>,
    /// API calls with no replayable answer for a reason other than an unrecorded body.
    pub missing_fixtures: Vec<Problem>,
    pub unavailable_response_bodies: Vec<Problem>,
    /// Calls whose cause is uncertain. They are answered from the recording but no step waits for them.
    pub attribution_review: Vec<Problem>,
    /// Request parts replay does not compare by value, each with the evidence that it is the clock.
    pub volatile_fields: Vec<Problem>,
    /// The documents the page loaded, in order, as replay must load them again.
    pub expected_documents: Vec<String>,
    pub warnings: Vec<Problem>,
    pub files: Vec<&'static str>,
}

/// One entry of `flow.fixtures.json`, as the route helper reads it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Fixture<'a> {
    id: usize,
    seq: u64,
    method: &'a str,
    url: String,
    request_headers: &'a Headers,
    request_body: &'a Option<String>,
    response: Option<Response<'a>>,
    abort: Option<String>,
    unavailable: Option<String>,
    attribution: &'a Attribution,
    step: Option<usize>,
    volatile: Vec<tf_analyze::Volatile>,
    required: bool,
}
#[derive(Serialize)]
struct Response<'a> {
    status: u16,
    headers: Headers,
    body: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputFile {
    pub path: &'static str,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Generation {
    pub status: Status,
    pub report: Report,
    /// Always holds `traceforge-report.json`; the project files only when `status` is not `Blocked`.
    pub files: Vec<OutputFile>,
}

pub const REPORT: &str = "traceforge-report.json";
/// Every file a generation can write, so a caller can remove stale ones.
/// Written by `tf-verify` beside the project. A new generation removes it: it described other files.
pub const REPLAY_REPORT: &str = "traceforge-replay.json";
pub const FILES: [&str; 8] = ["flow.spec.ts", "flow.fixtures.json", "traceforge-routes.ts", "playwright.config.ts", "package.json", README, GITIGNORE, REPORT];
/// The two generated files a person may also have made, in a folder TraceForge wrote before it generated them:
/// each one starts with `GENERATED_MARK`, and a caller replaces one only if it does (`tf-cli` `generate`).
pub const README: &str = "README.md";
pub const GITIGNORE: &str = ".gitignore";
pub const GENERATED_MARK: &str = "Generated by TraceForge";
const README_TEMPLATE: &str = include_str!("../assets/README.md");
/// What a run of the project writes, none of it source.
const GITIGNORE_TEXT: &str = "# Generated by TraceForge: what a run of this project writes. `traceforge generate` rewrites this file.\nnode_modules/\ntest-results/\nplaywright-report/\nblob-report/\nplaywright/.cache/\ntraceforge-replay.json\n";

/// In the generated config: while a value is supplied in `TF_SECRET_STEP_n`, Playwright does not take its page
/// snapshot of a failed test (`error-context.md`, also in the HTML report), which records every field's value,
/// a password field's included (measured, Day 8). `PLAYWRIGHT_NO_COPY_PROMPT` is Playwright's own switch for it
/// (1.65.1, the version `package.json` pins); a test fails if it stops working.
const SECRET_SNAPSHOT_GUARD: &str = "// A value supplied in TF_SECRET_STEP_n is typed into the page. Playwright's snapshot of a failed page records every\n// field's value, so it is not taken while one is supplied (Playwright's own switch). See README.md, \"Secrets\".\nif (Object.entries(process.env).some(([k, v]) => k.startsWith('TF_SECRET_STEP_') && v)) process.env.PLAYWRIGHT_NO_COPY_PROMPT = '1';\n";

/// The one way recorded text becomes source code: a double-quoted JavaScript string literal.
pub fn js(s: &str) -> String {
    // JSON string syntax is JavaScript string syntax; the two separators are escaped for older parsers.
    separators(serde_json::to_string(s).unwrap())
}
fn separators(json: String) -> String {
    json.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

/// `http://host:port/path?q#f` -> (`http://host:port`, `/path?q`).
fn split_url(url: &str) -> Option<(&str, String)> {
    let scheme = url.find("://").filter(|&i| i > 0 && url[..i].bytes().all(|b| b.is_ascii_alphanumeric()))?;
    let rest = &url[scheme + 3..];
    let host_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if host_len == 0 {
        return None;
    }
    let tail = rest[host_len..].split('#').next().unwrap_or("");
    Some((&url[..scheme + 3 + host_len], if tail.starts_with('/') { tail.to_string() } else { format!("/{tail}") }))
}

/// As the route helper sees it: path and query on the recorded origin, the whole URL (no fragment) elsewhere.
fn relative(url: &str, origin: &str) -> String {
    match split_url(url) {
        Some((o, rest)) if o == origin => rest,
        Some((o, rest)) => format!("{o}{rest}"),
        None => url.to_string(),
    }
}

fn kind(a: ActionKind) -> String {
    format!("{a:?}").to_lowercase()
}

/// The method call for an action, with a note for the report, or why it cannot be written.
fn call(a: &Action, step: usize) -> Result<(String, String), String> {
    let redacted = |v: &str| if v.contains(PLACEHOLDER) { "the recorded value was redacted: the placeholder text is used instead".to_string() } else { String::new() };
    match (a.action, a.value.as_deref()) {
        (ActionKind::Click, _) => Ok((".click()".into(), String::new())),
        (ActionKind::Check, _) => Ok((".check()".into(), String::new())),
        (ActionKind::Uncheck, _) => Ok((".uncheck()".into(), String::new())),
        (ActionKind::Fill, Some(v)) => Ok((format!(".fill({})", js(v)), redacted(v))),
        (ActionKind::Fill, None) if a.secret => Ok((format!(".fill(process.env.TF_SECRET_STEP_{step} ?? \"tf-redacted\")"), format!("the typed value was a secret and was never recorded: set TF_SECRET_STEP_{step}, or a stand-in is typed"))),
        (ActionKind::Select, Some(v)) => Ok((format!(".selectOption({})", js(v)), redacted(v))),
        (ActionKind::Press, Some("Enter")) => Ok((".press(\"Enter\")".into(), String::new())),
        (ActionKind::Press, Some(k)) => Err(format!("pressing {k:?} is not supported")),
        (_, None) => Err("no value was recorded for it".into()),
    }
}

/// What the recording holds about an action a person has to write by hand: what was done, to which element, with
/// which value. A description, never a locator, and never a secret. One line: recorded parts are string literals
/// (`js`), and every line break left (in the tag, which the page names) is escaped, so nothing ends the comment.
fn recorded(a: &Action, step: usize) -> String {
    let el = a.target.as_ref().map_or_else(|| "an element the recorder did not describe".to_string(), |t| {
        let attrs: String = t.attrs.iter().map(|(k, v)| format!(" {k}={}", js(v))).collect();
        let text = if t.text.is_empty() { String::new() } else { format!(" with text {}", js(&t.text)) };
        format!("<{}{attrs}>{text}", t.tag)
    });
    let value = match (a.secret, a.value.as_deref()) {
        (true, _) => format!(", typing the secret from TF_SECRET_STEP_{step} (never recorded)"),
        (false, Some(v)) => format!(", value {}", js(v)),
        (false, None) => String::new(),
    };
    format!("{} {el}{value}", kind(a.action)).replace('\r', "\\r").replace('\n', "\\n").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

/// Structural problems that make the session unusable, and what generation needs from its first record.
fn validate(recs: &[Record], reasons: &mut Vec<String>) -> (String, String, String, String) {
    let mut start = (String::new(), "/".to_string(), String::new(), String::new());
    match recs.first().map(|r| &r.event) {
        Some(Event::SessionStarted { schema_version, target_url, locator_engine, .. }) => {
            if *schema_version != SCHEMA_VERSION {
                reasons.push(format!("the session has schema version {schema_version}; this generator reads version {SCHEMA_VERSION}"));
            }
            match split_url(target_url) {
                Some((origin, path)) if !target_url.contains(PLACEHOLDER) => start = (origin.to_string(), path, target_url.clone(), locator_engine.clone()),
                _ => reasons.push("the recorded start URL cannot be used".into()),
            }
        }
        _ => reasons.push("the session does not begin with a session_started record".into()),
    }
    if recs.iter().filter(|r| matches!(r.event, Event::SessionStarted { .. })).count() > 1 {
        reasons.push("the session has more than one session_started record".into());
    }
    if !matches!(recs.last().map(|r| &r.event), Some(Event::SessionEnded { .. })) {
        reasons.push("the session does not end with a session_ended record".into());
    }
    if recs.windows(2).any(|w| w[0].seq >= w[1].seq) {
        reasons.push("the session's records are not in order".into());
    }
    let actions: Vec<(u64, u64)> = recs.iter().filter_map(|r| match &r.event { Event::Action(a) => Some((r.seq, a.id)), _ => None }).collect();
    if actions.iter().map(|a| a.1).collect::<BTreeSet<_>>().len() != actions.len() {
        reasons.push("two actions share an id".into());
    }
    for r in recs {
        if let Event::Exchange(e) = &r.event {
            if !tf_analyze::is_api(e) {
                continue;
            }
            match &e.attribution {
                Attribution::Unanalyzed => reasons.push(format!("record {}: the request was never analysed", r.seq)),
                Attribution::Action { action_seq, .. } if !actions.iter().any(|a| a.0 == *action_seq) => reasons.push(format!("record {}: the request is attributed to record {action_seq}, which is not an action", r.seq)),
                _ => {}
            }
        }
    }
    // The selectors in the session are this engine's own; they are only meaningful to the same version.
    let version = start.3.strip_prefix("playwright ").unwrap_or("");
    if !actions.is_empty() && (version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')) {
        reasons.push(format!("the session does not say which Playwright version checked its locators ({:?})", start.3));
    }
    start
}

/// Response headers a fulfilled route must not repeat: the recorded body is already decoded and whole.
fn replayable_headers(h: &Headers) -> Headers {
    h.iter().filter(|(k, _)| !["content-length", "content-encoding", "transfer-encoding", "connection"].contains(&k.to_ascii_lowercase().as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub fn generate(session: &Session, opts: &Options) -> Generation {
    let recs = &session.records;
    let mut blocked_reasons = Vec::new();
    let (origin, start_path, target_url, engine) = validate(recs, &mut blocked_reasons);
    let recovered = session.is_recovered();
    if recovered && !opts.allow_recovered {
        blocked_reasons.push("the session was recovered from an interrupted recording: its final redaction ran without the recorder's memory of the secrets it had seen. Review the session, then generate again with explicit permission (--allow-recovered)".into());
    }

    // The existing analysis decides what is blocked; the generator adds only what analysis cannot know.
    let step_blockers: BTreeMap<u64, String> = tf_analyze::step_blockers(recs).into_iter().collect();
    let replay_blockers: BTreeMap<u64, String> = tf_analyze::replay_blockers(recs).into_iter().map(|b| (b.seq, b.reason)).collect();
    let mut volatile = tf_analyze::volatile(recs);

    // Pass 1: number the steps. An action and a flagged, unrecorded interaction each take one.
    let mut step_of: BTreeMap<u64, usize> = BTreeMap::new();
    for r in recs {
        if matches!(r.event, Event::Action(_) | Event::Warning { code: WarningCode::UnsupportedFeature, .. }) {
            step_of.insert(r.seq, step_of.len() + 1);
        }
    }

    // Pass 2: fixtures, in recorded order.
    let (mut fixtures, mut infos, mut missing, mut unavailable, mut review, mut volatile_fields): (Vec<Fixture>, _, _, _, _, _) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut waits: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    let mut other_origins: BTreeMap<String, u64> = BTreeMap::new(); // origin -> first record that used it
    let mut frontend: BTreeSet<String> = BTreeSet::new(); // paths of the application's own files, as recorded
    // Exchange records are appended on completion, but replay assigns answers on request arrival.
    let mut exchanges: Vec<_> = recs.iter().filter_map(|r| match &r.event {
        Event::Exchange(e) => Some((r, e)),
        _ => None,
    }).collect();
    exchanges.sort_by(|(a, _), (b, _)| a.wall_ms.total_cmp(&b.wall_ms));
    for (r, e) in exchanges {
        // A CORS preflight is the browser asking before a cross-origin fetch/XHR; it is never replayed (Playwright
        // answers the call itself from its fixture), so it is not a resource replay would block.
        let preflight = e.method == "OPTIONS" && e.req_headers.keys().any(|k| k.eq_ignore_ascii_case("access-control-request-method"));
        if !tf_analyze::is_api(e) {
            if preflight {
            } else if let Some((o, _)) = split_url(&e.url).filter(|(o, _)| *o != origin) {
                other_origins.entry(o.to_string()).or_insert(r.seq);
            } else if e.method == "GET" {
                frontend.insert(relative(&e.url, &origin).split('?').next().unwrap_or("").to_string());
            } else if e.method != "HEAD" {
                // A form submission, a beacon: only fetch/XHR bodies are recorded, so replay has no answer for it.
                missing.push(Problem { step: None, seq: r.seq, what: format!("{} {}", e.method, relative(&e.url, &origin)), reason: format!("a {} request that is not a fetch/XHR call; it is not recorded and replay refuses it", e.resource_type) });
            }
            continue;
        }
        let (id, url) = (fixtures.len() + 1, relative(&e.url, &origin));
        let problem = |reason: &str| Problem { step: None, seq: r.seq, what: format!("{} {url}", e.method), reason: reason.to_string() };
        let (mut response, mut abort, mut gone) = (None, None, None);
        if let Some(reason) = replay_blockers.get(&r.seq) {
            unavailable.push(problem(reason));
            gone = Some(reason.clone());
        } else if e.completion == Completion::Redirect {
            missing.push(problem("a redirect answered this call; redirects are not replayed"));
            gone = Some("a redirect answered this call; redirects are not replayed".to_string());
        } else {
            match (e.status, &e.body, &e.res_body) {
                (Some(status), BodyState::Captured, Some(body)) if e.completion != Completion::CancelledBeforeResponse => response = Some(Response { status, headers: replayable_headers(&e.res_headers), body }),
                (Some(_), BodyState::Captured, None) => {
                    missing.push(problem("the session says the body was captured but does not hold it"));
                    gone = Some("the session says the body was captured but does not hold it".to_string());
                }
                _ => abort = Some(match &e.completion { Completion::Failed { error } => format!("the call failed in the recording ({error})"), _ => "the page received no response in the recording".to_string() }),
            }
        }
        let step = match &e.attribution { Attribution::Action { action_seq, .. } => step_of.get(action_seq).copied(), _ => None };
        let waited_for = response.is_some() && e.attribution.assertable_action().is_some();
        if waited_for {
            waits.entry(e.attribution.assertable_action().unwrap()).or_default().push(id);
        }
        if e.attribution.needs_review() {
            review.push(problem(&match &e.attribution {
                Attribution::Ambiguous { candidates } => format!("ambiguous: records {:?} could each have caused it", candidates.iter().map(|c| c.action_seq).collect::<Vec<_>>()),
                Attribution::Action { action_seq, confidence, .. } => format!("attributed to record {action_seq} with confidence {confidence}, below the {ASSERTABLE_CONFIDENCE} needed to wait on it"),
                _ => "no action could be named as its cause".to_string(),
            }));
        }
        let (volatile, required) = (volatile.remove(&r.seq).unwrap_or_default(), e.attribution != Attribution::Background);
        for v in &volatile {
            volatile_fields.push(problem(&format!("{} {} (recorded {}) is not compared: {}", v.place, v.name, v.recorded, v.why)));
        }
        infos.push(FixtureInfo { id, seq: r.seq, method: e.method.clone(), url: url.clone(), response: if response.is_some() { "recorded" } else if gone.is_some() { "unavailable" } else { "none" }, attribution: e.attribution.clone(), step, waited_for, required });
        fixtures.push(Fixture { id, seq: r.seq, method: &e.method, url, request_headers: &e.req_headers, request_body: &e.req_body, response, abort, unavailable: gone, attribution: &e.attribution, step, volatile, required });
    }

    // Pass 3: the test body, in recorded order.
    let (mut generated, mut blocked, mut unsupported, mut locator_problems, mut warnings) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut body: Vec<String> = Vec::new();
    let mut arrived: Option<String> = None; // where the page went since the last step
    let mut acted = false;
    let wait_url = |body: &mut Vec<String>, url: Option<String>, warnings: &mut Vec<Problem>, seq: u64| {
        let Some(url) = url else { return };
        if url.contains(PLACEHOLDER) {
            warnings.push(Problem { step: None, seq, what: "navigation".into(), reason: "the page went to a URL that was redacted; the test does not wait for it".into() });
        } else if split_url(&url).is_some_and(|(o, _)| o == origin) {
            body.push(format!("  await page.waitForURL(u => u.pathname + u.search === {});", js(&relative(&url, &origin))));
        } else {
            body.push(format!("  await page.waitForURL(u => u.href.split(\"#\")[0] === {});", js(&relative(&url, &origin))));
        }
    };
    let throwing = |body: &mut Vec<String>, n: usize, seq: u64, title: &str, reason: &str, evidence: Option<String>| {
        body.push(format!("  await test.step({}, async () => {{", js(&format!("{n} NOT GENERATED {title}"))));
        if let Some(e) = evidence {
            body.push(format!("    // Recorded: {e}. Evidence for writing this step by hand; no locator for it was verified."));
        }
        body.push(format!("    notGenerated({seq}, {});", js(reason)));
        body.push("  });".into());
    };
    for r in recs {
        match &r.event {
            Event::Navigation { url } => {
                // The first document is the one the test opens itself.
                if acted || relative(url, &origin) != start_path {
                    arrived = Some(url.clone());
                }
            }
            Event::Action(a) => {
                let n = step_of[&r.seq];
                wait_url(&mut body, arrived.take(), &mut warnings, r.seq);
                acted = true;
                let what = kind(a.action);
                let reason = match (step_blockers.get(&r.seq), a.locator()) {
                    (Some(reason), _) => {
                        locator_problems.push(Problem { step: Some(n), seq: r.seq, what: what.clone(), reason: reason.clone() });
                        Err(reason.clone())
                    }
                    (None, None) => Err("it has no verified locator".to_string()),
                    (None, Some(_)) if !a.top_frame => Err("it happened inside a frame; steps inside frames are not generated".to_string()),
                    (None, Some(l)) if l.selector.contains(PLACEHOLDER) => Err("its locator quotes a redacted value".to_string()),
                    (None, Some(l)) => call(a, n).map(|(call, note)| (l, call, note)),
                };
                match reason {
                    Err(reason) => {
                        throwing(&mut body, n, r.seq, &what, &reason, Some(recorded(a, n)));
                        blocked.push(Problem { step: Some(n), seq: r.seq, what, reason });
                    }
                    Ok((l, call, note)) => {
                        let ids = waits.get(&r.seq).cloned().unwrap_or_default();
                        // One line per step: the helper proves the target is the recorded element, acts on that
                        // same element, then waits (bounded) for the answers the recording attributes to the action.
                        let target = a.target.as_ref().map_or("null".to_string(), |t| separators(serde_json::to_string(t).unwrap()));
                        body.push(format!("  await test.step({}, () => tf.step({{ step: {n}, record: {}, waits: {ids:?} }}, page.locator({}), el => el{call}, {target}));", js(&format!("{n} {what} {}", l.code)), r.seq, js(&l.selector)));
                        let locator_verified = match a.resolution { Resolution::Verified { when, .. } => Some(when), _ => None };
                        generated.push(Step { step: n, seq: r.seq, action: what, locator: l.code.clone(), locator_verified, waits_for: ids, note });
                    }
                }
            }
            Event::Warning { code: WarningCode::UnsupportedFeature, detail } => {
                let n = step_of[&r.seq];
                wait_url(&mut body, arrived.take(), &mut warnings, r.seq);
                acted = true;
                let reason = format!("the recorder saw an interaction it does not record: {detail}");
                throwing(&mut body, n, r.seq, "unsupported interaction", &reason, None);
                unsupported.push(Problem { step: Some(n), seq: r.seq, what: "unsupported interaction".into(), reason });
            }
            // Already in the report through the analysis (`locator_problems`, `unavailable_response_bodies`) or `session.trust`.
            Event::Warning { code: WarningCode::LocatorUnverified | WarningCode::BodyCopyTimeout | WarningCode::RecoveredSession, .. } => {}
            Event::Warning { code, detail } => warnings.push(Problem { step: None, seq: r.seq, what: serde_json::to_value(code).unwrap().as_str().unwrap_or("").to_string(), reason: detail.clone() }),
            _ => {}
        }
    }
    let last_seq = recs.last().map_or(0, |r| r.seq);
    wait_url(&mut body, arrived.take(), &mut warnings, last_seq);
    for (o, &seq) in &other_origins {
        warnings.push(Problem { step: None, seq, what: "other origin".into(), reason: format!("the page loaded resources from {o}; replay blocks every origin but the one under test") });
    }

    // What makes the result less than the recording.
    let end_reason = session.end_reason();
    let cut_short = !matches!(end_reason, Some(EndReason::Stopped | EndReason::BrowserClosed));
    if cut_short {
        warnings.push(Problem { step: None, seq: last_seq, what: "session end".into(), reason: format!("the recording did not end normally ({end_reason:?}); its last moments may be missing") });
    }
    let unreplayable = |w: &Problem| ["web_socket_not_recorded", "cross_origin_frame", "renderer_crashed"].contains(&w.what.as_str());
    let incomplete = !blocked.is_empty() || !unsupported.is_empty() || !missing.is_empty() || !unavailable.is_empty() || cut_short || warnings.iter().any(unreplayable);

    let mut report = Report {
        generator_version: GENERATOR_VERSION,
        status: Status::Blocked,
        coverage: if incomplete { "incomplete" } else { "complete" },
        replay_verified: false,
        session: SessionInfo { id: session.id.clone(), trust: if recovered { "recovered" } else { "finalized" }, end_reason, target_url, locator_engine: engine.clone() },
        blocked_reasons,
        generated_actions: generated,
        blocked_actions: blocked,
        unsupported_interactions: unsupported,
        locator_problems,
        fixtures: infos,
        missing_fixtures: missing,
        unavailable_response_bodies: unavailable,
        attribution_review: review,
        volatile_fields,
        expected_documents: recs.iter().filter_map(|r| match &r.event { Event::Navigation { url } => Some(relative(url, &origin)), _ => None }).collect(),
        warnings,
        files: vec![REPORT],
    };

    let spec = spec(&report, &start_path, &body, &frontend);
    self_check(&mut report, recs, &step_blockers, &replay_blockers, &spec);
    report.status = if !report.blocked_reasons.is_empty() { Status::Blocked } else if recovered { Status::Untrusted } else if incomplete { Status::Incomplete } else { Status::Complete };

    let mut files = Vec::new();
    if report.status != Status::Blocked {
        let version = engine.strip_prefix("playwright ").filter(|v| !v.is_empty()).unwrap_or("latest");
        files = vec![
            OutputFile { path: "flow.spec.ts", text: spec },
            OutputFile { path: "flow.fixtures.json", text: serde_json::to_string_pretty(&fixtures).unwrap() + "\n" },
            OutputFile { path: "traceforge-routes.ts", text: ROUTES.replace("\r\n", "\n") },
            OutputFile { path: "playwright.config.ts", text: format!("// Generated by TraceForge. TF_BASE: where the application under test is served (default: where it was recorded).\n{SECRET_SNAPSHOT_GUARD}export default {{ testDir: '.', timeout: 60000, retries: 0, workers: 1, use: {{ baseURL: process.env.TF_BASE ?? {}, channel: 'chrome', actionTimeout: 10000, navigationTimeout: 15000, serviceWorkers: 'block' }} }};\n", js(&origin)) },
            OutputFile { path: "package.json", text: serde_json::to_string_pretty(&serde_json::json!({ "name": "traceforge-generated", "private": true, "scripts": { "test": "playwright test" }, "devDependencies": { "@playwright/test": version } })).unwrap() + "\n" },
            OutputFile { path: README, text: readme(&report, &origin, version, recs.iter().filter_map(|r| match &r.event { Event::Action(a) if a.secret => step_of.get(&r.seq).copied(), _ => None }).collect()) },
            OutputFile { path: GITIGNORE, text: GITIGNORE_TEXT.to_string() },
        ];
        report.files = FILES.to_vec();
    }
    files.push(OutputFile { path: REPORT, text: serde_json::to_string_pretty(&report).unwrap() + "\n" });
    Generation { status: report.status, report, files }
}

/// The project's README: the template with this project's own facts. The facts that come from the recording
/// (reasons, the session id) are filled in last, so nothing in them is taken for a placeholder.
fn readme(report: &Report, origin: &str, version: &str, secret_steps: Vec<usize>) -> String {
    let status = match report.coverage {
        "complete" => format!("complete: all {} recorded actions are steps", report.generated_actions.len()),
        _ => format!("incomplete: {} of {} recorded actions are steps; see \"Steps that were not generated\" and `traceforge-report.json`",
            report.generated_actions.len(), report.generated_actions.len() + report.blocked_actions.len() + report.unsupported_interactions.len()),
    };
    let secrets = if secret_steps.is_empty() {
        "No recorded step typed a value the recorder treats as secret.".to_string()
    } else {
        let list: String = secret_steps.iter().map(|n| format!("- step {n}: `TF_SECRET_STEP_{n}`\n")).collect();
        format!("These steps typed a value the recorder treats as secret (a password field, or a value that looked like a token). \
            It was never recorded: supply it in the variable named, or the test types the stand-in `tf-redacted`.\n\n{list}\n\
            While a value is supplied, Playwright's snapshot of a failed page is switched off (`playwright.config.ts`), \
            because that snapshot records every field's value. Two things still write a supplied value to disk: a trace \
            (`--trace on`, or `trace` in the config) records typed values and the requests the page sends; and an \
            assertion you add on such a field prints the field's value when it fails. Do not switch tracing on while a \
            secret is supplied, and keep `test-results/` and `playwright-report/` to yourself.")
    };
    let stopped: Vec<String> = report.blocked_actions.iter().chain(&report.unsupported_interactions)
        .map(|p| format!("- step {} (record {}): {}", p.step.map_or("?".into(), |n| n.to_string()), p.seq, p.reason)).collect();
    let not_generated = if stopped.is_empty() { "None: every recorded action is a step.".to_string() } else { stopped.join("\n") };
    README_TEMPLATE.replace("\r\n", "\n").replace("%PLAYWRIGHT%", version).replace("%ORIGIN%", origin).replace("%STATUS%", &status)
        .replace("%SECRETS%", &secrets).replace("%NOT_GENERATED%", &not_generated).replace("%SESSION%", &report.session.id)
}

fn spec(report: &Report, start_path: &str, body: &[String], frontend: &BTreeSet<String>) -> String {
    let mut s = String::from("// Generated by TraceForge from a recorded session. Details: traceforge-report.json\n// This file has NOT been run by generating it: `traceforge verify` runs it and writes traceforge-replay.json.\n");
    s += "import { test, expect } from '@playwright/test';\nimport { readFileSync } from 'fs';\nimport { join } from 'path';\nimport { install } from './traceforge-routes';\n\n";
    s += &format!("export const traceforge = {{ session: {}, trust: {}, coverage: {}, replayVerified: false }};\n", js(&report.session.id), js(report.session.trust), js(report.coverage));
    s += "const fixtures = JSON.parse(readFileSync(join(__dirname, 'flow.fixtures.json'), 'utf8'));\n";
    s += "// A recorded step TraceForge could not turn into code. The test fails here until a person writes the step.\n";
    s += "const notGenerated = (record: number, why: string): never => { throw new Error(`TraceForge: the step at record ${record} was not generated: ${why}. Write it by hand in its place in flow.spec.ts (the comment there says what was recorded), or record the flow again; see README.md`); };\n";
    s += "// The application's own files as the recording saw them. Replay passes GET requests for these to the server.\n";
    s += &format!("const frontend = [{}];\n\n", frontend.iter().map(|p| js(p)).collect::<Vec<_>>().join(", "));
    s += "test('recorded flow', async ({ page, baseURL }) => {\n  const tf = await install(page, fixtures, new URL(baseURL!).origin, frontend);\n";
    s += &format!("  await page.goto({});\n", js(start_path));
    for line in body {
        s += line;
        s.push('\n');
    }
    s += "  await tf.finish();\n  expect(tf.problems).toEqual([]);\n});\n";
    s
}

/// The promise of this crate, checked on every run: whatever analysis reported is in the report AND in the test.
fn self_check(report: &mut Report, recs: &[Record], step_blockers: &BTreeMap<u64, String>, replay_blockers: &BTreeMap<u64, String>, spec: &str) {
    let stopped: BTreeSet<u64> = report.blocked_actions.iter().chain(&report.unsupported_interactions).map(|p| p.seq).collect();
    let steps: BTreeSet<u64> = report.generated_actions.iter().map(|s| s.seq).chain(stopped.iter().copied()).collect();
    let recorded: BTreeSet<u64> = recs.iter().filter(|r| matches!(r.event, Event::Action(_) | Event::Warning { code: WarningCode::UnsupportedFeature, .. })).map(|r| r.seq).collect();
    let gone: BTreeSet<u64> = report.unavailable_response_bodies.iter().map(|p| p.seq).collect();
    let mut fail = |what: String| report.blocked_reasons.push(format!("internal error, nothing was generated: {what}"));
    if let Some(seq) = step_blockers.keys().find(|s| !stopped.contains(s)) {
        fail(format!("the blocker at record {seq} is not represented"));
    }
    if steps != recorded || report.generated_actions.iter().any(|s| stopped.contains(&s.seq)) {
        fail("the steps do not account for every recorded action exactly once".into());
    }
    if let Some(seq) = replay_blockers.keys().find(|s| !gone.contains(s)) {
        fail(format!("the unrecorded response at record {seq} is not represented"));
    }
    if stopped.iter().any(|seq| !spec.contains(&format!("    notGenerated({seq}, "))) || spec.matches("    notGenerated(").count() != stopped.len() {
        fail("the test does not stop at every step that was not generated".into());
    }
}
