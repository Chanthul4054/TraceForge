//! Integration tests against a real Google Chrome. Evidence for DESIGN.md D3, D16 and criterion A24.
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tf_capture::browser::{chrome_path, kill_children_on_exit, Browser};
use tf_capture::profile::cleanup_stale;

fn root(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join("tf-browser-tests").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Send one CDP command over the pipe and return the raw reply (first NUL-terminated message), with a timeout.
fn call(b: &mut Browser, msg: &str, timeout: Duration) -> Option<String> {
    let mut w = b.to_browser.as_ref().unwrap().try_clone().unwrap();
    let mut r = b.from_browser.as_ref().unwrap().try_clone().unwrap();
    w.write_all(msg.as_bytes()).unwrap();
    w.write_all(&[0]).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut acc, mut buf) = (Vec::new(), [0u8; 4096]);
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 { break; }
            acc.extend_from_slice(&buf[..n]);
            if let Some(p) = acc.iter().position(|&c| c == 0) {
                let _ = tx.send(String::from_utf8_lossy(&acc[..p]).into_owned());
                return;
            }
        }
    });
    rx.recv_timeout(timeout).ok()
}

fn pid_alive(pid: u32) -> bool {
    let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
}

#[test]
fn launches_over_pipe_closes_cleanly_and_deletes_profile() {
    let root = root("launch");
    let start = Instant::now();
    let mut b = Browser::launch(&chrome_path().unwrap(), true, &root).unwrap();
    let reply = call(&mut b, r#"{"id":1,"method":"Browser.getVersion"}"#, Duration::from_secs(15)).expect("no CDP reply over the pipe");
    println!("first CDP reply after {} ms: {}", start.elapsed().as_millis(), &reply[..reply.len().min(120)]);
    assert!(reply.contains("\"product\":\"Chrome/"), "{reply}");

    let profile = b.profile_dir().to_path_buf();
    assert!(profile.join("traceforge.lock").exists());
    let pid = b.pid();
    call(&mut b, r#"{"id":2,"method":"Browser.close"}"#, Duration::from_secs(5));
    assert!(b.wait_or_kill(Duration::from_secs(10)), "browser had to be killed after Browser.close");
    drop(b);
    assert!(!pid_alive(pid));
    assert!(!profile.exists(), "profile must be deleted when the browser is dropped");
}

#[test]
fn dropping_a_running_browser_kills_it_and_deletes_profile() {
    let root = root("drop");
    let mut b = Browser::launch(&chrome_path().unwrap(), true, &root).unwrap();
    call(&mut b, r#"{"id":1,"method":"Browser.getVersion"}"#, Duration::from_secs(15)).expect("no CDP reply");
    let (pid, profile) = (b.pid(), b.profile_dir().to_path_buf());
    drop(b);
    assert!(!pid_alive(pid));
    assert!(!profile.exists());
}

/// Child half of the crash-recovery test: behaves like a recorder, then waits to be killed.
#[test]
#[ignore = "helper process for recorder_killed_then_next_start_removes_its_profile"]
fn recorder_child() {
    let Ok(root) = std::env::var("TF_TEST_PROFILES") else { return };
    kill_children_on_exit().unwrap();
    let mut b = Browser::launch(&chrome_path().unwrap(), true, &PathBuf::from(root)).unwrap();
    call(&mut b, r#"{"id":1,"method":"Browser.getVersion"}"#, Duration::from_secs(15)).expect("no CDP reply");
    println!("READY {} {}", b.pid(), b.profile_dir().display());
    std::io::stdout().flush().unwrap();
    std::thread::sleep(Duration::from_secs(120));
}

/// A24: the recorder is killed outright; the next start must remove the profile it left behind,
/// and must not touch the profile of a recorder that is still running.
#[test]
fn recorder_killed_then_next_start_removes_its_profile() {
    let root = root("crash");
    let mut live = Browser::launch(&chrome_path().unwrap(), true, &root).unwrap();
    call(&mut live, r#"{"id":1,"method":"Browser.getVersion"}"#, Duration::from_secs(15)).expect("no CDP reply");

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["recorder_child", "--exact", "--ignored", "--nocapture"])
        .env("TF_TEST_PROFILES", &root)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let ready = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok).find(|l| l.contains("READY ")).expect("child never became ready");
    let mut parts = ready[ready.find("READY ").unwrap() + 6..].splitn(2, ' ');
    let chrome_pid: u32 = parts.next().unwrap().parse().unwrap();
    let dead_profile = PathBuf::from(parts.next().unwrap().trim());
    assert!(dead_profile.exists() && pid_alive(chrome_pid));

    // While its owner is alive the profile is locked and must survive a cleanup.
    assert!(cleanup_stale(&root).is_empty(), "cleanup removed a profile whose recorder is running");

    child.kill().unwrap(); // TerminateProcess: no destructors run in the child
    child.wait().unwrap();
    let start = Instant::now();
    while pid_alive(chrome_pid) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!pid_alive(chrome_pid), "job object did not kill the orphaned browser");
    assert!(dead_profile.exists(), "precondition: the killed recorder left its profile on disk");

    let removed = cleanup_stale(&root);
    println!("orphan browser gone after {} ms; cleanup removed {:?}", start.elapsed().as_millis(), removed);
    assert_eq!(removed, vec![dead_profile.clone()]);
    assert!(!dead_profile.exists());
    assert!(live.profile_dir().exists(), "the running recorder's profile must be untouched");
}

/// The recorder's throwaway profile has no password manager (after a sign-in, Chrome's offer to save the
/// password, or its warning about a breached one, takes every input away from the page being recorded).
/// The setting is a file inside that profile and nowhere else, Chrome accepts it and keeps it, and nothing
/// that protects the user is switched off with it.
#[test]
fn the_throwaway_profile_has_no_password_manager_and_nothing_else_is_changed() {
    let root = root("prefs");
    let mut b = Browser::launch(&chrome_path().unwrap(), true, &root).unwrap();
    let profile = b.profile_dir().to_path_buf();
    assert!(profile.starts_with(&root), "the profile is the recorder's own directory: {}", profile.display());
    let prefs = profile.join("Default").join("Preferences");
    let written: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&prefs).unwrap()).unwrap();
    assert_eq!(written, serde_json::json!({"credentials_enable_service": false, "profile": {"password_manager_enabled": false, "password_manager_leak_detection": false}}), "exactly these three settings");

    call(&mut b, r#"{"id":1,"method":"Browser.getVersion"}"#, Duration::from_secs(15)).expect("no CDP reply over the pipe");
    // Its command line names that directory as its profile: the user's own Chrome profile is not involved.
    let cmd = Command::new("powershell").args(["-NoProfile", "-Command", &format!("(Get-CimInstance Win32_Process -Filter 'ProcessId={}').CommandLine", b.pid())]).output().unwrap();
    let cmd = String::from_utf8_lossy(&cmd.stdout).into_owned();
    assert!(cmd.contains(&format!("--user-data-dir={}", profile.display())), "{cmd}");
    // A clean exit makes Chrome write its settings back: it kept ours and did not turn off its protections.
    call(&mut b, r#"{"id":2,"method":"Browser.close"}"#, Duration::from_secs(5));
    assert!(b.wait_or_kill(Duration::from_secs(10)));
    let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&prefs).unwrap()).unwrap();
    assert_eq!((&kept["credentials_enable_service"], &kept["profile"]["password_manager_enabled"], &kept["profile"]["password_manager_leak_detection"]), (&serde_json::json!(false), &serde_json::json!(false), &serde_json::json!(false)), "Chrome kept the settings");
    assert_ne!(kept["safebrowsing"]["enabled"], serde_json::json!(false), "Safe Browsing is not switched off");
    for flag in ["--disable-web-security", "--no-sandbox", "--ignore-certificate-errors", "--allow-running-insecure-content", "--disable-site-isolation"] {
        assert!(!cmd.contains(flag), "{flag} must not be passed: {cmd}");
    }
    drop(b);
    assert!(!profile.exists());
}
