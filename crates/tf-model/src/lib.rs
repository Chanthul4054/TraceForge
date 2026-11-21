//! TraceForge session model. Types only: no I/O, no analysis.
//! A session is an append-only sequence of `Record`s.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u32 = 1;

/// Minimum confidence at which an attribution may drive a generated wait or assertion.
pub const ASSERTABLE_CONFIDENCE: f32 = 0.8;

pub type Headers = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub seq: u64,
    pub wall_ms: f64,
    #[serde(flatten)]
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    SessionStarted {
        schema_version: u32,
        browser: String,
        target_url: String,
        /// The engine that generated and checked every locator in this session, e.g. `playwright 1.65.1`.
        #[serde(default)]
        locator_engine: String,
    },
    Navigation { url: String },
    Action(Action),
    /// The locator result for an action whose locator was not ready when the action happened.
    /// Finalisation copies it into the action; the record stays as the timing evidence.
    LocatorResolved { action_id: u64, locators: Vec<Locator>, resolution: Resolution },
    Exchange(Exchange),
    Warning { code: WarningCode, detail: String },
    SessionEnded { reason: EndReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningCode {
    RendererCrashed,
    CrossOriginFrame,
    BodyCopyTimeout,
    /// A WebSocket was opened. Its frames are not recorded and cannot be replayed.
    WebSocketNotRecorded,
    /// An action has no locator that the engine resolved to exactly the element acted on, on the page as it
    /// was when the action happened. A generated step for it would be a guess, so there must be none without
    /// a human choosing a locator. `detail` names the action and the reason.
    LocatorUnverified,
    /// Generating and checking the locator of one action took more than `SLOW_LOCATOR_MS` of the page's thread.
    LocatorSlow,
    UnsupportedFeature,
    /// The recorder could not keep up (slow disk, too much traffic). It made the browser wait rather than drop
    /// anything; bodies it could not hold are marked unavailable one by one. `detail` has the figures.
    RecorderOverloaded,
    /// The session was rebuilt from an interrupted recording. Its final redaction pass ran without the
    /// recorder's memory of the secrets it had seen, so it gives a weaker guarantee and must not be exported
    /// without review.
    RecoveredSession,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Stopped,
    BrowserClosed,
    BrowserCrashed,
    BrowserUnresponsive,
    /// The recorder itself died. Written by recovery, never by a recorder.
    Interrupted,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Action {
    /// Unique within the session. An exchange names it in `issued_by`.
    pub id: u64,
    pub action: ActionKind,
    /// What the target was when the action happened, captured in the event handler.
    #[serde(default)]
    pub target: Option<Target>,
    /// Why no verified locator was ready when the action happened. Empty when one was, except when it was verified
    /// at the start of the action's press: then what the press changed.
    #[serde(default)]
    pub ahead: String,
    /// Filled together with `resolution`. Empty while pending and when unresolved.
    pub locators: Vec<Locator>,
    #[serde(default)]
    pub resolution: Resolution,
    /// Time spent in the recorder's own event handler for this action, in ms. If the page did not report the
    /// end of the dispatch in time, this is the handler's time up to (not including) sending its report.
    #[serde(default)]
    pub capture_ms: Option<f32>,
    /// How long the event had waited for the page's thread when the handler started, in ms. Includes any
    /// locator work that was running at that moment.
    #[serde(default)]
    pub input_delay_ms: f32,
    /// Typed text, chosen option or pressed key. Always `None` when `secret` is true: the value never leaves the page.
    pub value: Option<String>,
    pub secret: bool,
    pub field_name: String,
    pub url: String,
    pub top_frame: bool,
}
impl Action {
    /// The locator a generated step may use: the first verified one of a verified resolution.
    /// `None` means the step needs a human.
    pub fn locator(&self) -> Option<&Locator> {
        matches!(self.resolution, Resolution::Verified { .. }).then(|| self.locators.iter().find(|l| l.verified())).flatten()
    }
}

/// A locator resolution slower than this is reported in the session.
pub const SLOW_LOCATOR_MS: f32 = 50.0;

/// Whether an action has a locator that may be used, and what it cost to find out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Resolution {
    /// Not known yet. Never present in a finalised session.
    #[default]
    Pending,
    /// The engine generated the locators and resolved them against the page exactly as it was at the action, or,
    /// for an action a press produced, as it was when that press began (`when` says which).
    /// `resolve_ms`: engine time on the page's thread. `queued_ms`: wait between the action and that work
    /// (zero when it was done before the action).
    Verified { when: ResolvedWhen, resolve_ms: f32, queued_ms: f32 },
    /// The page changed, navigated or lost the target before it could be checked, or the engine found no
    /// locator that matches only the target. Nothing was guessed.
    Unresolved { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedWhen {
    /// While the pointer rested on, or focus was in, the element; the page did not change before the action.
    BeforeAction,
    /// Checked ahead, and still true when the trusted press that produced the action began (pointer-down, before
    /// any page handler); the press itself then changed the page. The locator matched only the target on the page
    /// as it was when the press began, which is the page a replay resolves the target against before it presses.
    /// It is not a claim that the locator stayed unique through the press's own changes (DESIGN.md A30).
    AtPressStart,
    /// From the queue after the action; the page had not changed since the action.
    AfterAction,
}

/// DOM evidence of an action's target at the moment of the action.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub tag: String,
    /// `id`, `data-testid`, `name`, `type`, `role`, `aria-label`, `placeholder`, `href`, where present.
    pub attrs: BTreeMap<String, String>,
    /// Up to 80 characters of the element's text. Empty for text fields: a typed value is never evidence.
    pub text: String,
    /// Index among siblings at each level, from the root element down to the target.
    pub path: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    #[default]
    Click,
    Fill,
    /// `value` is the chosen option's value.
    Select,
    Check,
    Uncheck,
    /// `value` is the key. Only `Enter` in a text field is recorded.
    Press,
}

/// A way to find the element of an action again, generated and checked in the page by Playwright's own
/// selector engine at the moment of the action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Locator {
    pub kind: LocatorKind,
    /// Playwright selector, e.g. `internal:role=button[name="Save"i]`.
    pub selector: String,
    /// The same as Playwright code, e.g. `getByRole('button', { name: 'Save' })`.
    pub code: String,
    /// How many elements the engine resolved the selector to when the action happened.
    pub matches: u32,
    /// The single match is the element acted on (or the interactive element containing it).
    pub hits_target: bool,
}
impl Locator {
    /// Only a verified locator may be used in a generated test.
    pub fn verified(&self) -> bool {
        self.matches == 1 && self.hits_target
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocatorKind {
    /// What Playwright's own recorder would pick: test id, role and name, label, placeholder, text.
    Preferred,
    /// Structure only, no user-visible text. Fallback for when the text changes.
    Css,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exchange {
    pub request_id: String,
    pub resource_type: String,
    pub method: String,
    pub url: String,
    pub req_headers: Headers,
    pub req_body: Option<String>,
    /// `None` when no response arrived.
    pub status: Option<u16>,
    pub res_headers: Headers,
    pub mime: String,
    pub res_body: Option<String>,
    pub body: BodyState,
    pub completion: Completion,
    pub attribution: Attribution,
    /// Wall-clock end of the response, when Chrome reported one. The record's `wall_ms` is the request start.
    pub ended_ms: Option<f64>,
    /// Id of the action that was being dispatched when the browser reported this request, if any.
    /// Taken from the order of the browser's event stream, not from clocks.
    pub issued_by: Option<u64>,
}

/// Why a response body is or is not present. A missing body is never represented as an empty one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BodyState {
    Captured,
    /// Not an API call (document, script, image…): bodies are not recorded.
    NotRecorded,
    SkippedBinary,
    /// A stream (SSE, NDJSON…): passed straight to the page, never buffered.
    SkippedStreaming,
    /// A file download: passed straight to the page, never buffered.
    SkippedDownload,
    TooLarge,
    Unavailable { reason: String },
    /// There was no response to have a body.
    NoResponse,
}

/// How the exchange was closed (DESIGN.md D14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Completion {
    Finished,
    Failed { error: String },
    Redirect,
    UnreadByPage,
    /// The page had the response (at least its headers) when its document was navigated away.
    CutOffByNavigation,
    /// The page never received a response. The browser may have: `status` is then set.
    CancelledBeforeResponse,
    OpenAtSessionEnd,
}

/// Which user action caused a request (DESIGN.md D18). Uncertainty is a value, not a low number on a guess.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Attribution {
    /// Capture has not been analysed yet.
    Unanalyzed,
    Action { action_seq: u64, confidence: f32, basis: Basis },
    /// Two or more actions are plausible. Never resolved by guessing.
    Ambiguous { candidates: Vec<Candidate> },
    Background,
    PageLoad,
    Unattributed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// Started within the synchronous window of exactly one action.
    Sync,
    /// Follows a request already attributed to exactly one action.
    Chain,
    /// Only one action in the time window; no stronger evidence.
    Window,
    /// Assigned by the user.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub action_seq: u64,
    pub score: f32,
}

impl Attribution {
    /// The action this request may be used to wait on or assert against, if any.
    /// Ambiguous, low-confidence, background and unanalysed requests return `None`.
    pub fn assertable_action(&self) -> Option<u64> {
        match self {
            Attribution::Action { action_seq, confidence, .. } if *confidence >= ASSERTABLE_CONFIDENCE => Some(*action_seq),
            _ => None,
        }
    }

    /// True when a person should look at this before trusting it.
    pub fn needs_review(&self) -> bool {
        match self {
            Attribution::Ambiguous { .. } | Attribution::Unattributed => true,
            Attribution::Action { confidence, .. } => *confidence < ASSERTABLE_CONFIDENCE,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(attribution: Attribution) -> Exchange {
        Exchange {
            request_id: "r1".into(), resource_type: "Fetch".into(), method: "POST".into(), url: "http://a.test/api/x".into(),
            req_headers: Headers::from([("content-type".into(), "application/json".into())]), req_body: Some("{}".into()),
            status: Some(201), res_headers: Headers::new(), mime: "application/json".into(), res_body: Some("{\"id\":1}".into()),
            body: BodyState::Captured, completion: Completion::Finished, attribution, ended_ms: Some(1794666839900.0), issued_by: Some(4),
        }
    }
    fn roundtrip(event: Event) {
        let r = Record { seq: 7, wall_ms: 1794666839811.5, event };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Record>(&s).unwrap(), r, "{s}");
    }

    #[test]
    fn only_a_verified_locator_is_offered_for_generation() {
        let l = |matches, hits_target| Locator { kind: LocatorKind::Preferred, selector: "s".into(), code: "c".into(), matches, hits_target };
        let verified = Resolution::Verified { when: ResolvedWhen::BeforeAction, resolve_ms: 3.0, queued_ms: 0.0 };
        let mut a = Action { id: 1, locators: vec![l(2, false), l(1, false), l(0, false)], resolution: verified.clone(), top_frame: true, ..Default::default() };
        assert_eq!(a.locator(), None, "ambiguous, wrong-element and dead locators are never offered");
        a.locators.push(l(1, true));
        assert_eq!(a.locator(), Some(&l(1, true)));
        for state in [Resolution::Pending, Resolution::Unresolved { reason: "the page changed".into() }] {
            a.resolution = state;
            assert_eq!(a.locator(), None, "a locator is offered only when its resolution is verified");
        }
        a.resolution = verified;
        a.locators.clear();
        assert_eq!(a.locator(), None);
    }

    #[test]
    fn every_event_kind_round_trips() {
        roundtrip(Event::SessionStarted { schema_version: SCHEMA_VERSION, browser: "Chrome/157".into(), target_url: "http://a.test".into(), locator_engine: "playwright 1.65.1".into() });
        roundtrip(Event::Navigation { url: "http://a.test/".into() });
        roundtrip(Event::Action(Action {
            action: ActionKind::Fill, secret: true, value: None, field_name: "password".into(), url: "http://a.test/".into(), top_frame: true, id: 4,
            target: Some(Target { tag: "input".into(), attrs: [("type".to_string(), "password".to_string())].into(), text: String::new(), path: vec![1, 0, 2] }),
            resolution: Resolution::Verified { when: ResolvedWhen::AfterAction, resolve_ms: 4.5, queued_ms: 12.0 }, capture_ms: Some(0.3), input_delay_ms: 1.0, ahead: "the check ahead had not run yet".into(),
            locators: vec![Locator { kind: LocatorKind::Preferred, selector: "internal:label=\"Password\"i".into(), code: "getByLabel('Password')".into(), matches: 1, hits_target: true },
                           Locator { kind: LocatorKind::Css, selector: "#password".into(), code: "locator('#password')".into(), matches: 2, hits_target: false }],
        }));
        roundtrip(Event::LocatorResolved { action_id: 4, locators: vec![], resolution: Resolution::Unresolved { reason: "the page changed before the target could be verified".into() } });
        roundtrip(Event::LocatorResolved { action_id: 5, locators: vec![], resolution: Resolution::Pending });
        roundtrip(Event::Warning { code: WarningCode::BodyCopyTimeout, detail: "GET /slow".into() });
        roundtrip(Event::Warning { code: WarningCode::WebSocketNotRecorded, detail: "ws://a.test/ws".into() });
        roundtrip(Event::SessionEnded { reason: EndReason::BrowserUnresponsive });
        for a in [Attribution::Unanalyzed, Attribution::Background, Attribution::PageLoad, Attribution::Unattributed,
                  Attribution::Action { action_seq: 3, confidence: 0.9, basis: Basis::Sync },
                  Attribution::Ambiguous { candidates: vec![Candidate { action_seq: 3, score: 0.5 }, Candidate { action_seq: 4, score: 0.5 }] }] {
            roundtrip(Event::Exchange(exchange(a)));
        }
        for (body, completion) in [(BodyState::Unavailable { reason: "timeout".into() }, Completion::CutOffByNavigation),
                                   (BodyState::SkippedStreaming, Completion::OpenAtSessionEnd), (BodyState::NoResponse, Completion::CancelledBeforeResponse),
                                   (BodyState::TooLarge, Completion::Failed { error: "net::ERR_ABORTED".into() }), (BodyState::NotRecorded, Completion::Redirect),
                                   (BodyState::SkippedBinary, Completion::UnreadByPage), (BodyState::SkippedDownload, Completion::Finished)] {
            roundtrip(Event::Exchange(Exchange { body, completion, ..exchange(Attribution::Unanalyzed) }));
        }
    }

    #[test]
    fn wire_format_is_flat_and_tagged() {
        let r = Record { seq: 1, wall_ms: 2.0, event: Event::Exchange(exchange(Attribution::Ambiguous { candidates: vec![Candidate { action_seq: 3, score: 0.6 }] })) };
        let v: serde_json::Value = serde_json::to_value(&r).unwrap();
        assert_eq!(v["kind"], "exchange");
        assert_eq!(v["seq"], 1);
        assert_eq!(v["attribution"]["outcome"], "ambiguous");
        assert_eq!(v["attribution"]["candidates"][0]["action_seq"], 3);
        assert_eq!(v["body"]["state"], "captured");
        assert_eq!(v["completion"]["how"], "finished");
    }

    #[test]
    fn only_confident_single_action_is_assertable() {
        let sure = Attribution::Action { action_seq: 3, confidence: 0.9, basis: Basis::Sync };
        assert_eq!(sure.assertable_action(), Some(3));
        assert!(!sure.needs_review());

        let weak = Attribution::Action { action_seq: 3, confidence: 0.5, basis: Basis::Window };
        assert_eq!(weak.assertable_action(), None);
        assert!(weak.needs_review());

        // Even a dominant candidate is not assertable: ambiguity is never resolved by picking the top score.
        let ambiguous = Attribution::Ambiguous { candidates: vec![Candidate { action_seq: 3, score: 0.99 }, Candidate { action_seq: 4, score: 0.01 }] };
        assert_eq!(ambiguous.assertable_action(), None);
        assert!(ambiguous.needs_review());

        for a in [Attribution::Unanalyzed, Attribution::Background, Attribution::PageLoad, Attribution::Unattributed] {
            assert_eq!(a.assertable_action(), None);
        }
        assert!(Attribution::Unattributed.needs_review());
        assert!(!Attribution::Background.needs_review());
    }

    #[test]
    fn threshold_boundary() {
        let at = Attribution::Action { action_seq: 1, confidence: ASSERTABLE_CONFIDENCE, basis: Basis::Chain };
        assert_eq!(at.assertable_action(), Some(1));
        let below = Attribution::Action { action_seq: 1, confidence: ASSERTABLE_CONFIDENCE - 0.001, basis: Basis::Chain };
        assert_eq!(below.assertable_action(), None);
    }

    #[test]
    fn unknown_kind_is_rejected() {
        assert!(serde_json::from_str::<Record>(r#"{"seq":1,"wall_ms":1.0,"kind":"mystery"}"#).is_err());
    }
}
