//! The storage contract as a test any backend can be put through. The file backend passes it today;
//! the SQLite backend must pass the same function on Day 5 before anything is switched over.
use crate::{Session, SessionError, SessionSink, SessionStore};
use tf_model::*;
use tf_redact::Redactor;

const SECRET: &str = "correct horse battery staple";

fn exchange(url: &str, body: &str, issued_by: Option<u64>) -> Event {
    Event::Exchange(Exchange {
        request_id: "1".into(), resource_type: "Fetch".into(), method: "POST".into(), url: url.into(), req_headers: Headers::new(), req_body: Some(body.into()),
        status: Some(200), res_headers: Headers::new(), mime: "application/json".into(), res_body: Some("{}".into()), body: BodyState::Captured,
        completion: Completion::Finished, attribution: Attribution::Unanalyzed, ended_ms: Some(1010.0), issued_by,
    })
}

/// A short recording: a click, a comment holding a secret nothing names yet, then the login that names it.
fn record(sink: &mut impl SessionSink, red: &mut Redactor) {
    let click = Event::Action(Action { id: 1, action: ActionKind::Click, locators: vec![], value: None, secret: false, field_name: String::new(), url: "http://a.test/".into(), top_frame: true, ..Default::default() });
    let events = [
        (0.0, Event::Navigation { url: "http://a.test/".into() }),
        (1000.0, click),
        (1001.0, exchange("http://a.test/api/note", &format!("{{\"comment\":\"{SECRET}\"}}"), Some(1))),
        (1400.0, exchange("http://a.test/api/login", &format!("{{\"password\":\"{SECRET}\"}}"), None)),
    ];
    for (i, (wall_ms, mut event)) in events.into_iter().enumerate() {
        red.event(&mut event);
        sink.append(&red.seal(&Record { seq: i as u64 + 1, wall_ms, event })).unwrap();
    }
}
fn text(s: &Session) -> String {
    serde_json::to_string(&s.records).unwrap()
}

/// Panics with a message if `store` breaks the contract. `store` must be empty.
pub fn check<S: SessionStore>(store: &S) {
    // A session being written is quarantined: listed as such, and refused to readers.
    let mut red = Redactor::new();
    let mut sink = store.create("a").unwrap();
    record(&mut sink, &mut red);
    assert!(matches!(store.load("a"), Err(SessionError::Quarantined(_))), "an unfinalised session must not load");
    assert_eq!(store.quarantined(), vec!["a".to_string()]);

    // Finalised: records come back in order, attributed, and without the secret that was named late.
    sink.finalize(&mut red).unwrap();
    let a = store.load("a").unwrap();
    assert_eq!((a.id.as_str(), a.records.len()), ("a", 4));
    assert_eq!(a.records.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    assert!(matches!(&a.records[2].event, Event::Exchange(e) if e.attribution.assertable_action() == Some(2)), "finalisation attributes");
    assert!(!text(&a).contains(SECRET), "finalisation scrubs a secret stored before it was named");
    assert!(!a.is_recovered() && store.quarantined().is_empty());
    assert!(matches!(store.recover("a"), Err(SessionError::NotQuarantined(_))) && matches!(store.discard("a"), Err(SessionError::NotQuarantined(_))), "a finished session is left alone");
    assert_eq!(store.load("a").unwrap(), a, "and is unchanged by the refused calls");

    // While recording, a late-named secret is scrubbed from what is already stored.
    let mut red = Redactor::new();
    let mut sink = store.create("b").unwrap();
    record(&mut sink, &mut red);
    assert!(sink.rescrub_if_due(&mut red), "a secret was just named: the stored records must be scrubbed");
    drop((sink, red)); // the recorder dies here

    // Interrupted, then recovered: usable, flagged, ended as interrupted, clean.
    assert!(matches!(store.load("b"), Err(SessionError::Quarantined(_))));
    store.recover("b").unwrap();
    let b = store.load("b").unwrap();
    assert!(b.is_recovered() && b.end_reason() == Some(EndReason::Interrupted) && b.records.len() == 6);
    assert!(!text(&b).contains(SECRET));

    // Interrupted, then discarded: gone.
    let mut red = Redactor::new();
    let mut sink = store.create("c").unwrap();
    record(&mut sink, &mut red);
    drop(sink);
    store.discard("c").unwrap();
    assert!(matches!(store.load("c"), Err(SessionError::NotASession(_))));
    assert!(store.quarantined().is_empty());

    // An id is a name, never a path.
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", "c:x"] {
        assert!(matches!(store.create(bad), Err(SessionError::BadId(_))), "{bad:?} must be refused");
        assert!(matches!(store.load(bad), Err(SessionError::BadId(_))), "{bad:?} must be refused");
    }
    assert!(matches!(store.load("nope"), Err(SessionError::NotASession(_))));
}
