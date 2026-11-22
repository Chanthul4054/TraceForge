//! Session analysis. Pure: records in, records out. Day 1 contains attribution only (DESIGN.md D18).
//!
//! The rule that matters: a request is attributed with assertable confidence only on evidence that
//! excludes every other action. When two actions are plausible the result is `Ambiguous`, never a guess.
//!
//! The strong evidence is `Exchange::issued_by`, set by the capture layer when the browser reported the
//! request between "action began dispatching" and "action finished dispatching" on its ordered event
//! stream. It involves no clocks. Everything else here is timing, and timing alone never yields
//! assertable confidence unless only one action could be the cause.
use std::collections::{HashMap, HashSet};
use tf_model::*;

/// How far back an action can be and still be a candidate cause.
pub const WINDOW_MS: f64 = 10_000.0;
/// A request starting this soon after another one ends may be the next step of an awaited chain.
pub const CHAIN_GAP_MS: f64 = 100.0;
/// Page and browser clocks are compared only to order actions against requests; allow for rounding.
const CLOCK_SLACK_MS: f64 = 2.0;

/// Confidence by evidence: issued during dispatch, then each further hop of an awaited chain.
const CHAIN_CONFIDENCE: [f32; 4] = [0.95, 0.9, 0.85, 0.8];

pub fn is_api(e: &Exchange) -> bool {
    matches!(e.resource_type.as_str(), "Fetch" | "XHR")
}

fn endpoint(e: &Exchange) -> String {
    format!("{} {}", e.method, e.url.split(['?', '#']).next().unwrap_or(""))
}

/// An API response the page received whose body is not in the recording. A hermetic test generated from
/// this session could not answer that request, so generation must refuse or flag it, never skip it silently.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocker {
    pub seq: u64,
    pub method: String,
    pub url: String,
    pub reason: String,
}

/// Why this exchange has no replayable fixture, or `None` if it has one or needs none.
pub fn replay_blocker(e: &Exchange) -> Option<String> {
    // No status, or cut off before the page got anything: the page never saw a response to reproduce.
    if !is_api(e) || e.status.is_none() || matches!(e.completion, Completion::Redirect | Completion::CancelledBeforeResponse) {
        return None;
    }
    match &e.body {
        BodyState::Captured => None,
        BodyState::SkippedStreaming => Some("streaming response: passed through, not recorded".into()),
        BodyState::SkippedDownload => Some("file download: passed through, not recorded".into()),
        BodyState::SkippedBinary => Some("binary response: not recorded".into()),
        BodyState::TooLarge => Some("response larger than the recording limit".into()),
        BodyState::Unavailable { reason } => Some(format!("body could not be recorded ({reason})")),
        BodyState::NotRecorded | BodyState::NoResponse => Some("no body recorded".into()),
    }
}

pub fn replay_blockers(records: &[Record]) -> Vec<Blocker> {
    records.iter().filter_map(|r| match &r.event {
        Event::Exchange(e) => replay_blocker(e).map(|reason| Blocker { seq: r.seq, method: e.method.clone(), url: e.url.clone(), reason }),
        _ => None,
    }).collect()
}

/// Every recorded step a generated test could not perform as recorded, as (record seq, reason): an action with
/// no verified locator (unresolved, or never settled), and an interaction the recorder saw but does not record.
/// Generation must stop or mark each of these for a person; a test that left them out would pass while
/// doing something other than what was recorded.
pub fn step_blockers(records: &[Record]) -> Vec<(u64, String)> {
    records.iter().filter_map(|r| match &r.event {
        Event::Action(a) if a.locator().is_none() => Some((r.seq, match &a.resolution {
            Resolution::Unresolved { reason } => format!("{:?} has no verified locator: {reason}", a.action),
            Resolution::Pending => format!("{:?} has no verified locator: it was never checked", a.action),
            Resolution::Verified { .. } => format!("{:?} has no verified locator", a.action),
        })),
        Event::Warning { code: WarningCode::UnsupportedFeature, detail } => Some((r.seq, format!("not recorded: {detail}"))),
        _ => None,
    }).collect()
}

/// A part of a request that the page makes up anew on every call, so replay must not compare its value.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Volatile {
    /// `query` or `body`.
    pub place: &'static str,
    /// The query parameter's name, or the JSON pointer of the body field.
    pub name: String,
    pub recorded: String,
    /// The evidence, for a person reading the fixture.
    pub why: String,
}

/// How long before its request a clock value may have been read, and how far the two clocks may disagree.
pub const CLOCK_BEFORE_MS: f64 = 5_000.0;
pub const CLOCK_AFTER_MS: f64 = 1_000.0;

/// Volatile parts of each API request, by record seq. Deliberately narrow: a value is volatile only if it is
/// the wall clock (epoch milliseconds or seconds) at the moment of its own request, and no earlier response
/// handed that value to the page (then it is data the page echoes, and replay reproduces it exactly).
/// Everything else is compared as recorded.
pub fn volatile(records: &[Record]) -> std::collections::BTreeMap<u64, Vec<Volatile>> {
    let mut out = std::collections::BTreeMap::new();
    let mut answers: Vec<&str> = Vec::new(); // response bodies seen so far
    for r in records {
        let Event::Exchange(e) = &r.event else { continue };
        if is_api(e) {
            let clock = |v: &str| -> Option<String> {
                let scale = match v.len() { 13 => 1.0, 10 => 1000.0, _ => return None };
                if !v.bytes().all(|b| b.is_ascii_digit()) || answers.iter().any(|a| a.contains(v)) {
                    return None;
                }
                let before = r.wall_ms - v.parse::<f64>().ok()? * scale;
                // A value in seconds was rounded down by up to a second.
                (-CLOCK_AFTER_MS..=CLOCK_BEFORE_MS + scale).contains(&before).then(|| format!("its value is the clock when the request was made ({before:.0} ms before the request started); the page makes it anew on every call"))
            };
            let mut found = Vec::new();
            let query: Vec<(&str, &str)> = e.url.split('#').next().unwrap_or("").split_once('?').map_or("", |x| x.1).split('&').filter_map(|p| p.split_once('=')).collect();
            for (name, value) in &query {
                // A name used twice cannot be told apart at replay: left exact.
                if query.iter().filter(|q| q.0 == *name).count() == 1 {
                    if let Some(why) = clock(value) {
                        found.push(Volatile { place: "query", name: name.to_string(), recorded: value.to_string(), why });
                    }
                }
            }
            if let Some(body) = e.req_body.as_deref().and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok()) {
                let from = found.len();
                let mut stack = vec![(String::new(), &body)];
                while let Some((at, v)) = stack.pop() {
                    match v {
                        serde_json::Value::Object(m) => stack.extend(m.iter().map(|(k, v)| (format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")), v))),
                        serde_json::Value::Array(a) => stack.extend(a.iter().enumerate().map(|(i, v)| (format!("{at}/{i}"), v))),
                        serde_json::Value::Number(_) | serde_json::Value::String(_) => {
                            let text = v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
                            if let Some(why) = clock(&text) {
                                found.push(Volatile { place: "body", name: at, recorded: text, why });
                            }
                        }
                        _ => {}
                    }
                }
                found[from..].sort_by(|a, b| a.name.cmp(&b.name));
            }
            if !found.is_empty() {
                out.insert(r.seq, found);
            }
        }
        if let Some(b) = &e.res_body {
            answers.push(b);
        }
    }
    out
}

struct Act {
    seq: u64,
    id: u64,
    start: f64,
}

/// A request already attributed to one action with assertable confidence; later requests may chain from it.
struct Resolved {
    start: f64,
    end: Option<f64>,
    action: u64,
    depth: usize,
}

/// Fill in `attribution` on every API exchange. Attributions set by the user (`Basis::Manual`) are kept.
pub fn attribute(records: &mut [Record]) {
    let mut acts: Vec<Act> = records.iter().filter_map(|r| match &r.event { Event::Action(a) => Some(Act { seq: r.seq, id: a.id, start: r.wall_ms }), _ => None }).collect();
    acts.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut navs: Vec<f64> = records.iter().filter(|r| matches!(r.event, Event::Navigation { .. })).map(|r| r.wall_ms).collect();
    navs.sort_by(f64::total_cmp);

    let mut order: Vec<usize> = (0..records.len()).filter(|&i| matches!(&records[i].event, Event::Exchange(e) if is_api(e))).collect();
    order.sort_by(|&a, &b| records[a].wall_ms.total_cmp(&records[b].wall_ms));

    // Polling: one endpoint, three or more requests at a steady interval, none issued by an action's dispatch.
    let mut samples: HashMap<String, Vec<(f64, bool)>> = HashMap::new();
    for &i in &order {
        if let Event::Exchange(e) = &records[i].event {
            samples.entry(endpoint(e)).or_default().push((records[i].wall_ms, e.issued_by.is_some()));
        }
    }
    let background: HashSet<String> = samples
        .into_iter()
        .filter(|(_, s)| {
            if s.len() < 3 || s.iter().any(|(_, by_action)| *by_action) {
                return false;
            }
            let mut gaps: Vec<f64> = s.windows(2).map(|w| w[1].0 - w[0].0).collect();
            gaps.sort_by(f64::total_cmp);
            let median = gaps[gaps.len() / 2];
            median >= 500.0 && gaps.iter().all(|g| g / median > 0.6 && g / median < 1.6)
        })
        .map(|(k, _)| k)
        .collect();

    let mut resolved: Vec<Resolved> = Vec::new();
    for i in order {
        let t = records[i].wall_ms;
        let Event::Exchange(e) = &mut records[i].event else { continue };
        if !matches!(e.attribution, Attribution::Action { basis: Basis::Manual, .. }) {
            let (attribution, depth) = decide(t, e, &acts, &navs, &background, &resolved);
            e.attribution = attribution;
            if let (Some(action), Some(depth)) = (e.attribution.assertable_action(), depth) {
                resolved.push(Resolved { start: t, end: e.ended_ms, action, depth });
            }
        }
    }
}

fn decide(t: f64, e: &Exchange, acts: &[Act], navs: &[f64], background: &HashSet<String>, resolved: &[Resolved]) -> (Attribution, Option<usize>) {
    // Strongest evidence, and the only kind that needs no clock: the browser reported this request
    // while exactly this action was being dispatched.
    if let Some(a) = e.issued_by.and_then(|id| acts.iter().find(|a| a.id == id)) {
        return (Attribution::Action { action_seq: a.seq, confidence: CHAIN_CONFIDENCE[0], basis: Basis::Sync }, Some(0));
    }
    if background.contains(&endpoint(e)) {
        return (Attribution::Background, None);
    }
    // Only actions in the current document can have caused this request.
    let doc_start = navs.iter().rev().find(|&&n| n <= t).copied().unwrap_or(f64::MIN);
    let live: Vec<&Act> = acts.iter().filter(|a| a.start >= doc_start && a.start <= t + CLOCK_SLACK_MS).collect();
    if live.is_empty() {
        return (Attribution::PageLoad, None);
    }
    let candidates: Vec<&&Act> = live.iter().filter(|a| t - a.start <= WINDOW_MS).collect();
    match candidates.len() {
        0 => (Attribution::Unattributed, None),
        1 => {
            // One possible cause. Confident only if it continues a chain that began with that action's dispatch.
            let a = candidates[0];
            // The request it follows is the one that ended most recently.
            let parent = resolved.iter().filter(|r| r.action == a.seq && r.start <= t && r.end.is_some_and(|end| t <= end + CHAIN_GAP_MS))
                .max_by(|x, y| x.end.unwrap_or(0.0).total_cmp(&y.end.unwrap_or(0.0))).map(|r| r.depth);
            match parent {
                Some(d) if d + 1 < CHAIN_CONFIDENCE.len() => (Attribution::Action { action_seq: a.seq, confidence: CHAIN_CONFIDENCE[d + 1], basis: Basis::Chain }, Some(d + 1)),
                Some(_) => (Attribution::Action { action_seq: a.seq, confidence: 0.7, basis: Basis::Chain }, None),
                None => (Attribution::Action { action_seq: a.seq, confidence: 0.5, basis: Basis::Window }, None),
            }
        }
        _ => {
            // Several possible causes and no evidence that excludes any: say so. More recent scores higher,
            // but the scores are a hint for a reviewer, never a decision.
            let w: Vec<f32> = candidates.iter().map(|a| 1.0 / (1.0 + ((t - a.start).max(0.0) / 1000.0) as f32)).collect();
            let total: f32 = w.iter().sum();
            (Attribution::Ambiguous { candidates: candidates.iter().zip(w).map(|(a, w)| Candidate { action_seq: a.seq, score: w / total }).collect() }, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: f64 = 1_794_000_000_000.0;

    struct B(Vec<Record>);
    impl B {
        fn push(&mut self, at: f64, event: Event) -> u64 {
            let seq = self.0.len() as u64 + 1;
            self.0.push(Record { seq, wall_ms: T0 + at, event });
            seq
        }
        fn nav(&mut self, at: f64) {
            self.push(at, Event::Navigation { url: "http://a.test/".into() });
        }
        /// Returns the record seq. The action id is seq + 1000, so tests cannot confuse the two.
        fn click(&mut self, at: f64) -> u64 {
            let id = self.0.len() as u64 + 1001;
            self.push(at, Event::Action(Action { id, action: ActionKind::Click, locators: vec![], value: None, secret: false, field_name: String::new(), url: "http://a.test/".into(), top_frame: true, ..Default::default() }))
        }
        /// `by`: seq of the action that was dispatching when the browser reported this request, if any.
        fn req(&mut self, at: f64, took: f64, path: &str, by: Option<u64>) -> u64 {
            self.push(at, Event::Exchange(Exchange {
                request_id: format!("r{at}"), resource_type: "Fetch".into(), method: "GET".into(), url: format!("http://a.test{path}"),
                req_headers: Headers::new(), req_body: None, status: Some(200), res_headers: Headers::new(), mime: "application/json".into(), res_body: None,
                body: BodyState::Captured, completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: Some(T0 + at + took),
                issued_by: by.map(|seq| seq + 1000),
            }))
        }
        fn run(mut self) -> HashMap<u64, Attribution> {
            attribute(&mut self.0);
            self.0.into_iter().filter_map(|r| match r.event { Event::Exchange(e) => Some((r.seq, e.attribution)), _ => None }).collect()
        }
    }
    fn b() -> B {
        let mut b = B(vec![]);
        b.nav(0.0);
        b
    }
    fn candidates(a: &Attribution) -> Vec<u64> {
        match a { Attribution::Ambiguous { candidates } => candidates.iter().map(|c| c.action_seq).collect(), other => panic!("expected ambiguous, got {other:?}") }
    }

    #[test]
    fn request_issued_during_dispatch_is_confident() {
        let mut b = b();
        let a = b.click(1000.0);
        let r = b.req(1001.2, 20.0, "/api/save", Some(a));
        let out = b.run();
        assert_eq!(out[&r], Attribution::Action { action_seq: a, confidence: 0.95, basis: Basis::Sync });
        assert_eq!(out[&r].assertable_action(), Some(a));
    }

    #[test]
    fn dispatch_evidence_wins_whatever_the_clocks_say() {
        // Two actions in the same millisecond (a field's change event, then the click that blurred it),
        // and a request stamped slightly BEFORE both. Order evidence still names the right one.
        let mut b = b();
        let fill = b.click(1000.0);
        let click = b.click(1000.0);
        let r = b.req(999.6, 20.0, "/api/save", Some(click));
        let out = b.run();
        assert_eq!(out[&r].assertable_action(), Some(click), "not {fill}");
    }

    #[test]
    fn closeness_in_time_alone_is_never_confident_when_two_actions_exist() {
        let mut b = b();
        let a = b.click(1000.0);
        let click_b = b.click(1500.0);
        let r = b.req(1500.3, 20.0, "/api/x", None); // 0.3 ms after B, but nothing says B issued it
        let out = b.run();
        assert_eq!(candidates(&out[&r]), vec![a, click_b]);
    }

    #[test]
    fn awaited_chain_after_a_single_action_is_confident_and_decays() {
        let mut b = b();
        let a = b.click(1000.0);
        let r1 = b.req(1001.0, 30.0, "/api/a", Some(a));
        let r2 = b.req(1033.0, 30.0, "/api/b", None); // starts 2 ms after r1 ends
        let r3 = b.req(1065.0, 30.0, "/api/c", None);
        let r4 = b.req(1097.0, 30.0, "/api/d", None);
        let r5 = b.req(1129.0, 30.0, "/api/e", None);
        let late = b.req(3000.0, 30.0, "/api/late", None); // no chain: nothing in flight nearby
        let out = b.run();
        assert_eq!(out[&r1].assertable_action(), Some(a));
        assert_eq!(out[&r2], Attribution::Action { action_seq: a, confidence: 0.9, basis: Basis::Chain });
        assert_eq!(out[&r3].assertable_action(), Some(a));
        assert_eq!(out[&r4], Attribution::Action { action_seq: a, confidence: 0.8, basis: Basis::Chain });
        assert_eq!(out[&r5].assertable_action(), None, "a fifth hop is too far from the evidence");
        assert_eq!(out[&late], Attribution::Action { action_seq: a, confidence: 0.5, basis: Basis::Window });
        assert!(out[&late].needs_review());
    }

    /// A26 at unit level. Each click issues one request during dispatch and one 150 ms later.
    /// Whatever the gap, no request may be attributed with assertable confidence to the wrong click.
    #[test]
    fn rapid_successive_clicks_are_never_confidently_misattributed() {
        for gap in [0.0, 1.0, 20.0, 50.0, 100.0, 250.0, 500.0] {
            let mut b = b();
            let a = b.click(1000.0);
            let a_now = b.req(1000.8, 40.0, "/api/x?cause=a", Some(a));
            let click_b = b.click(1000.0 + gap);
            let b_now = b.req(1000.0 + gap + 0.8, 40.0, "/api/x?cause=b", Some(click_b));
            let a_late = b.req(1150.0, 40.0, "/api/y?cause=a", None);
            let b_late = b.req(1150.0 + gap, 40.0, "/api/y?cause=b", None);
            let out = b.run();

            assert_eq!(out[&a_now].assertable_action(), Some(a), "gap {gap}");
            assert_eq!(out[&b_now].assertable_action(), Some(click_b), "gap {gap}");
            for (req, truth) in [(a_late, a), (b_late, click_b)] {
                if let Some(got) = out[&req].assertable_action() {
                    assert_eq!(got, truth, "gap {gap}: confident and wrong");
                }
            }
            // B's delayed request always has two plausible causes.
            let c = candidates(&out[&b_late]);
            assert!(c.contains(&a) && c.contains(&click_b), "gap {gap}: {c:?}");
            // A's delayed request lands after B's click when the gap is short: also ambiguous.
            if gap < 150.0 {
                let c = candidates(&out[&a_late]);
                assert!(c.contains(&a) && c.contains(&click_b), "gap {gap}: {c:?}");
            }
        }
    }

    #[test]
    fn delayed_request_landing_inside_another_actions_chain_stays_ambiguous() {
        // A's timer fires while B's request is in flight. Timing alone would say "B". It must not.
        let mut b = b();
        let a = b.click(1000.0);
        let click_b = b.click(1250.0);
        let b_now = b.req(1251.0, 100.0, "/api/b", Some(click_b));
        let a_late = b.req(1300.0, 20.0, "/api/a-late", None);
        let out = b.run();
        assert_eq!(out[&b_now].assertable_action(), Some(click_b));
        assert_eq!(out[&a_late].assertable_action(), None);
        let c = candidates(&out[&a_late]);
        assert!(c.contains(&a) && c.contains(&click_b));
    }

    #[test]
    fn dispatch_evidence_for_an_unknown_action_is_ignored() {
        let mut b = b();
        let a = b.click(1000.0);
        let r = b.req(1001.0, 10.0, "/api/x", Some(777)); // id 1777: no such action in the session
        assert_eq!(b.run()[&r], Attribution::Action { action_seq: a, confidence: 0.5, basis: Basis::Window });
    }

    #[test]
    fn polling_is_background_even_in_a_short_recording() {
        let mut b = b();
        b.click(500.0);
        let pings: Vec<u64> = (0..3).map(|i| b.req(900.0 + 1000.0 * i as f64, 5.0, "/api/ping", None)).collect();
        let out = b.run();
        assert!(pings.iter().all(|p| out[p] == Attribution::Background));
    }

    #[test]
    fn a_button_pressed_at_a_steady_pace_is_not_polling() {
        let mut b = b();
        let reqs: Vec<(u64, u64)> = (0..4).map(|i| { let at = 1000.0 * (i + 1) as f64; let c = b.click(at); (c, b.req(at + 1.0, 5.0, "/api/refresh", Some(c))) }).collect();
        let out = b.run();
        for (click, req) in reqs {
            assert_eq!(out[&req].assertable_action(), Some(click));
        }
    }

    #[test]
    fn requests_before_any_action_in_the_document_are_page_load() {
        let mut b = b();
        let first = b.req(50.0, 10.0, "/api/boot", None);
        let link = b.click(1000.0);
        b.nav(1200.0); // the click navigated
        let second = b.req(1250.0, 10.0, "/api/boot2", None);
        let out = b.run();
        assert_eq!(out[&first], Attribution::PageLoad);
        assert_eq!(out[&second], Attribution::PageLoad, "an action in the previous document is not a cause (click {link})");
    }

    #[test]
    fn request_long_after_the_last_action_is_unattributed() {
        let mut b = b();
        b.click(1000.0);
        let r = b.req(1000.0 + WINDOW_MS + 500.0, 10.0, "/api/late", None);
        assert_eq!(b.run()[&r], Attribution::Unattributed);
    }

    #[test]
    fn manual_attribution_is_kept() {
        let mut b = b();
        let a = b.click(1000.0);
        b.click(1100.0);
        let r = b.req(1500.0, 10.0, "/api/x", None);
        let manual = Attribution::Action { action_seq: a, confidence: 1.0, basis: Basis::Manual };
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            e.attribution = manual.clone();
        }
        assert_eq!(b.run()[&r], manual);
    }

    #[test]
    fn every_response_without_a_body_is_a_replay_blocker() {
        let mut b = b();
        let ok = b.req(10.0, 5.0, "/api/ok", None);
        let cases = [
            (BodyState::Unavailable { reason: "timeout".into() }, Completion::Finished, true),
            (BodyState::Unavailable { reason: "timeout".into() }, Completion::OpenAtSessionEnd, true),
            (BodyState::SkippedStreaming, Completion::OpenAtSessionEnd, true),
            (BodyState::SkippedDownload, Completion::Finished, true),
            (BodyState::SkippedBinary, Completion::Finished, true),
            (BodyState::TooLarge, Completion::Finished, true),
            (BodyState::Captured, Completion::UnreadByPage, false),
            (BodyState::NotRecorded, Completion::Redirect, false),
            (BodyState::Unavailable { reason: "exchange closed before the copy finished".into() }, Completion::CancelledBeforeResponse, false),
        ];
        let mut expected = vec![];
        for (i, (body, completion, blocks)) in cases.into_iter().enumerate() {
            let seq = b.req(100.0 + i as f64, 5.0, &format!("/api/case{i}"), None);
            if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
                (e.body, e.completion) = (body, completion);
            }
            if blocks { expected.push(seq); }
        }
        // No response at all: nothing to reproduce.
        let none = b.req(300.0, 5.0, "/api/none", None);
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            (e.status, e.body, e.completion) = (None, BodyState::NoResponse, Completion::Failed { error: "net::ERR_FAILED".into() });
        }
        let got: Vec<u64> = replay_blockers(&b.0).iter().map(|x| x.seq).collect();
        assert_eq!(got, expected);
        assert!(!got.contains(&ok) && !got.contains(&none));
        assert!(replay_blockers(&b.0)[0].reason.contains("timeout"));
    }

    #[test]
    fn every_step_without_a_verified_locator_blocks_generation() {
        let mut b = b();
        let good = Locator { kind: LocatorKind::Preferred, selector: "s".into(), code: "getByRole('button')".into(), matches: 1, hits_target: true };
        let verified = Resolution::Verified { when: ResolvedWhen::AfterAction, resolve_ms: 1.0, queued_ms: 1.0 };
        let cases = [
            (verified.clone(), vec![good.clone()], false),
            (Resolution::Unresolved { reason: "too many actions were waiting for a locator".into() }, vec![], true),
            (Resolution::Pending, vec![], true),
            (Resolution::Pending, vec![good.clone()], true), // a locator that was never confirmed is not usable
            (verified.clone(), vec![Locator { matches: 2, ..good.clone() }], true),
            (verified, vec![], true), // e.g. its locator quoted a secret and was redacted
        ];
        let mut expected = vec![];
        for (i, (resolution, locators, blocks)) in cases.into_iter().enumerate() {
            let seq = b.click(1000.0 + i as f64);
            if let Event::Action(a) = &mut b.0.last_mut().unwrap().event {
                (a.resolution, a.locators) = (resolution, locators);
            }
            if blocks { expected.push(seq); }
        }
        expected.push(b.push(2000.0, Event::Warning { code: WarningCode::UnsupportedFeature, detail: "file upload".into() }));
        b.push(2001.0, Event::Warning { code: WarningCode::LocatorSlow, detail: "slow".into() });
        let got = step_blockers(&b.0);
        assert_eq!(got.iter().map(|x| x.0).collect::<Vec<_>>(), expected);
        assert!(got[0].1.contains("too many actions"), "{}", got[0].1);
    }

    #[test]
    fn only_a_value_that_is_the_clock_of_its_own_request_is_volatile() {
        let mut b = b();
        let now = |at: f64| format!("{:.0}", T0 + at);
        // The cache-buster of the reference app: read 1 ms before the request.
        let busted = b.req(1000.0, 5.0, &format!("/api/items?cause=load&_={}", now(999.0)), None);
        // Meaningful numbers, a 13-digit id that is not the time, a time from yesterday, a name used twice.
        let plain = b.req(1100.0, 5.0, &format!("/api/items?page=2&id=1794000009999&since={:.0}&limit=10&t={}&t={}", T0 - 86_400_000.0, now(1100.0), now(1100.0)), None);
        // In seconds, and inside a JSON body (number and string), next to fields that must stay exact.
        let secs = b.req(1200.0, 5.0, &format!("/api/x?ts={:.0}", (T0 + 1200.0) / 1000.0), None);
        let body = b.req(1300.0, 5.0, "/api/add", None);
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            e.req_body = Some(format!(r#"{{"name":"a","n":7,"meta":{{"ts":{},"sent":"{}"}},"list":[{}]}}"#, now(1299.0), now(1298.0), now(1297.0)));
        }
        // The server handed out a number that happens to be the time; the page sends it back: data, not volatile.
        let issued = b.req(1400.0, 5.0, "/api/create", None);
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            e.res_body = Some(format!(r#"{{"id":{}}}"#, now(1401.0)));
        }
        let echoed = b.req(1500.0, 5.0, &format!("/api/items?id={}", now(1401.0)), None);
        let v = volatile(&b.0);
        let names = |seq: u64| v.get(&seq).map(|l| l.iter().map(|x| (x.place, x.name.as_str())).collect::<Vec<_>>()).unwrap_or_default();
        assert_eq!(names(busted), [("query", "_")]);
        assert!(v[&busted][0].recorded == now(999.0) && v[&busted][0].why.contains("1 ms before"), "{:?}", v[&busted]);
        assert_eq!(names(plain), [], "nothing here is evidence of a clock read for this request");
        assert_eq!(names(secs), [("query", "ts")]);
        assert_eq!(names(body), [("body", "/list/0"), ("body", "/meta/sent"), ("body", "/meta/ts")]);
        assert_eq!((names(issued), names(echoed)), (vec![], vec![]));
    }

    #[test]
    fn non_api_exchanges_are_left_alone() {
        let mut b = b();
        let a = b.click(1000.0);
        let r = b.req(1001.0, 10.0, "/app.js", Some(a));
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            e.resource_type = "Script".into();
        }
        assert_eq!(b.run()[&r], Attribution::Unanalyzed);
    }
}
