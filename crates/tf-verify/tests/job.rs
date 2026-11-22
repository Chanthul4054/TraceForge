//! The replay's job object (docs/WINDOWS-JOB-OBJECT.md), tested on real processes: what is in the job, what cannot
//! leave it, what ending it ends, and what it must not end. Every test takes one lock: they count this process's
//! handles, and nothing else may open or close them meanwhile.
use std::ffi::c_void;
use std::io::{BufRead, BufReader};
use std::sync::mpsc::{channel, Receiver};
use std::mem::{size_of, zeroed};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tf_verify::job::{self, Job, STOPPED_EXIT_CODE};
use windows_sys::Win32::Foundation::{DuplicateHandle, GetHandleInformation, FILETIME, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::JobObjects::{JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess, GetProcessHandleCount, GetProcessTimes, InitializeProcThreadAttributeList, OpenProcess,
    SuspendThread, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, STARTUPINFOEXW,
};

static LOCK: Mutex<()> = Mutex::new(());
fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

// Job object access rights (winnt.h).
const JOB_OBJECT_QUERY: u32 = 0x4;
const JOB_OBJECT_TERMINATE: u32 = 0x8;

fn raw(h: &impl AsRawHandle) -> HANDLE {
    h.as_raw_handle() as HANDLE
}

/// A process this test started or opened by id while it was known to be running (so the id was its own). It is
/// terminated on drop: a failing test leaves nothing behind.
struct Proc(OwnedHandle, u32);
impl Proc {
    fn open(pid: u32) -> Proc {
        // SAFETY: opens a process by id; the result is checked before it is owned.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid) };
        assert!(!h.is_null(), "process {pid} could not be opened: {}", std::io::Error::last_os_error());
        // SAFETY: a real handle just returned, owned by nothing else.
        Proc(unsafe { OwnedHandle::from_raw_handle(h as RawHandle) }, pid)
    }
    fn exited_within(&self, ms: u32) -> bool {
        // SAFETY: the handle is open with SYNCHRONIZE.
        unsafe { WaitForSingleObject(raw(&self.0), ms) == WAIT_OBJECT_0 }
    }
    fn exit_code(&self) -> u32 {
        let mut c = 0;
        // SAFETY: the handle is open with PROCESS_QUERY_LIMITED_INFORMATION; `c` outlives the call.
        assert!(unsafe { GetExitCodeProcess(raw(&self.0), &mut c) } != 0);
        c
    }
    fn created(&self) -> u64 {
        created(&self.0)
    }
}
impl AsRawHandle for Proc {
    fn as_raw_handle(&self) -> RawHandle {
        self.0.as_raw_handle()
    }
}
impl Drop for Proc {
    fn drop(&mut self) {
        // SAFETY: the handle is open with PROCESS_TERMINATE; terminating an exited process does nothing.
        unsafe { TerminateProcess(raw(&self.0), 1) };
    }
}
/// The same for a `Child` this test started.
struct Kid(Child);
impl Drop for Kid {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn created(h: &impl AsRawHandle) -> u64 {
    // SAFETY: all-zero FILETIMEs are valid outputs; the handle is open with query rights.
    let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = unsafe { (zeroed(), zeroed(), zeroed(), zeroed()) };
    assert!(unsafe { GetProcessTimes(raw(h), &mut c, &mut e, &mut k, &mut u) } != 0);
    (c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64
}

/// This process's open handles.
fn handles() -> u32 {
    let mut n = 0;
    // SAFETY: the current-process pseudo-handle; `n` outlives the call.
    assert!(unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) } != 0);
    n
}

/// (pid, parent pid, exe name) of every process, from one snapshot.
fn snapshot() -> Vec<(u32, u32, String)> {
    // SAFETY: a process snapshot; checked before it is owned; `e` has its size set for both calls.
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        assert!(s != INVALID_HANDLE_VALUE);
        let s = OwnedHandle::from_raw_handle(s as RawHandle);
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut out = vec![];
        let mut more = Process32FirstW(raw(&s), &mut e);
        while more != 0 {
            let name = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]);
            out.push((e.th32ProcessID, e.th32ParentProcessID, name));
            more = Process32NextW(raw(&s), &mut e);
        }
        out
    }
}
fn parent_of(pid: u32) -> u32 {
    snapshot().into_iter().find(|p| p.0 == pid).map(|p| p.1).unwrap_or_else(|| panic!("process {pid} is not running"))
}

/// Processes that name a member of `job` as their parent, were created after it (so the name is not left over from
/// an earlier holder of the id), and are not in the job: anything that got out.
fn escaped(job: &Job) -> Vec<(u32, u32, String)> {
    let members = job.process_ids().unwrap();
    let born = |pid: u32| -> Option<u64> {
        // SAFETY: as in `Proc::open`, but a process that is gone is skipped instead of failing the test.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() { return None; }
        let h = unsafe { OwnedHandle::from_raw_handle(h as RawHandle) };
        Some(created(&h))
    };
    snapshot().into_iter().filter(|(pid, parent, _)| members.contains(parent) && !members.contains(pid) && matches!((born(*pid), born(*parent)), (Some(c), Some(p)) if c >= p)).collect()
}

fn node_script(name: &str, js: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("tf-job-{}-{name}.js", std::process::id()));
    std::fs::write(&p, js).unwrap();
    p
}
/// `node tree.js 1 <levels> <exit_after_ms>`: level 1 starts level 2, which starts level 3... Each prints
/// `pid <pid> level <n>`. With `exit_after_ms` 0 all stay; otherwise the last level exits after that long and each
/// level exits when its child has.
fn tree(levels: u32, exit_after_ms: u32) -> Command {
    let js = node_script("tree", "const { spawn } = require('child_process');\n\
        const [level, last, exitAfter] = process.argv.slice(2).map(Number);\n\
        console.log(`pid ${process.pid} level ${level}`);\n\
        setInterval(() => {}, 1000);\n\
        if (level < last) spawn(process.execPath, [__filename, level + 1, last, exitAfter], { stdio: ['ignore', 'inherit', 'ignore'] }).on('exit', () => { if (exitAfter) process.exit(0); });\n\
        else if (exitAfter) setTimeout(() => process.exit(0), exitAfter);\n");
    let mut c = Command::new("node");
    c.arg(js).args(["1", &levels.to_string(), &exit_after_ms.to_string()]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    c
}
/// A process's output, line by line, read on a thread of its own so that waiting for it is bounded.
fn reader(out: ChildStdout) -> Receiver<String> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(l).is_err() { break; }
        }
    });
    rx
}
/// What follows `marker` in the next `n` lines holding it, waiting at most 30 s for them. (A marker can follow other
/// text: the test harness writes `test helper_process ... ` before the helper's first line, on the same line.)
fn lines(out: &Receiver<String>, marker: &str, n: usize) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut got = vec![];
    while got.len() < n {
        let l = out.recv_timeout(deadline.saturating_duration_since(Instant::now())).unwrap_or_else(|e| panic!("waiting for {marker:?} after {got:?}: {e}"));
        if let Some(i) = l.find(marker) {
            got.push(l[i + marker.len()..].trim().to_string());
        }
    }
    got
}
fn pids_of(tree_lines: &[String]) -> Vec<u32> {
    tree_lines.iter().map(|l| l.split(' ').next().unwrap().parse().unwrap()).collect()
}

/// This test binary, run as a helper process in `mode` (see `helper_process`).
fn helper(mode: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "helper_process", "--nocapture", "--test-threads=1"]).env("TF_JOB_HELPER", mode).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    c
}
fn ping() -> Command {
    let mut c = Command::new(Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join("PING.EXE"));
    c.args(["-n", "600", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// Not a test on its own: the processes some tests need, started by them with `TF_JOB_HELPER` set.
#[test]
fn helper_process() {
    let Ok(mode) = std::env::var("TF_JOB_HELPER") else { return };
    match mode.as_str() {
        // Ask for a process outside every job, then start one normally; report both, then wait to be ended.
        "breakaway" => {
            match ping().creation_flags(CREATE_BREAKAWAY_FROM_JOB).spawn() {
                Ok(c) => println!("breakaway started {}", c.id()),
                Err(e) => println!("breakaway refused {}", e.raw_os_error().unwrap_or(-1)),
            }
            println!("child {}", ping().spawn().unwrap().id());
        }
        // As `traceforge verify` is: in a kill-on-close job of its own (the CLI's outer job), holding a replay job
        // with a three-level tree in it, and a runner created suspended but not yet put in any replay job.
        "holder" => {
            tf_capture::browser::kill_children_on_exit().unwrap();
            let job = Job::new().unwrap();
            let mut t = job::start_in(&job, &mut tree(3, 0)).unwrap();
            let out = reader(t.stdout.take().unwrap());
            let tree = pids_of(&lines(&out, "pid ", 3));
            let marker = std::env::var("TF_JOB_MARKER").unwrap();
            let waiting = job::spawn_suspended(Command::new("node").args(["-e", "require('fs').writeFileSync(process.argv[1], 'ran')", &marker])).unwrap();
            println!("pids {} {} {} suspended {}", tree[0], tree[1], tree[2], waiting.id());
            std::mem::forget((job, t, waiting));
        }
        other => panic!("unknown helper mode {other}"),
    }
    std::thread::sleep(Duration::from_secs(600));
}

#[test]
fn the_job_is_kill_on_close_with_no_breakaway_and_its_handle_is_not_inherited() {
    let _g = lock();
    let job = Job::new().unwrap();
    let flags = job.limit_flags().unwrap();
    assert_eq!(flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, "kill on close: {flags:#x}");
    assert_eq!(flags & (JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK), 0, "no breakaway of either kind: {flags:#x}");
    assert_eq!(flags, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, "no other limit");
    let mut info = 0;
    // SAFETY: the job handle is open; `info` outlives the call.
    assert!(unsafe { GetHandleInformation(raw(&job), &mut info) } != 0);
    assert_eq!(info & HANDLE_FLAG_INHERIT, 0, "a child that inherited the handle would keep the job open, and could end it");
    assert_eq!((job.active_processes().unwrap(), job.process_ids().unwrap()), (0, vec![]));
}

/// Test D. Every process of a three-level node tree is in the job: node's own library (libuv) puts each child in
/// a job of its own that allows silent breakaway, nested in the replay's job; a grandchild must stay in the
/// replay's job all the same. Ending the job ends all three.
#[test]
fn every_level_of_a_process_tree_is_in_the_job_and_ends_with_it() {
    let _g = lock();
    let job = Job::new().unwrap();
    let mut runner = Kid(job::start_in(&job, &mut tree(3, 0)).unwrap());
    let out = reader(runner.0.stdout.take().unwrap());
    let pids = pids_of(&lines(&out, "pid ", 3));
    let procs: Vec<Proc> = pids.iter().map(|&p| Proc::open(p)).collect();
    assert_eq!(pids[0], runner.0.id());
    assert_eq!((parent_of(pids[1]), parent_of(pids[2])), (pids[0], pids[1]), "a tree: runner, its child, its grandchild");
    for p in &procs {
        assert!(job.contains(p).unwrap(), "process {} (level {}) is in the job", p.1, procs.iter().position(|q| q.1 == p.1).unwrap() + 1);
    }
    let mut members = job.process_ids().unwrap();
    members.sort();
    let mut want = pids.clone();
    want.sort();
    assert_eq!(members, want, "the job holds exactly the tree");
    assert_eq!(job.active_processes().unwrap(), 3);
    assert!(escaped(&job).is_empty(), "{:?}", escaped(&job));
    let took = job.stop(Duration::from_secs(10)).unwrap();
    println!("three-level tree: ids {pids:?} all in the job; ended in {} ms", took.as_millis());
    for p in &procs {
        assert!(p.exited_within(0), "process {} still running after the job was ended", p.1);
        assert_eq!(p.exit_code(), STOPPED_EXIT_CODE, "process {} was ended by the job", p.1);
    }
    assert_eq!((job.active_processes().unwrap(), job.process_ids().unwrap()), (0, vec![]));
}

/// Test D with the real thing: the browser Playwright starts, and every process the browser starts (GPU, network,
/// renderers, crash handler, whatever this Chrome version has), are in the job; none got out; ending the job ends them.
#[test]
fn the_browser_and_all_its_processes_are_in_the_job_and_end_with_it() {
    let _g = lock();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pw = here.join("../../spikes/replay/node_modules/playwright-core");
    let chrome = std::env::var("TF_CHROME").unwrap_or_else(|_| r"C:\Program Files\Google\Chrome\Application\chrome.exe".into());
    let js = node_script("browser", "const { chromium } = require(process.argv[2]);\n\
        (async () => { const b = await chromium.launch({ executablePath: process.argv[3], headless: true });\n\
          const p = await b.newPage(); await p.goto('data:text/html,<p>contained</p>');\n\
          console.log('launched'); setInterval(() => {}, 1000); })().catch(e => { console.log(`launch failed ${e.message}`); process.exit(1); });\n");
    let job = Job::new().unwrap();
    let mut c = Command::new("node");
    c.arg(js).arg(pw).arg(chrome).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut runner = Kid(job::start_in(&job, &mut c).unwrap());
    let out = reader(runner.0.stdout.take().unwrap());
    let said = lines(&out, "launch", 1).remove(0);
    assert_eq!(said, "ed", "the browser was launched and a page loaded: launch{said}");
    std::thread::sleep(Duration::from_millis(1000)); // the browser starts its helper processes after the page loads
    let members = job.process_ids().unwrap();
    let names = snapshot();
    let name = |pid: u32| names.iter().find(|p| p.0 == pid).map_or("?".into(), |p| p.2.clone());
    // The browser: the chrome.exe Playwright started, that is the member whose parent is the runner.
    let browser = *members.iter().find(|&&p| name(p).eq_ignore_ascii_case("chrome.exe") && parent_of(p) == runner.0.id()).expect("a chrome.exe started by the runner is in the job");
    let chromes = members.iter().filter(|&&p| name(p).eq_ignore_ascii_case("chrome.exe")).count();
    println!("browser {browser}; the job holds {} processes: {:?}", members.len(), members.iter().map(|&p| format!("{p} {}", name(p))).collect::<Vec<_>>());
    assert!(members.contains(&runner.0.id()) && members.contains(&browser), "runner and browser are in the job");
    assert!(chromes >= 4, "the browser's own processes are in the job: {chromes} chrome.exe");
    let escapees = escaped(&job);
    assert!(escapees.is_empty(), "started by a process of the job, created after it, not in the job: {escapees:?}");
    let procs: Vec<Proc> = members.iter().map(|&p| Proc::open(p)).collect();
    job.stop(Duration::from_secs(10)).unwrap();
    for p in &procs {
        assert!(p.exited_within(0), "process {} ({}) still running after the job was ended", p.1, name(p.1));
    }
}

/// Test E. A process asks for a child outside every job (CREATE_BREAKAWAY_FROM_JOB). Directly in the replay's job:
/// refused. One level down, inside node's own nested job that does allow breakaway: whatever Windows does, the child
/// is still in the replay's job. In both cases ending the job ends everything.
#[test]
fn breakaway_cannot_leave_the_job() {
    let _g = lock();
    // Directly in the replay's job.
    let job = Job::new().unwrap();
    let mut h = Kid(job::start_in(&job, &mut helper("breakaway")).unwrap());
    let out = reader(h.0.stdout.take().unwrap());
    let attempt = lines(&out, "breakaway ", 1).remove(0);
    let child = Proc::open(lines(&out, "child ", 1)[0].parse().unwrap());
    println!("in the replay's job: breakaway {attempt}");
    assert_eq!(attempt, "refused 5", "CreateProcess refused with ERROR_ACCESS_DENIED");
    assert!(job.contains(&child).unwrap(), "an ordinary child is in the job");
    let helper_proc = Proc::open(h.0.id());
    job.stop(Duration::from_secs(10)).unwrap();
    assert!(helper_proc.exited_within(0) && child.exited_within(0));

    // One level down: the helper is node's child, so it is in node's own job (breakaway allowed) inside the replay's.
    let job = Job::new().unwrap();
    let js = node_script("breakaway", "require('child_process').spawn(process.argv[2], ['--exact', 'helper_process', '--nocapture', '--test-threads=1'], { stdio: ['ignore', 'inherit', 'ignore'], env: { ...process.env, TF_JOB_HELPER: 'breakaway' } });\nsetInterval(() => {}, 1000);\n");
    let mut c = Command::new("node");
    c.arg(js).arg(std::env::current_exe().unwrap()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut runner = Kid(job::start_in(&job, &mut c).unwrap());
    let out = reader(runner.0.stdout.take().unwrap());
    let attempt = lines(&out, "breakaway ", 1).remove(0);
    let child = Proc::open(lines(&out, "child ", 1)[0].parse().unwrap());
    let mut held = vec![child];
    if let Some(pid) = attempt.strip_prefix("started ") {
        let broke = Proc::open(pid.parse().unwrap());
        println!("inside node's nested job: the breakaway child {} started; in the replay's job: {}", broke.1, job.contains(&broke).unwrap());
        assert!(job.contains(&broke).unwrap(), "it left node's job, not the replay's");
        held.push(broke);
    } else {
        println!("inside node's nested job: breakaway {attempt}");
    }
    assert!(job.contains(&held[0]).unwrap(), "the ordinary child of a process in node's nested job is in the replay's job");
    assert!(escaped(&job).is_empty(), "{:?}", escaped(&job));
    let all: Vec<Proc> = job.process_ids().unwrap().into_iter().map(Proc::open).collect();
    job.stop(Duration::from_secs(10)).unwrap();
    for p in all.iter().chain(&held) {
        assert!(p.exited_within(0), "process {} still running after the job was ended", p.1);
    }
}

/// A process created with `parent` as its parent (PROC_THREAD_ATTRIBUTE_PARENT_PROCESS), outside every job of
/// this test. Windows records `parent`'s id as its parent id.
fn spawn_with_parent(parent: &impl AsRawHandle, exe: &Path, args: &str) -> Proc {
    // SAFETY: the attribute list is sized by the first call, initialised in a buffer of that size (usize-aligned),
    // holds one attribute pointing at `ph`, which outlives CreateProcessW, and is deleted after it. Every handle
    // CreateProcessW returns is checked and owned or closed.
    unsafe {
        let mut size = 0usize;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
        let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        assert!(InitializeProcThreadAttributeList(list, 1, 0, &mut size) != 0);
        let ph: HANDLE = raw(parent);
        assert!(UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize, &ph as *const HANDLE as *const c_void, size_of::<HANDLE>(), null_mut(), null()) != 0);
        let mut si: STARTUPINFOEXW = zeroed();
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = list;
        let mut pi: PROCESS_INFORMATION = zeroed();
        let app: Vec<u16> = exe.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        let mut line: Vec<u16> = format!("\"{}\" {args}", exe.display()).encode_utf16().chain([0]).collect();
        let ok = CreateProcessW(app.as_ptr(), line.as_mut_ptr(), null(), null(), 0, EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW, null(), null(), &si.StartupInfo, &mut pi);
        let err = std::io::Error::last_os_error();
        DeleteProcThreadAttributeList(list);
        assert!(ok != 0, "CreateProcessW with an explicit parent: {err}");
        drop(OwnedHandle::from_raw_handle(pi.hThread as RawHandle));
        Proc(OwnedHandle::from_raw_handle(pi.hProcess as RawHandle), pi.dwProcessId)
    }
}

/// Test F. An unrelated process that names a replay process as its parent (its parent id IS the replay process's id,
/// and it was created after it, so no id or creation-time check could tell it from a real child) is not in the job,
/// and survives the job being ended. The same setup with `taskkill /T`, the old way, ends it.
///
/// Windows puts a process created with an explicit parent in that parent's jobs. So the unrelated process is created
/// while the replay process is still suspended and not yet in its replay job: it then belongs only to this test's
/// own jobs. That is the state the stale-id case leaves (outside the replay's job, naming a replay process as parent).
#[test]
fn a_process_naming_a_replay_process_as_parent_is_not_in_the_job_and_survives_its_end() {
    let _g = lock();
    let ping_exe = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join("PING.EXE");
    let job = Job::new().unwrap();
    let mut replay = Kid(job::spawn_suspended(&mut ping()).unwrap());
    let unrelated = spawn_with_parent(&replay.0, &ping_exe, "-n 600 127.0.0.1");
    job::contain(&job, &mut replay.0).unwrap();
    let replay_proc = Proc::open(replay.0.id());
    assert_eq!(parent_of(unrelated.1), replay.0.id(), "the unrelated process names the replay process as its parent");
    assert!(unrelated.created() > replay_proc.created(), "and was created after it");
    assert!(job.contains(&replay_proc).unwrap(), "the replay process is in the job");
    assert!(!job.contains(&unrelated).unwrap(), "the unrelated process is not");
    assert_eq!(job.process_ids().unwrap(), vec![replay.0.id()]);
    job.stop(Duration::from_secs(10)).unwrap();
    assert!(replay_proc.exited_within(0), "the replay process was ended");
    assert_eq!(replay_proc.exit_code(), STOPPED_EXIT_CODE);
    assert!(!unrelated.exited_within(1000), "the unrelated process survived the job being ended");
    drop(job); // kill-on-close
    assert!(!unrelated.exited_within(500), "and the job being closed");
    println!("job: replay process {} ended; unrelated process {} (parent id {}) still running", replay_proc.1, unrelated.1, replay.0.id());
    drop(unrelated); // ended by this test, now that the assertion is made

    // Control: the same pair, ended by following parent ids. Only if nothing else names the dummy as its parent.
    let mut dummy = Kid(ping().spawn().unwrap());
    let victim = spawn_with_parent(&dummy.0, &ping_exe, "-n 600 127.0.0.1");
    let others: Vec<_> = snapshot().into_iter().filter(|p| p.1 == dummy.0.id() && p.0 != victim.1).collect();
    assert!(others.is_empty(), "another process names id {} as its parent; taskkill /T is not run: {others:?}", dummy.0.id());
    let out = Command::new("taskkill").args(["/PID", &dummy.0.id().to_string(), "/T", "/F"]).output().unwrap();
    let _ = dummy.0.wait();
    let killed = victim.exited_within(5000);
    println!("control, taskkill /T on {}: {}; the process naming it as parent was {}", dummy.0.id(), String::from_utf8_lossy(&out.stdout).trim().replace("\r\n", " | "), if killed { "ENDED" } else { "not ended" });
    assert!(killed, "taskkill /T follows the parent id to a process that is not the dummy's own");
}

/// Test G. The runner cannot be put in the job (here: a job handle without the right to assign). It never runs (it
/// would write a file at once), it is terminated, the error says so, and no handle is left open.
#[test]
fn a_runner_that_cannot_be_put_in_the_job_never_runs() {
    let _g = lock();
    let job = Job::new().unwrap();
    let restricted = || {
        let mut h: HANDLE = null_mut();
        // SAFETY: duplicates our own open job handle into this process with fewer rights; checked before owned.
        assert!(unsafe { DuplicateHandle(GetCurrentProcess(), raw(&job), GetCurrentProcess(), &mut h, JOB_OBJECT_QUERY | JOB_OBJECT_TERMINATE, 0, 0) } != 0);
        // SAFETY: a new, open job handle owned by nothing else.
        unsafe { Job::from_raw_handle(h as RawHandle) }
    };
    let marker = std::env::temp_dir().join(format!("tf-job-{}-never-ran", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let writer = || {
        let mut c = Command::new("node");
        c.args(["-e", "require('fs').writeFileSync(process.argv[1], 'ran')"]).arg(&marker).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c
    };
    let before = handles();
    for i in 0..20 {
        let j = restricted();
        let e = job::start_in(&j, &mut writer()).unwrap_err();
        if i == 0 {
            println!("assignment refused: {e}");
        }
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{e}");
        assert!(e.to_string().starts_with("AssignProcessToJobObject failed") && e.to_string().ends_with("the process was never resumed and has been terminated"), "{e}");
    }
    let after = handles();
    std::thread::sleep(Duration::from_millis(1000));
    assert!(!marker.exists(), "a runner that was never put in its job ran");
    assert_eq!(job.active_processes().unwrap(), 0);
    let left: Vec<_> = snapshot().into_iter().filter(|p| p.1 == std::process::id() && p.2.eq_ignore_ascii_case("node.exe")).collect();
    assert!(left.is_empty(), "a refused runner is still there: {left:?}");
    println!("20 refused runners: handles of this process {before} -> {after}");
    assert!(after <= before + 2, "a handle is left per refused runner: {before} -> {after}");

    // In the job, but its thread does not resume (suspended twice): ended with the job, never ran.
    let mut c = job::spawn_suspended(&mut writer()).unwrap();
    let t = job::first_thread(&c).unwrap();
    // SAFETY: an open thread handle with THREAD_SUSPEND_RESUME.
    assert_eq!(unsafe { SuspendThread(raw(&t)) }, 1, "it was suspended once, at creation");
    let e = job::contain(&job, &mut c).unwrap_err();
    println!("resume refused: {e}");
    assert!(e.to_string().contains("suspended 2 times") && e.to_string().ends_with("terminated with its job"), "{e}");
    assert_eq!(c.try_wait().unwrap().and_then(|s| s.code()), Some(STOPPED_EXIT_CODE as i32), "ended by the job");
    std::thread::sleep(Duration::from_millis(1000));
    assert!(!marker.exists(), "a runner that was never resumed ran");
    assert_eq!(job.active_processes().unwrap(), 0);
}

/// Test H. Started and ended over and over, both ways: every process gone each time, and this process's handle
/// count where it was.
#[test]
fn repeated_replays_leave_no_process_and_no_handle() {
    let _g = lock();
    const RUNS: usize = 20;
    // One of each first, so that whatever the first use of these calls allocates for good is counted before.
    for exit_after in [100, 0] {
        let job = Job::new().unwrap();
        let mut t = Kid(job::start_in(&job, &mut tree(2, exit_after)).unwrap());
        let _ = lines(&reader(t.0.stdout.take().unwrap()), "pid ", 2);
        if exit_after > 0 { t.0.wait().unwrap(); assert!(job.wait_empty(Duration::from_secs(10)).unwrap()); } else { job.stop(Duration::from_secs(10)).unwrap(); }
    }
    let before = handles();
    let (mut ended_alone, mut stopped, mut stop_ms) = (0, 0, vec![]);
    for i in 0..RUNS {
        let job = Job::new().unwrap();
        let exit_after = if i % 2 == 0 { 100 } else { 0 };
        let mut t = Kid(job::start_in(&job, &mut tree(2, exit_after)).unwrap());
        let pids = pids_of(&lines(&reader(t.0.stdout.take().unwrap()), "pid ", 2));
        let procs: Vec<Proc> = pids.iter().map(|&p| Proc::open(p)).collect();
        if exit_after > 0 {
            t.0.wait().unwrap();
            assert!(job.wait_empty(Duration::from_secs(10)).unwrap(), "run {i}: the tree did not finish");
            ended_alone += 1;
        } else {
            stop_ms.push(job.stop(Duration::from_secs(10)).unwrap().as_millis());
            stopped += 1;
        }
        for p in &procs {
            assert!(p.exited_within(0), "run {i}: process {} still running", p.1);
        }
        assert_eq!(job.active_processes().unwrap(), 0);
    }
    let after = handles();
    stop_ms.sort();
    println!("{RUNS} runs ({ended_alone} ended by themselves, {stopped} ended with their job, median {} ms, max {} ms): handles of this process {before} -> {after}", stop_ms[stop_ms.len() / 2], stop_ms[stop_ms.len() - 1]);
    assert!(after < before + RUNS as u32, "a handle is left per run: {before} -> {after}");
}

/// Test C at this level. The process holding a replay job is killed from outside, as `traceforge verify` can be:
/// its three-level replay tree goes, and so does a runner it had created suspended but not yet put in a replay job
/// (only the CLI's outer job holds that one). The runner never ran.
#[test]
fn when_the_process_holding_the_job_is_killed_its_replay_goes_with_it() {
    let _g = lock();
    let marker = std::env::temp_dir().join(format!("tf-job-{}-holder", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let mut h = Kid(helper("holder").env("TF_JOB_MARKER", &marker).spawn().unwrap());
    let out = reader(h.0.stdout.take().unwrap());
    let line = lines(&out, "pids ", 1).remove(0);
    let ids: Vec<u32> = line.split(' ').filter_map(|w| w.parse().ok()).collect();
    assert_eq!(ids.len(), 4, "{line}");
    let procs: Vec<Proc> = ids.iter().map(|&p| Proc::open(p)).collect();
    let t0 = Instant::now();
    h.0.kill().unwrap();
    h.0.wait().unwrap();
    for (p, what) in procs.iter().zip(["runner", "its child", "its grandchild", "the runner not yet in a replay job"]) {
        assert!(p.exited_within(5000), "{what} ({}) still running after the holder was killed", p.1);
    }
    println!("holder killed: its replay tree and its suspended runner were gone within {} ms", t0.elapsed().as_millis());
    std::thread::sleep(Duration::from_millis(500));
    assert!(!marker.exists(), "the suspended runner never ran");
}


/// Property 6, alone. The job's only handle is closed without the job being ended first: kill-on-close ends every
/// process still in it. (In test C the holder's death closes the outer job too, so it cannot tell the two apart.)
#[test]
fn closing_the_job_ends_what_is_left_in_it() {
    let _g = lock();
    let job = Job::new().unwrap();
    let mut runner = Kid(job::start_in(&job, &mut tree(3, 0)).unwrap());
    let out = reader(runner.0.stdout.take().unwrap());
    let procs: Vec<Proc> = pids_of(&lines(&out, "pid ", 3)).into_iter().map(Proc::open).collect();
    assert!(procs.iter().all(|p| job.contains(p).unwrap()), "all three levels are in the job");
    let t0 = Instant::now();
    drop(job);
    for p in &procs {
        assert!(p.exited_within(5000), "process {} still running after its job was closed", p.1);
    }
    println!("job closed without being ended: its {} processes were gone within {} ms", procs.len(), t0.elapsed().as_millis());
}
