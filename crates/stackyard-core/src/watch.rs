//! Tells when files in a folder are saved, for reloading a site's preview.
//! On Windows the system says so (ReadDirectoryChangesW), so nothing is
//! scanned; elsewhere the folder's files are compared every second. Saves
//! in folders that are not the site's own code (`.git`, `node_modules`,
//! `vendor`, caches, logs) are left out, and bursts are folded into one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Folders whose changes never reload a page.
const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "vendor",
    ".idea",
    ".vscode",
    "storage",
    "cache",
    "logs",
    ".stackyard",
    ".stackyard-requests.md",
    "AGENTS.md",
    "wp-content/uploads",
    "wp-content/cache",
];

/// Whether a saved file (relative to the watched folder) counts.
pub fn counts(relative: &str) -> bool {
    let rel = relative.replace('\\', "/");
    if rel.ends_with('~') || rel.ends_with(".tmp") || rel.ends_with(".swp") || rel.ends_with(".log")
    {
        return false;
    }
    !SKIP.iter().any(|skip| {
        rel == *skip || rel.starts_with(&format!("{skip}/")) || rel.contains(&format!("/{skip}/"))
    })
}

/// A running watch; it ends when this is dropped.
pub struct Watch {
    stop: Arc<AtomicBool>,
    #[cfg(windows)]
    handle: usize,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(windows)]
        // SAFETY: the handle stays open until the watching thread closes
        // it after this cancel wakes it.
        unsafe {
            windows_sys::Win32::System::IO::CancelIoEx(self.handle as _, std::ptr::null());
        }
    }
}

/// Calls `changed` (at most every 300 ms) after files in `dir` are saved.
pub fn start(dir: &Path, changed: impl Fn() + Send + 'static) -> std::io::Result<Watch> {
    let stop = Arc::new(AtomicBool::new(false));
    imp::start(dir.to_owned(), stop, Box::new(changed))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    pub(super) fn start(
        dir: PathBuf,
        stop: Arc<AtomicBool>,
        changed: Box<dyn Fn() + Send>,
    ) -> std::io::Result<Watch> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` is a NUL-terminated path; the handle is checked.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        let raw = handle as usize;
        let flag = stop.clone();
        std::thread::spawn(move || {
            let handle = raw as _;
            let mut buffer = vec![0u8; 64 * 1024];
            let mut last = std::time::Instant::now() - Duration::from_secs(1);
            while !flag.load(Ordering::Relaxed) {
                let mut returned = 0u32;
                // SAFETY: the buffer outlives the call, which is synchronous.
                let ok = unsafe {
                    ReadDirectoryChangesW(
                        handle,
                        buffer.as_mut_ptr().cast(),
                        buffer.len() as u32,
                        1,
                        FILE_NOTIFY_CHANGE_LAST_WRITE
                            | FILE_NOTIFY_CHANGE_FILE_NAME
                            | FILE_NOTIFY_CHANGE_DIR_NAME,
                        &mut returned,
                        std::ptr::null_mut(),
                        None,
                    )
                };
                if ok == 0 || flag.load(Ordering::Relaxed) {
                    break;
                }
                // An overflow (0 bytes) means many changes: reload.
                let relevant = returned == 0
                    || names(&buffer[..returned as usize])
                        .iter()
                        .any(|n| counts(n));
                if relevant && last.elapsed() >= Duration::from_millis(300) {
                    // Let the editor finish writing first.
                    std::thread::sleep(Duration::from_millis(150));
                    last = std::time::Instant::now();
                    changed();
                }
            }
            // SAFETY: the handle was opened above and is closed once.
            unsafe { CloseHandle(handle) };
        });
        Ok(Watch { stop, handle: raw })
    }

    /// The file names in a FILE_NOTIFY_INFORMATION list.
    fn names(buffer: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        let mut at = 0usize;
        while at + 12 <= buffer.len() {
            let word = |o: usize| {
                u32::from_le_bytes(buffer[at + o..at + o + 4].try_into().unwrap_or([0; 4]))
            };
            let next = word(0) as usize;
            let len = word(8) as usize;
            let start = at + 12;
            if start + len > buffer.len() {
                break;
            }
            let units: Vec<u16> = buffer[start..start + len]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            out.push(String::from_utf16_lossy(&units));
            if next == 0 {
                break;
            }
            at += next;
        }
        out
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    fn scan(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, SystemTime>, budget: &mut usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            if !counts(&rel) {
                continue;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => scan(root, &path, out, budget),
                Ok(_) => {
                    if let Ok(m) = entry.metadata().and_then(|m| m.modified()) {
                        out.insert(path, m);
                    }
                }
                Err(_) => {}
            }
        }
    }

    fn snapshot(root: &Path) -> BTreeMap<PathBuf, SystemTime> {
        let mut out = BTreeMap::new();
        // Big folders are only partly watched rather than slowing down.
        let mut budget = 20_000;
        scan(root, root, &mut out, &mut budget);
        out
    }

    pub(super) fn start(
        dir: PathBuf,
        stop: Arc<AtomicBool>,
        changed: Box<dyn Fn() + Send>,
    ) -> std::io::Result<Watch> {
        if !dir.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no such folder",
            ));
        }
        let flag = stop.clone();
        std::thread::spawn(move || {
            let mut before = snapshot(&dir);
            while !flag.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(700));
                let now = snapshot(&dir);
                if now != before {
                    before = now;
                    changed();
                }
            }
        });
        Ok(Watch { stop })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn leaves_out_dependencies_and_caches() {
        assert!(counts("index.php"));
        assert!(counts("wp-content/themes/x/style.css"));
        assert!(!counts("node_modules/a/b.js"));
        assert!(!counts("app/vendor/x.php"));
        assert!(!counts(".git/index"));
        assert!(!counts("wp-content/uploads/2026/a.jpg"));
        assert!(!counts("debug.log"));
        assert!(!counts("x.php~"));
    }

    #[test]
    fn notices_saves() {
        let dir = crate::testutil::tempdir();
        std::fs::write(dir.join("a.html"), "1").unwrap();
        let seen = Arc::new(AtomicUsize::new(0));
        let count = seen.clone();
        let watch = start(&dir, move || {
            count.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(dir.join("b.html"), "2").unwrap();
        let started = std::time::Instant::now();
        while seen.load(Ordering::Relaxed) == 0 && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(seen.load(Ordering::Relaxed) >= 1);
        drop(watch);
    }
}
