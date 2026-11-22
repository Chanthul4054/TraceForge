//! Launching Chrome with a CDP pipe, and making sure it never outlives the recorder (DESIGN.md D3, D16).
use crate::profile::Profile;
use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Put this process in a kill-on-close job object. Every process it starts afterwards inherits the job,
/// so the whole browser tree dies when this process dies for any reason, including TerminateProcess.
/// Call once, before spawning anything.
pub fn kill_children_on_exit() -> io::Result<()> {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const c_void, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32) == 0
            || AssignProcessToJobObject(job, GetCurrentProcess()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(()) // the handle is deliberately leaked: the OS closes it when the process ends
    }
}

/// `TF_CHROME`, or Google Chrome in its default install locations.
pub fn chrome_path() -> io::Result<PathBuf> {
    if let Ok(p) = std::env::var("TF_CHROME") {
        return Ok(PathBuf::from(p));
    }
    [r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Google Chrome not found; set TF_CHROME to chrome.exe"))
}

pub struct Browser {
    child: Child,
    /// Write CDP messages here (NUL-terminated JSON).
    pub to_browser: Option<File>,
    /// Read CDP messages here.
    pub from_browser: Option<File>,
    // Declared after the pipes: the profile is deleted last.
    profile: Profile,
}

impl Browser {
    /// Start Chrome with a fresh profile under `profiles_root`. No TCP port is opened.
    pub fn launch(chrome: &Path, headless: bool, profiles_root: &Path) -> io::Result<Browser> {
        let profile = Profile::create(profiles_root)?;
        unsafe {
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
            let (mut to_r, mut to_w, mut from_r, mut from_w): (HANDLE, HANDLE, HANDLE, HANDLE) = (null_mut(), null_mut(), null_mut(), null_mut());
            if CreatePipe(&mut to_r, &mut to_w, &sa, 1 << 20) == 0 {
                return Err(io::Error::last_os_error());
            }
            if CreatePipe(&mut from_r, &mut from_w, &sa, 1 << 20) == 0 {
                let e = io::Error::last_os_error();
                CloseHandle(to_r);
                CloseHandle(to_w);
                return Err(e);
            }
            // Only the browser's two ends may be inherited.
            SetHandleInformation(to_w, HANDLE_FLAG_INHERIT, 0);
            SetHandleInformation(from_r, HANDLE_FLAG_INHERIT, 0);
            let to_browser = File::from_raw_handle(to_w as _);
            let from_browser = File::from_raw_handle(from_r as _);

            // No password manager in the throwaway profile. After a sign-in Chrome offers to save the password, and for a
            // password it knows from a breach it shows a dialog that swallows every input to the page: the page being
            // recorded stops responding, invisibly when headless. Nothing is worth saving in a profile that is deleted.
            let _ = std::fs::create_dir_all(profile.dir().join("Default"));
            let _ = std::fs::write(profile.dir().join("Default").join("Preferences"), r#"{"credentials_enable_service":false,"profile":{"password_manager_enabled":false,"password_manager_leak_detection":false}}"#);
            let mut cmd = Command::new(chrome);
            cmd.arg("--remote-debugging-pipe")
                .arg(format!("--remote-debugging-io-pipes={},{}", to_r as usize, from_w as usize))
                .arg(format!("--user-data-dir={}", profile.dir().display()))
                .args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--disable-component-update", "--disable-background-networking"]);
            if headless {
                cmd.arg("--headless=new");
            }
            // shortcut: std inherits every inheritable handle of this process, not just these two;
            // switch to an explicit handle list when the recorder holds other inheritable handles.
            let child = cmd.arg("about:blank").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            CloseHandle(to_r);
            CloseHandle(from_w);
            Ok(Browser { child: child?, to_browser: Some(to_browser), from_browser: Some(from_browser), profile })
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn profile_dir(&self) -> &Path {
        self.profile.dir()
    }

    /// True once the browser process has exited.
    pub fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    /// Wait for the browser to exit by itself (after `Browser.close`); kill it if it has not within `grace`.
    /// Returns true if it exited without being killed.
    pub fn wait_or_kill(&mut self, grace: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < grace {
            if self.has_exited() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.kill();
        false
    }

    /// Exit code, waiting up to a second for the process to finish exiting. Returns nothing if it is still running.
    pub fn exit_code(&mut self) -> Option<i32> {
        for _ in 0..50 {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.code();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Order matters: stop the browser, close our pipe ends, then the profile field drops and deletes the directory.
        self.kill();
        self.to_browser.take();
        self.from_browser.take();
    }
}
