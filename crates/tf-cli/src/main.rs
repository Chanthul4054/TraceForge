use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use traceforge::record::{record, RecordOptions};

const USAGE: &str = "usage: traceforge record <url> [--out <dir>] [--headless] [--duration <seconds>]\n       traceforge generate <session-dir> [--out <dir>] [--allow-recovered]   write a Playwright project from a session
       traceforge verify <project-dir> [--base <url>] [--playwright <node_modules>] [--timeout <seconds>] [--allow-recovered]   replay the project and report
       traceforge recover <session-dir>   rebuild a session from an interrupted recording\n       traceforge discard <session-dir>   delete an interrupted recording";

struct Args {
    url: String,
    out: PathBuf,
    headless: bool,
    duration: Option<Duration>,
}

// shortcut: hand-rolled parsing; three commands with at most three options do not need a parser library.
// Switch to clap when options start to differ per command.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    if args.next().as_deref() != Some("record") {
        return Err(USAGE.into());
    }
    let default_out = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("TraceForge");
    let (mut url, mut out, mut headless, mut duration) = (None, default_out, false, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--headless" => headless = true,
            "--out" => out = PathBuf::from(args.next().ok_or("--out needs a directory")?),
            "--duration" => duration = Some(Duration::from_secs_f64(args.next().and_then(|s| s.parse().ok()).filter(|s: &f64| s.is_finite() && *s >= 0.0).ok_or("--duration needs a number of seconds")?)),
            s if s.starts_with("--") => return Err(format!("unknown option {s}\n{USAGE}")),
            s if url.is_none() => url = Some(s.to_string()),
            s => return Err(format!("unexpected argument {s}\n{USAGE}")),
        }
    }
    let url = url.ok_or(USAGE)?;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!("the URL must start with http:// or https://, got {url}"));
    }
    Ok(Args { url, out, headless, duration })
}

/// Exit code: 0 complete, 3 written but incomplete or untrusted, 1 nothing generated, 2 bad command line.
fn generate(args: &[String]) -> ExitCode {
    let (mut dir, mut out, mut allow_recovered, mut bad) = (None, None, false, false);
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--allow-recovered" => allow_recovered = true,
            "--out" => match args.next() {
                Some(o) => out = Some(PathBuf::from(o)),
                None => bad = true,
            },
            s if s.starts_with("--") || dir.is_some() => bad = true,
            s => dir = Some(PathBuf::from(s)),
        }
    }
    let Some(dir) = dir.filter(|_| !bad) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match traceforge::generate::generate(&dir, out.as_deref(), allow_recovered) {
        Ok(w) => {
            println!("{}", traceforge::generate::summary(&w));
            match w.generation.status {
                tf_codegen::Status::Complete => ExitCode::SUCCESS,
                tf_codegen::Status::Blocked => ExitCode::FAILURE,
                _ => ExitCode::from(3),
            }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Exit code: 0 passed, 3 incomplete, 1 failed or blocked, 2 bad command line.
fn verify(args: &[String]) -> ExitCode {
    let (mut dir, mut opts, mut bad) = (None, tf_verify::Options::default(), false);
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--allow-recovered" => opts.allow_recovered = true,
            "--base" => match args.next() { Some(v) => opts.base = Some(v.clone()), None => bad = true },
            "--playwright" => match args.next() { Some(v) => opts.modules = Some(PathBuf::from(v)), None => bad = true },
            "--timeout" => match args.next().and_then(|v| v.parse::<f64>().ok()) {
                Some(s) if s.is_finite() && s > 0.0 => opts.timeout = Duration::from_secs_f64(s),
                _ => bad = true,
            },
            s if s.starts_with("--") || dir.is_some() => bad = true,
            s => dir = Some(PathBuf::from(s)),
        }
    }
    let Some(dir) = dir.filter(|_| !bad) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    // The browser Playwright starts must not outlive this process.
    if let Err(e) = tf_capture::browser::kill_children_on_exit() {
        eprintln!("cannot guarantee browser cleanup: {e}");
        return ExitCode::FAILURE;
    }
    let r = tf_verify::verify(&dir, &opts);
    println!("{}", traceforge::generate::replay_summary(&dir, &r));
    match r.status {
        tf_verify::Status::Passed => ExitCode::SUCCESS,
        tf_verify::Status::Incomplete => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match argv.first().map(String::as_str) {
        Some("generate") => return generate(&argv[1..]),
        Some("verify") => return verify(&argv[1..]),
        _ => {}
    }
    if let [cmd, dir] = argv.as_slice() {
        let dir = std::path::Path::new(dir);
        let done = match cmd.as_str() {
            "recover" => Some(traceforge::session::recover(dir).map(|p| format!("recovered: {}\nThis session was rebuilt without the recorder's memory of the secrets it had seen. Review it before sharing it.", p.display()))),
            "discard" => Some(traceforge::session::discard(dir).map(|()| format!("deleted the interrupted recording in {}", dir.display()))),
            _ => None,
        };
        match done {
            Some(Ok(msg)) => {
                println!("{msg}");
                return ExitCode::SUCCESS;
            }
            Some(Err(e)) => {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            None => {}
        }
    }
    let args = match parse(argv.into_iter()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    // Before anything is spawned: the browser must never outlive this process.
    if let Err(e) = tf_capture::browser::kill_children_on_exit() {
        eprintln!("cannot guarantee browser cleanup: {e}");
        return ExitCode::FAILURE;
    }
    let chrome = match tf_capture::browser::chrome_path() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let duration = args.duration;
    let result = record(RecordOptions { chrome, headless: args.headless, url: args.url.clone(), data_dir: args.out, limits: Default::default(), write_delay: Duration::ZERO }, |live| async move {
        println!("recording {} (browser pid {})", args.url, live.browser_pid);
        println!("session directory: {}", live.session_dir.display());
        println!("press Ctrl+C or close the browser to stop");
        match duration {
            Some(d) => tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = tokio::time::sleep(d) => {} },
            None => { let _ = tokio::signal::ctrl_c().await; }
        }
    })
    .await;
    match result {
        Ok(o) => {
            if o.stale_profiles_removed > 0 {
                println!("removed {} browser profile(s) left behind by an interrupted run", o.stale_profiles_removed);
            }
            for q in &o.quarantined {
                println!("quarantined (interrupted before finalisation, not usable): {}\n  traceforge recover \"{}\"   or   traceforge discard \"{}\"", q.display(), q.display(), q.display());
            }
            println!("stopped: {:?}", o.reason);
            println!("{} records, {} API exchanges, body states {:?}", o.records, o.stats.api_closed, o.stats.body_states);
            println!("{} distinct secret values replaced", o.secrets_replaced);
            if !o.replay_blockers.is_empty() {
                println!("{} API response(s) were NOT recorded; a test generated from this session cannot replay them:", o.replay_blockers.len());
                for (what, why) in o.replay_blockers.iter().take(20) {
                    println!("  {what}: {why}");
                }
            }
            if o.stats.backpressure_ms >= 1000 || o.stats.bodies_overloaded > 0 {
                println!("the recorder could not keep up: the browser was made to wait {} ms in total; {} response bodies could not be held and are not recorded", o.stats.backpressure_ms, o.stats.bodies_overloaded);
            }
            let s = &o.stats;
            println!("{} actions: locator verified before the action for {}, at the start of its press for {}, after it for {}, unresolved for {}", s.actions, s.locators_before, s.locators_at_press, s.locators_after, s.locators_unresolved);
            println!("  slowest: recorder's own event handler {:.2} ms; locator resolution {:.0} ms of the page's thread; wait in the resolver's queue {:.0} ms; input held up {:.0} ms", s.capture_ms_max.max(s.intent_ms_max), s.locator_ms_max, s.locator_queue_ms_max, s.input_delay_ms_max);
            for note in o.locator_notes.iter().take(20) {
                println!("  {note}");
            }
            if o.websockets > 0 {
                println!("{} WebSocket connection(s) were opened; WebSocket traffic is not recorded", o.websockets);
            }
            println!("session: {}", o.session_file.display());
            println!("Redaction is best effort. Named secrets and random-looking values were replaced; a secret in plain words inside an unnamed field is not detected. Review the session before sharing it.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("recording failed: {e}");
            ExitCode::FAILURE
        }
    }
}
