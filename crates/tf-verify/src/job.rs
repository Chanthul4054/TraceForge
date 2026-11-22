//! Each replay runs in a Windows job object of its own, and is stopped by ending that job
//! (docs/WINDOWS-JOB-OBJECT.md).
//!
//! The runner is put in the job before it runs a single instruction: it is created suspended, assigned, checked,
//! and only then resumed. Whatever it starts is created inside the job, and cannot leave it: the job does not allow
//! breakaway. Nothing else is in the job. So ending the job ends exactly the replay. No process is ever found
//! through parent process ids, which Windows reuses.
use std::io;
use std::mem::{offset_of, size_of, zeroed};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::ProcessSnapshotting::{
    PssCaptureSnapshot, PssFreeSnapshot, PssWalkMarkerCreate, PssWalkMarkerFree, PssWalkSnapshot, HPSS, HPSSWALK, PSS_CAPTURE_THREADS, PSS_THREAD_ENTRY, PSS_WALK_THREADS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject, JobObjectBasicAccountingInformation,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, JOBOBJECTINFOCLASS, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_PROCESS_ID_LIST,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessIdOfThread, OpenProcess, OpenThread, ResumeThread, WaitForSingleObject, CREATE_SUSPENDED, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SUSPEND_RESUME,
};

/// The exit code of every process a job is ended with.
pub const STOPPED_EXIT_CODE: u32 = 0xDEAD;

fn failed(call: &str) -> io::Error {
    let e = io::Error::last_os_error();
    io::Error::new(e.kind(), format!("{call} failed: {e}"))
}
fn broken(what: String) -> io::Error {
    io::Error::other(what)
}
/// Owns `h`, a handle a Win32 call just returned, checked to be a real one.
///
/// SAFETY (for callers): `h` must be open, owned by nothing else, and not a pseudo-handle.
unsafe fn own(h: HANDLE) -> OwnedHandle {
    OwnedHandle::from_raw_handle(h as RawHandle)
}

/// A job object, closed on drop. It is kill-on-close, and this handle is the only one (it is not inheritable and
/// never duplicated here), so dropping it ends every process still in the job.
pub struct Job(OwnedHandle);

impl Job {
    /// A new job: kill-on-close, and no breakaway of any kind.
    pub fn new() -> io::Result<Job> {
        // SAFETY: no security attributes (the handle is not inheritable) and no name (no other process can open
        // it by name). The result is checked before it is owned.
        let h = unsafe { CreateJobObjectW(null(), null()) };
        if h.is_null() {
            return Err(failed("CreateJobObjectW"));
        }
        // SAFETY: `h` was just returned, is not null, and nothing else owns it.
        let job = Job(unsafe { own(h) });
        // SAFETY: all-zero is a valid JOBOBJECT_EXTENDED_LIMIT_INFORMATION (no limit set).
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        // Kill-on-close and nothing else. Neither BREAKAWAY_OK nor SILENT_BREAKAWAY_OK: a process in the job can
        // start a process only inside it.
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: pointer and size describe `info`, which outlives the call; the handle is open.
        if unsafe { SetInformationJobObject(job.raw(), JobObjectExtendedLimitInformation, &info as *const _ as *const _, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32) } == 0 {
            return Err(failed("SetInformationJobObject"));
        }
        Ok(job)
    }

    fn raw(&self) -> HANDLE {
        self.0.as_raw_handle() as HANDLE
    }

    /// One fixed-size information class of the job.
    ///
    /// SAFETY (for callers): `T` must be the windows-sys struct `class` fills: plain data, valid when all zero.
    unsafe fn query<T: Copy>(&self, class: JOBOBJECTINFOCLASS) -> io::Result<T> {
        let mut v: T = zeroed();
        // SAFETY: pointer and size describe `v`; the handle is open.
        if QueryInformationJobObject(self.raw(), class, &mut v as *mut T as *mut _, size_of::<T>() as u32, null_mut()) == 0 {
            return Err(failed("QueryInformationJobObject"));
        }
        Ok(v)
    }

    /// The job's limit flags, as Windows holds them.
    pub fn limit_flags(&self) -> io::Result<u32> {
        // SAFETY: JobObjectExtendedLimitInformation fills a JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
        Ok(unsafe { self.query::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(JobObjectExtendedLimitInformation) }?.BasicLimitInformation.LimitFlags)
    }

    /// Processes in the job that have not finished exiting (Windows' own count, nested jobs included).
    pub fn active_processes(&self) -> io::Result<u32> {
        // SAFETY: JobObjectBasicAccountingInformation fills a JOBOBJECT_BASIC_ACCOUNTING_INFORMATION.
        Ok(unsafe { self.query::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>(JobObjectBasicAccountingInformation) }?.ActiveProcesses)
    }

    /// The ids of the processes in the job, for diagnosis (an id names a process only while it runs).
    pub fn process_ids(&self) -> io::Result<Vec<u32>> {
        const MAX: usize = 1024;
        let first = offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / size_of::<usize>();
        let mut buf = vec![0usize; first + MAX]; // usize-aligned, laid out as JOBOBJECT_BASIC_PROCESS_ID_LIST with MAX ids
        // SAFETY: pointer and size describe `buf`, which is aligned for the struct; the handle is open.
        if unsafe { QueryInformationJobObject(self.raw(), JobObjectBasicProcessIdList, buf.as_mut_ptr() as *mut _, (buf.len() * size_of::<usize>()) as u32, null_mut()) } == 0 {
            return Err(failed("QueryInformationJobObject"));
        }
        // SAFETY: Windows wrote the struct at the start of `buf`.
        let n = unsafe { (*(buf.as_ptr() as *const JOBOBJECT_BASIC_PROCESS_ID_LIST)).NumberOfProcessIdsInList } as usize;
        Ok(buf[first..first + n.min(MAX)].iter().map(|&id| id as u32).collect())
    }

    /// Whether `process` is in this job (or in a job nested in it).
    pub fn contains(&self, process: &impl AsRawHandle) -> io::Result<bool> {
        let mut r = 0;
        // SAFETY: both handles are open for the call; `r` outlives it.
        if unsafe { IsProcessInJob(process.as_raw_handle() as HANDLE, self.raw(), &mut r) } == 0 {
            return Err(failed("IsProcessInJob"));
        }
        Ok(r != 0)
    }

    /// Ends every process in the job. Returns before they have finished exiting: see `stop`.
    pub fn terminate(&self) -> io::Result<()> {
        // SAFETY: the handle is open.
        if unsafe { TerminateJobObject(self.raw(), STOPPED_EXIT_CODE) } == 0 {
            return Err(failed("TerminateJobObject"));
        }
        Ok(())
    }

    /// Waits, at most `limit`, until the job counts no running process. True if it counts none. (A process being
    /// ended is no longer counted although it has not finished exiting: see `stop`.)
    pub fn wait_empty(&self, limit: Duration) -> io::Result<bool> {
        let t0 = Instant::now();
        loop {
            if self.active_processes()? == 0 {
                return Ok(true);
            }
            if t0.elapsed() >= limit {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Ends every process in the job and waits, at most `limit`, until none is left. How long that took, or what
    /// is known about what was still there.
    ///
    /// The job's own count is not enough: Windows takes a process out of it the moment it is told to end, about
    /// 10 ms before the process has finished exiting (measured; WINDOWS-JOB-OBJECT.md). So every member is opened
    /// first and each is waited for as well. A member is opened by id and then confirmed, by its handle, to be in
    /// this job, so an id that was reused meanwhile is never waited for.
    pub fn stop(&self, limit: Duration) -> Result<Duration, String> {
        let t0 = Instant::now();
        let what = |e: io::Error| format!("the replay's processes could not be confirmed stopped: {e}");
        // Listed before the job is ended (afterwards the list is empty); a failure to list must not stop the ending.
        let listed = self.process_ids();
        let members: Vec<(u32, OwnedHandle)> = listed.as_ref().map_or(vec![], |ids| ids.clone()).into_iter().filter_map(|pid| {
            // SAFETY: opens a process by id; the result is checked before it is owned.
            let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            // SAFETY: a real handle, just returned, owned by nothing else.
            let h = (!h.is_null()).then(|| unsafe { own(h) })?; // already gone
            matches!(self.contains(&h), Ok(true)).then_some((pid, h))
        }).collect();
        self.terminate().map_err(what)?;
        let counted = self.wait_empty(limit).map_err(what)?;
        let running: Vec<u32> = members.iter().filter(|(_, h)| {
            let left = limit.saturating_sub(t0.elapsed()).as_millis().min(u32::MAX as u128) as u32;
            // SAFETY: the handle is open with SYNCHRONIZE.
            (unsafe { WaitForSingleObject(h.as_raw_handle() as HANDLE, left) }) != WAIT_OBJECT_0
        }).map(|(pid, _)| *pid).collect();
        if let Err(e) = listed {
            return Err(what(e));
        }
        if counted && running.is_empty() {
            return Ok(t0.elapsed());
        }
        Err(format!("the replay's processes could not be confirmed stopped {} ms after its job was ended: the job counts {} running; of the {} it held, these have not exited: {running:?}",
            limit.as_millis(), self.active_processes().map_or("an unknown number of processes".into(), |n| n.to_string()), members.len()))
    }
}

impl AsRawHandle for Job {
    fn as_raw_handle(&self) -> RawHandle {
        self.0.as_raw_handle()
    }
}
impl FromRawHandle for Job {
    /// SAFETY (for callers): `h` must be an open job handle owned by nothing else.
    unsafe fn from_raw_handle(h: RawHandle) -> Job {
        Job(OwnedHandle::from_raw_handle(h))
    }
}

/// `cmd` as a process that is in `job` before it runs: `spawn_suspended`, then `contain`.
pub fn start_in(job: &Job, cmd: &mut Command) -> io::Result<Child> {
    let mut child = spawn_suspended(cmd)?;
    contain(job, &mut child)?;
    Ok(child)
}

/// `cmd`, created suspended: the process exists (in whatever jobs this process is in) and has run nothing.
pub fn spawn_suspended(cmd: &mut Command) -> io::Result<Child> {
    cmd.creation_flags(CREATE_SUSPENDED).spawn()
}

/// Puts a process from `spawn_suspended` in `job`, which holds nothing else, checks that it is there, and only
/// then lets it run. If any step fails, the process is terminated, never having run (or, if it was already in the
/// job when the failure came, together with the job), and the error says which step failed.
pub fn contain(job: &Job, child: &mut Child) -> io::Result<()> {
    // SAFETY: both handles are open for the call.
    let assigned = if unsafe { AssignProcessToJobObject(job.raw(), child.as_raw_handle() as HANDLE) } == 0 {
        Err(failed("AssignProcessToJobObject"))
    } else {
        match job.contains(child) {
            Ok(true) => Ok(()),
            Ok(false) => Err(broken("the process is not in the job although AssignProcessToJobObject succeeded".into())),
            Err(e) => Err(e),
        }
    };
    if let Err(e) = assigned {
        // Never resumed: it has run nothing and started nothing, so ending this one process ends all of it.
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::new(e.kind(), format!("{e}; the process was never resumed and has been terminated")));
    }
    if let Err(e) = resume(child) {
        let _ = job.terminate();
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::new(e.kind(), format!("{e}; the process has been terminated with its job")));
    }
    Ok(())
}

/// The one thread of a process that has not run yet, open for resuming. The standard library does not hand out
/// the thread handle CreateProcess returned, so the thread is found in a snapshot of that one process (Process
/// Snapshotting, through the process handle `child` holds, which also keeps its id from being reused meanwhile),
/// and the opened thread's process is checked.
pub fn first_thread(child: &Child) -> io::Result<OwnedHandle> {
    struct Snapshot(HPSS);
    impl Drop for Snapshot {
        fn drop(&mut self) {
            // SAFETY: the snapshot was captured into this process and is freed once, here.
            unsafe { PssFreeSnapshot(GetCurrentProcess(), self.0) };
        }
    }
    struct Walk(HPSSWALK);
    impl Drop for Walk {
        fn drop(&mut self) {
            // SAFETY: the marker was created by PssWalkMarkerCreate and is freed once, here.
            unsafe { PssWalkMarkerFree(self.0) };
        }
    }
    let pss = |call: &str, e: u32| io::Error::other(format!("{call} failed: {}", io::Error::from_raw_os_error(e as i32)));
    let pid = child.id();
    let mut snap: HPSS = null_mut();
    // SAFETY: the process handle is open (CreateProcess gives it all access) for the call; the snapshot is owned
    // only once the call has succeeded.
    let e = unsafe { PssCaptureSnapshot(child.as_raw_handle() as HANDLE, PSS_CAPTURE_THREADS, 0, &mut snap) };
    if e != 0 {
        return Err(pss("PssCaptureSnapshot", e));
    }
    let snap = Snapshot(snap);
    let mut walk: HPSSWALK = null_mut();
    // SAFETY: a null allocator means the default heap; the marker is owned only once the call has succeeded.
    let e = unsafe { PssWalkMarkerCreate(null(), &mut walk) };
    if e != 0 {
        return Err(pss("PssWalkMarkerCreate", e));
    }
    let walk = Walk(walk);
    let mut ids = Vec::new();
    loop {
        // SAFETY: all-zero is a valid PSS_THREAD_ENTRY (integers and pointers only).
        let mut t: PSS_THREAD_ENTRY = unsafe { zeroed() };
        // SAFETY: both handles are live; the buffer is a PSS_THREAD_ENTRY of the size passed.
        match unsafe { PssWalkSnapshot(snap.0, PSS_WALK_THREADS, walk.0, &mut t as *mut _ as *mut _, size_of::<PSS_THREAD_ENTRY>() as u32) } {
            0 if t.ProcessId == pid => ids.push(t.ThreadId),
            0 => return Err(broken(format!("the snapshot of process {pid} lists a thread of process {}", t.ProcessId))),
            ERROR_NO_MORE_ITEMS => break,
            e => return Err(pss("PssWalkSnapshot", e)),
        }
    }
    let [tid] = ids[..] else {
        return Err(broken(format!("a process that has not run yet has exactly one thread; process {pid} has {}", ids.len())));
    };
    // SAFETY: opens a thread by id, not inheritable; the result is checked before it is owned.
    let t = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION, 0, tid) };
    if t.is_null() {
        return Err(failed("OpenThread"));
    }
    // SAFETY: a real handle, just returned, owned by nothing else.
    let t = unsafe { own(t) };
    // SAFETY: `t` is open with THREAD_QUERY_LIMITED_INFORMATION.
    if unsafe { GetProcessIdOfThread(t.as_raw_handle() as HANDLE) } != pid {
        return Err(broken(format!("thread {tid} does not belong to process {pid}")));
    }
    Ok(t)
}

/// Lets a process from `spawn_suspended` run. Its thread must have been suspended exactly once.
fn resume(child: &Child) -> io::Result<()> {
    let t = first_thread(child)?;
    // SAFETY: `t` is open with THREAD_SUSPEND_RESUME.
    match unsafe { ResumeThread(t.as_raw_handle() as HANDLE) } {
        u32::MAX => Err(failed("ResumeThread")),
        1 => Ok(()),
        0 => Err(broken("ResumeThread found the process already running: it was resumed by something else before it was contained".into())),
        n => Err(broken(format!("the process's thread was suspended {n} times, not once: it is still suspended"))),
    }
}
