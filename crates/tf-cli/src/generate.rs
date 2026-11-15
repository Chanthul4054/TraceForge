//! `traceforge generate`: load a session through the store, generate, write the files.
use std::path::{Path, PathBuf};
use tf_codegen::{Generation, Options, Status, FILES, REPORT};
use tf_store::file::FileStore;
use tf_store::SessionStore;

pub struct Written {
    pub out: PathBuf,
    pub generation: Generation,
}

/// `session_dir` is one session's directory inside a store. Default output: `<session_dir>/playwright`.
pub fn generate(session_dir: &Path, out: Option<&Path>, allow_recovered: bool) -> Result<Written, String> {
    let (Some(root), Some(id)) = (session_dir.parent(), session_dir.file_name().and_then(|n| n.to_str())) else {
        return Err(format!("{} is not a session directory", session_dir.display()));
    };
    // The only way a session is read: a quarantined or damaged one is refused here.
    let session = FileStore::new(root).load(id).map_err(|e| e.to_string())?;
    let generation = tf_codegen::generate(&session, &Options { allow_recovered });

    let out = out.map(Path::to_path_buf).unwrap_or_else(|| session_dir.join("playwright"));
    let occupied = std::fs::read_dir(&out).map(|mut d| d.next().is_some()).unwrap_or(false);
    if occupied && !out.join(REPORT).exists() {
        return Err(format!("{} is not empty and was not written by TraceForge; choose another --out", out.display()));
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    // A project left by an earlier run must not outlive a generation that produced none.
    for name in FILES {
        let _ = std::fs::remove_file(out.join(name));
    }
    for f in &generation.files {
        std::fs::write(out.join(f.path), &f.text).map_err(|e| format!("{}: {e}", out.join(f.path).display()))?;
    }
    Ok(Written { out, generation })
}

/// What a person needs to see. The first line is the status; nothing here says the test passes.
pub fn summary(w: &Written) -> String {
    let r = &w.generation.report;
    let mut s = match w.generation.status {
        Status::Complete => "COMPLETE: every recorded action is a step and every API call has its recorded answer. The test has not been run.".to_string(),
        Status::Incomplete => "INCOMPLETE: a project was written, but parts of the recording are not in it. The test fails where they belong.".to_string(),
        Status::Untrusted => format!("UNTRUSTED: generated from a recovered session at your request (coverage: {}). Review the session and the fixtures for secrets before sharing them.", r.coverage),
        Status::Blocked => "BLOCKED: nothing was generated.".to_string(),
    };
    let mut list = |title: &str, items: Vec<String>| {
        if !items.is_empty() {
            s += &format!("\n{title} ({}):", items.len());
            for i in items.iter().take(20) {
                s += &format!("\n  {i}");
            }
            if items.len() > 20 {
                s += &format!("\n  ... {} more in {REPORT}", items.len() - 20);
            }
        }
    };
    let p = |p: &tf_codegen::Problem| format!("{}record {} {}: {}", p.step.map(|n| format!("step {n}, ")).unwrap_or_default(), p.seq, p.what, p.reason);
    list("why", r.blocked_reasons.clone());
    list("actions not generated", r.blocked_actions.iter().map(p).collect());
    list("interactions the recorder does not record", r.unsupported_interactions.iter().map(p).collect());
    list("responses that were not recorded", r.unavailable_response_bodies.iter().map(p).collect());
    list("API calls with no replayable answer", r.missing_fixtures.iter().map(p).collect());
    list("requests whose cause is uncertain (answered, but no step waits for them)", r.attribution_review.iter().map(p).collect());
    list("warnings", r.warnings.iter().map(p).collect());
    s += &format!("\n{} steps generated, {} fixtures", r.generated_actions.len(), r.fixtures.len());
    s += &format!("\nreport: {}", w.out.join(REPORT).display());
    if w.generation.status != Status::Blocked {
        s += &format!("\nproject: {}\n  to run it: npm install, then npx playwright test (set TF_BASE if the application is served elsewhere)", w.out.display());
    }
    s
}
