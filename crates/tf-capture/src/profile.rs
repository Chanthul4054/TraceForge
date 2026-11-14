//! Browser profile directories (DESIGN.md D16).
//!
//! A profile holds the recorded site's real cookies and storage in plaintext, so it must not outlive
//! its recording. Each profile contains a lock file that the recorder keeps open with no sharing.
//! If that file can be opened, its owner is dead and the profile is stale.
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LOCK: &str = "traceforge.lock";

fn open_exclusive(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(path)
}

/// Delete a directory, retrying while a dying browser releases its files.
fn remove_dir(dir: &Path, patience: Duration) -> bool {
    let start = Instant::now();
    loop {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return true;
        }
        if start.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A live profile directory. Dropping it deletes the directory.
pub struct Profile {
    dir: PathBuf,
    lock: Option<File>,
}

impl Profile {
    pub fn create(root: &Path) -> io::Result<Profile> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = root.join(format!("p-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let lock = open_exclusive(&dir.join(LOCK))?;
        Ok(Profile { dir, lock: Some(lock) })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        self.lock.take(); // release before deleting our own directory
        remove_dir(&self.dir, Duration::from_secs(10));
    }
}

/// Delete every profile under `root` whose owner is gone. Returns the directories removed.
/// Call at startup, before creating a profile.
pub fn cleanup_stale(root: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        // A sharing violation means a live recorder holds the lock: leave it alone.
        match open_exclusive(&dir.join(LOCK)) {
            Ok(held) => {
                drop(held);
                if remove_dir(&dir, Duration::from_secs(10)) {
                    removed.push(dir);
                }
            }
            Err(_) => continue,
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join("tf-profile-tests").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn drop_deletes_the_profile() {
        let root = root("drop");
        let p = Profile::create(&root).unwrap();
        let dir = p.dir().to_path_buf();
        std::fs::write(dir.join("Cookies"), b"sid=secret").unwrap();
        assert!(dir.exists());
        drop(p);
        assert!(!dir.exists());
    }

    #[test]
    fn cleanup_removes_dead_profiles_and_keeps_live_ones() {
        let root = root("cleanup");
        let live = Profile::create(&root).unwrap();
        // A profile whose owner died: directory and lock file exist, nobody holds the lock.
        let dead = root.join("p-999999-1");
        std::fs::create_dir_all(dead.join("Default")).unwrap();
        std::fs::write(dead.join(LOCK), b"").unwrap();
        std::fs::write(dead.join("Default").join("Cookies"), b"sid=secret").unwrap();
        // A profile from before lock files existed (no lock at all) is also stale.
        let ancient = root.join("p-1-1");
        std::fs::create_dir_all(&ancient).unwrap();

        let removed = cleanup_stale(&root);
        assert_eq!(removed.len(), 2, "{removed:?}");
        assert!(!dead.exists() && !ancient.exists());
        assert!(live.dir().exists(), "a running recorder's profile must not be touched");
    }

    #[test]
    fn cleanup_of_missing_root_is_a_no_op() {
        assert!(cleanup_stale(Path::new(r"C:\definitely\not\here\tf")).is_empty());
    }
}
