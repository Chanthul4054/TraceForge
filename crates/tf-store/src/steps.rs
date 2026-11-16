//! What finalisation and recovery do to the stored records, apart from where the records are kept.
//! Both backends call these, so a session comes out the same whichever one held it.
use std::collections::HashMap;
use std::io;
use tf_model::*;
use tf_redact::Redactor;

/// Finalisation, pass 1: what attribution and late locator results say about each record.
pub(crate) struct Finalizer {
    attribution: HashMap<u64, Attribution>,
    /// Locator results that arrived after their action, by action id.
    resolved: HashMap<u64, (Vec<Locator>, Resolution)>,
}
impl Finalizer {
    /// Attribution needs timing and identity only, so bodies and headers are dropped as the lines are read:
    /// a long session is never held in memory with its bodies. A line that does not parse (a torn write) is skipped.
    pub fn new(lines: impl Iterator<Item = String>) -> Finalizer {
        let mut light: Vec<Record> = Vec::new();
        for line in lines {
            if let Ok(mut r) = serde_json::from_str::<Record>(&line) {
                if let Event::Exchange(e) = &mut r.event {
                    (e.req_body, e.res_body) = (None, None);
                    e.req_headers.clear();
                    e.res_headers.clear();
                }
                light.push(r);
            }
        }
        tf_analyze::attribute(&mut light);
        let resolved = light.iter().filter_map(|r| match &r.event { Event::LocatorResolved { action_id, locators, resolution } => Some((*action_id, (locators.clone(), resolution.clone()))), _ => None }).collect();
        let attribution = light.into_iter().filter_map(|r| match r.event { Event::Exchange(e) => Some((r.seq, e.attribution)), _ => None }).collect();
        Finalizer { attribution, resolved }
    }

    /// Pass 2, one stored line: attribution applied, pending actions settled, sealed again with every secret the
    /// session revealed. `None` for a torn line. An error if the result would not parse: never publish a session
    /// a reader cannot read.
    pub fn seal(&self, line: &str, redactor: &mut Redactor) -> io::Result<Option<String>> {
        let Ok(mut r) = serde_json::from_str::<Record>(line) else { return Ok(None) };
        if let Event::Exchange(e) = &mut r.event {
            if let Some(a) = self.attribution.get(&r.seq) {
                e.attribution = a.clone();
            }
        }
        // No action leaves finalisation pending: it has its result, or it says why it has none.
        if let Event::Action(a) = &mut r.event {
            if a.resolution == Resolution::Pending {
                (a.locators, a.resolution) = match self.resolved.get(&a.id) {
                    Some((l, r)) if *r != Resolution::Pending => (l.clone(), r.clone()),
                    _ => (vec![], Resolution::Unresolved { reason: "the recording ended before the target could be verified".into() }),
                };
            }
        }
        let sealed = redactor.seal(&r);
        if serde_json::from_str::<Record>(sealed.as_str()).is_err() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("record {} is not valid after the final redaction pass; session left quarantined", r.seq)));
        }
        Ok(Some(sealed.as_str().to_string()))
    }
}

/// Recovery: every record through the whole rule set again with a fresh redactor (learn, then apply), torn lines
/// dropped, then the `recovered_session` warning and, if the recording never ended, an `interrupted` end.
/// `lines` is called twice. Returns the redactor for the finalisation that follows.
pub(crate) fn rebuild<I: Iterator<Item = String>>(lines: impl Fn() -> io::Result<I>, mut put: impl FnMut(&str) -> io::Result<()>) -> io::Result<Redactor> {
    let records = || -> io::Result<_> { Ok(lines()?.filter_map(|l| serde_json::from_str::<Record>(&l).ok())) };
    let mut redactor = Redactor::new();
    for mut r in records()? {
        redactor.event(&mut r.event);
    }
    let (mut seq, mut wall_ms, mut ended) = (0, 0.0, false);
    for mut r in records()? {
        redactor.event(&mut r.event);
        (seq, wall_ms, ended) = (r.seq, r.wall_ms, matches!(r.event, Event::SessionEnded { .. }));
        put(redactor.seal(&r).as_str())?;
    }
    put(redactor.seal(&Record { seq: seq + 1, wall_ms, event: Event::Warning { code: WarningCode::RecoveredSession, detail: "rebuilt from an interrupted recording; review before sharing".into() } }).as_str())?;
    if !ended {
        put(redactor.seal(&Record { seq: seq + 2, wall_ms, event: Event::SessionEnded { reason: EndReason::Interrupted } }).as_str())?;
    }
    Ok(redactor)
}
