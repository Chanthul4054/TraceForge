//! Session analysis. Pure: records in, records out. Day 1 contains attribution only (DESIGN.md D18).
//!
//! The rule that matters: a request is attributed with assertable confidence only on evidence that
//! excludes every other action. When two actions are plausible the result is `Ambiguous`, never a guess.
use std::collections::{HashMap, HashSet};
use tf_model::*;

/// Slack around an action's dispatch window. The page clock (`Date.now()`) is whole milliseconds, rounded
/// down, so the true window can extend up to 1 ms past the reported end; 0.5 ms covers clock jitter.
pub const SYNC_BEFORE_MS: f64 = 0.5;
pub const SYNC_AFTER_MS: f64 = 1.5;
/// How far back an action can be and still be a candidate cause.
pub const WINDOW_MS: f64 = 10_000.0;
/// A request starting this soon after another one ends may be the next step of an awaited chain.
pub const CHAIN_GAP_MS: f64 = 100.0;

/// Confidence by evidence: synchronous start, then each further hop of an awaited chain.
const CHAIN_CONFIDENCE: [f32; 4] = [0.95, 0.9, 0.85, 0.8];

pub fn is_api(e: &Exchange) -> bool {
    matches!(e.resource_type.as_str(), "Fetch" | "XHR")
}

fn endpoint(e: &Exchange) -> String {
    format!("{} {}", e.method, e.url.split(['?', '#']).next().unwrap_or(""))
}

struct Act {
    seq: u64,
    start: f64,
    end: f64,
}
impl Act {
    fn dispatched(&self, t: f64) -> bool {
        t >= self.start - SYNC_BEFORE_MS && t <= self.end + SYNC_AFTER_MS
    }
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
    let mut acts: Vec<Act> = records
        .iter()
        .filter_map(|r| match &r.event {
            Event::Action(a) => Some(Act { seq: r.seq, start: r.wall_ms, end: a.task_end_ms.unwrap_or(r.wall_ms).max(r.wall_ms) }),
            _ => None,
        })
        .collect();
    acts.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut navs: Vec<f64> = records.iter().filter(|r| matches!(r.event, Event::Navigation { .. })).map(|r| r.wall_ms).collect();
    navs.sort_by(f64::total_cmp);

    let mut order: Vec<usize> = (0..records.len()).filter(|&i| matches!(&records[i].event, Event::Exchange(e) if is_api(e))).collect();
    order.sort_by(|&a, &b| records[a].wall_ms.total_cmp(&records[b].wall_ms));

    // Polling: one endpoint, three or more requests at a steady interval, none issued by an action's dispatch.
    let mut times: HashMap<String, Vec<f64>> = HashMap::new();
    for &i in &order {
        if let Event::Exchange(e) = &records[i].event {
            times.entry(endpoint(e)).or_default().push(records[i].wall_ms);
        }
    }
    let background: HashSet<String> = times
        .into_iter()
        .filter(|(_, t)| {
            if t.len() < 3 || t.iter().any(|&x| acts.iter().any(|a| a.dispatched(x))) {
                return false;
            }
            let mut gaps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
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
            let (attribution, depth) = decide(t, &endpoint(e), &acts, &navs, &background, &resolved);
            e.attribution = attribution;
            if let (Some(action), Some(depth)) = (e.attribution.assertable_action(), depth) {
                resolved.push(Resolved { start: t, end: e.ended_ms, action, depth });
            }
        }
    }
}

fn decide(t: f64, endpoint: &str, acts: &[Act], navs: &[f64], background: &HashSet<String>, resolved: &[Resolved]) -> (Attribution, Option<usize>) {
    if background.contains(endpoint) {
        return (Attribution::Background, None);
    }
    // Only actions in the current document can have caused this request.
    let doc_start = navs.iter().rev().find(|&&n| n <= t).copied().unwrap_or(f64::MIN);
    let live: Vec<&Act> = acts.iter().filter(|a| a.start >= doc_start && a.start - SYNC_BEFORE_MS <= t).collect();
    if live.is_empty() {
        return (Attribution::PageLoad, None);
    }

    // Strongest evidence: the request started while exactly one action was being dispatched.
    let sync: Vec<&&Act> = live.iter().filter(|a| a.dispatched(t)).collect();
    if sync.len() == 1 {
        return (Attribution::Action { action_seq: sync[0].seq, confidence: CHAIN_CONFIDENCE[0], basis: Basis::Sync }, Some(0));
    }
    if sync.len() > 1 {
        let score = 1.0 / sync.len() as f32;
        return (Attribution::Ambiguous { candidates: sync.iter().map(|a| Candidate { action_seq: a.seq, score }).collect() }, None);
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
            let w: Vec<f32> = candidates.iter().map(|a| 1.0 / (1.0 + ((t - a.start) / 1000.0) as f32)).collect();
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
        /// An action whose dispatch took `task` ms.
        fn click(&mut self, at: f64, task: f64) -> u64 {
            self.push(at, Event::Action(Action { action: ActionKind::Click, locators: vec![], value: None, secret: false, field_name: String::new(), url: "http://a.test/".into(), top_frame: true, task_end_ms: Some(T0 + at + task) }))
        }
        fn req(&mut self, at: f64, took: f64, path: &str) -> u64 {
            self.push(at, Event::Exchange(Exchange {
                request_id: format!("r{at}"), resource_type: "Fetch".into(), method: "GET".into(), url: format!("http://a.test{path}"),
                req_headers: Headers::new(), req_body: None, status: Some(200), res_headers: Headers::new(), mime: "application/json".into(), res_body: None,
                body: BodyState::Captured, completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: Some(T0 + at + took),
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
        let a = b.click(1000.0, 3.0);
        let r = b.req(1001.2, 20.0, "/api/save");
        let out = b.run();
        assert_eq!(out[&r], Attribution::Action { action_seq: a, confidence: 0.95, basis: Basis::Sync });
        assert_eq!(out[&r].assertable_action(), Some(a));
    }

    #[test]
    fn awaited_chain_after_a_single_action_is_confident_and_decays() {
        let mut b = b();
        let a = b.click(1000.0, 2.0);
        let r1 = b.req(1001.0, 30.0, "/api/a"); // sync
        let r2 = b.req(1033.0, 30.0, "/api/b"); // starts 2 ms after r1 ends
        let r3 = b.req(1065.0, 30.0, "/api/c");
        let r4 = b.req(1097.0, 30.0, "/api/d");
        let r5 = b.req(1129.0, 30.0, "/api/e");
        let late = b.req(3000.0, 30.0, "/api/late"); // no chain: nothing in flight nearby
        let out = b.run();
        assert_eq!(out[&r1].assertable_action(), Some(a));
        assert_eq!(out[&r2], Attribution::Action { action_seq: a, confidence: 0.9, basis: Basis::Chain });
        assert_eq!(out[&r3].assertable_action(), Some(a));
        assert_eq!(out[&r4], Attribution::Action { action_seq: a, confidence: 0.8, basis: Basis::Chain });
        assert_eq!(out[&r5].assertable_action(), None, "a fifth hop is too far from the evidence");
        assert_eq!(out[&late], Attribution::Action { action_seq: a, confidence: 0.5, basis: Basis::Window });
        assert!(out[&late].needs_review());
    }

    /// A26 at unit level. Each click fires one request at once and one 150 ms later.
    /// Whatever the gap, no request may be attributed with assertable confidence to the wrong click.
    #[test]
    fn rapid_successive_clicks_are_never_confidently_misattributed() {
        for gap in [20.0, 50.0, 100.0, 250.0, 500.0] {
            let mut b = b();
            let a = b.click(1000.0, 2.0);
            let a_now = b.req(1000.8, 40.0, "/api/x?cause=a");
            let click_b = b.click(1000.0 + gap, 2.0);
            let b_now = b.req(1000.0 + gap + 0.8, 40.0, "/api/x?cause=b");
            let a_late = b.req(1150.0, 40.0, "/api/y?cause=a");
            let b_late = b.req(1150.0 + gap, 40.0, "/api/y?cause=b");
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
        let a = b.click(1000.0, 2.0);
        let click_b = b.click(1250.0, 2.0);
        let b_now = b.req(1251.0, 100.0, "/api/b");
        let a_late = b.req(1300.0, 20.0, "/api/a-late");
        let out = b.run();
        assert_eq!(out[&b_now].assertable_action(), Some(click_b));
        assert_eq!(out[&a_late].assertable_action(), None);
        let c = candidates(&out[&a_late]);
        assert!(c.contains(&a) && c.contains(&click_b));
    }

    #[test]
    fn overlapping_dispatch_windows_are_ambiguous() {
        // Cannot happen on one thread, but clocks are coarse: if two windows both contain the request, do not pick.
        let mut b = b();
        let a = b.click(1000.0, 5.0);
        let click_b = b.click(1004.0, 5.0);
        let r = b.req(1004.5, 10.0, "/api/x");
        let out = b.run();
        assert_eq!(candidates(&out[&r]), vec![a, click_b]);
    }

    #[test]
    fn action_without_a_reported_end_gets_only_the_slack_window() {
        let mut b = b();
        let seq = b.push(1000.0, Event::Action(Action { action: ActionKind::Click, locators: vec![], value: None, secret: false, field_name: String::new(), url: String::new(), top_frame: true, task_end_ms: None }));
        let near = b.req(1001.0, 2.0, "/api/near");
        let far = b.req(1300.0, 10.0, "/api/far");
        let out = b.run();
        assert_eq!(out[&near].assertable_action(), Some(seq));
        assert_eq!(out[&far], Attribution::Action { action_seq: seq, confidence: 0.5, basis: Basis::Window });
    }

    #[test]
    fn polling_is_background_even_in_a_short_recording() {
        let mut b = b();
        b.click(500.0, 2.0);
        let pings: Vec<u64> = (0..3).map(|i| b.req(900.0 + 1000.0 * i as f64, 5.0, "/api/ping")).collect();
        let out = b.run();
        assert!(pings.iter().all(|p| out[p] == Attribution::Background));
    }

    #[test]
    fn a_button_pressed_at_a_steady_pace_is_not_polling() {
        let mut b = b();
        let reqs: Vec<(u64, u64)> = (0..4).map(|i| { let at = 1000.0 * (i + 1) as f64; (b.click(at, 2.0), b.req(at + 1.0, 5.0, "/api/refresh")) }).collect();
        let out = b.run();
        for (click, req) in reqs {
            assert_eq!(out[&req].assertable_action(), Some(click));
        }
    }

    #[test]
    fn requests_before_any_action_in_the_document_are_page_load() {
        let mut b = b();
        let first = b.req(50.0, 10.0, "/api/boot");
        let link = b.click(1000.0, 1.0);
        b.nav(1200.0); // the click navigated
        let second = b.req(1250.0, 10.0, "/api/boot2");
        let out = b.run();
        assert_eq!(out[&first], Attribution::PageLoad);
        assert_eq!(out[&second], Attribution::PageLoad, "an action in the previous document is not a cause (click {link})");
    }

    #[test]
    fn request_long_after_the_last_action_is_unattributed() {
        let mut b = b();
        b.click(1000.0, 2.0);
        let r = b.req(1000.0 + WINDOW_MS + 500.0, 10.0, "/api/late");
        assert_eq!(b.run()[&r], Attribution::Unattributed);
    }

    #[test]
    fn manual_attribution_is_kept() {
        let mut b = b();
        let a = b.click(1000.0, 2.0);
        b.click(1100.0, 2.0);
        let r = b.req(1500.0, 10.0, "/api/x");
        let manual = Attribution::Action { action_seq: a, confidence: 1.0, basis: Basis::Manual };
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            e.attribution = manual.clone();
        }
        assert_eq!(b.run()[&r], manual);
    }

    #[test]
    fn non_api_exchanges_are_left_alone() {
        let mut b = b();
        b.click(1000.0, 2.0);
        let r = b.req(1001.0, 10.0, "/app.js");
        if let Event::Exchange(e) = &mut b.0.last_mut().unwrap().event {
            e.resource_type = "Script".into();
        }
        assert_eq!(b.run()[&r], Attribution::Unanalyzed);
    }
}
