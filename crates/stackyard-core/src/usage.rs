//! How much memory and CPU time a process and the processes it started
//! use, read from the system when asked (nothing runs in the background).
//! php-cgi on Windows starts its workers as child processes, so a service
//! counts its whole tree.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// Bytes of memory in use (the working set on Windows, RSS elsewhere).
    pub memory: u64,
    /// CPU time used so far, in milliseconds, user and system together.
    pub cpu_ms: u64,
    /// Processes counted.
    pub processes: u32,
}

/// `pid` and every process below it.
pub fn of_tree(pid: u32) -> Option<Usage> {
    let pids = tree(pid);
    if pids.is_empty() {
        return None;
    }
    let mut total = Usage::default();
    for p in pids {
        if let Some((memory, cpu_ms)) = one(p) {
            total.memory += memory;
            total.cpu_ms += cpu_ms;
            total.processes += 1;
        }
    }
    (total.processes > 0).then_some(total)
}

/// (pid, parent pid) for every process.
fn parents() -> Vec<(u32, u32)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        let mut out = Vec::new();
        // SAFETY: a snapshot handle checked for failure, walked with a
        // properly sized entry, and closed.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return out;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    out.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        out
    }
    #[cfg(not(windows))]
    {
        std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
            .filter_map(|pid| {
                let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                // The name is in brackets and may hold spaces.
                let rest = &stat[stat.rfind(')')? + 2..];
                let ppid = rest.split_whitespace().nth(1)?.parse().ok()?;
                Some((pid, ppid))
            })
            .collect()
    }
}

fn tree(root: u32) -> Vec<u32> {
    let all = parents();
    if !all.iter().any(|(p, _)| *p == root) {
        return Vec::new();
    }
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        let parent = out[i];
        for (pid, ppid) in &all {
            if *ppid == parent && *pid != parent && !out.contains(pid) {
                out.push(*pid);
            }
        }
        i += 1;
    }
    out
}

/// (memory bytes, CPU ms) of one process.
fn one(pid: u32) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
        use windows_sys::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // SAFETY: the handle is checked and closed; the out structures are
        // sized as the calls expect.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            let memory = if GetProcessMemoryInfo(handle, &mut counters, counters.cb) != 0 {
                counters.WorkingSetSize as u64
            } else {
                0
            };
            let zero = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
            let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
            let cpu_ms = if GetProcessTimes(
                handle,
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            ) != 0
            {
                // FILETIME counts 100-nanosecond steps.
                (ticks(kernel) + ticks(user)) / 10_000
            } else {
                0
            };
            CloseHandle(handle);
            Some((memory, cpu_ms))
        }
    }
    #[cfg(not(windows))]
    {
        let statm = std::fs::read_to_string(format!("/proc/{pid}/statm")).ok()?;
        let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rest = &stat[stat.rfind(')')? + 2..];
        let fields: Vec<&str> = rest.split_whitespace().collect();
        // utime and stime, in clock ticks (100 a second on Linux).
        let ticks: u64 =
            fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?;
        Some((pages * 4096, ticks * 10))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_process() {
        let usage = of_tree(std::process::id()).unwrap();
        assert!(usage.memory > 1024 * 1024, "{usage:?}");
        assert!(usage.processes >= 1);
        assert!(of_tree(u32::MAX - 7).is_none());
    }
}
