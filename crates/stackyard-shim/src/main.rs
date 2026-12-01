//! `php.exe`, `node.exe`, `claude.exe` and the other commands in Stackyard's
//! `bin` folder on Windows are copies of this small program. It runs the
//! `stackyard` program kept in the same folder, telling it which command was
//! typed, and passes on its exit code.
//!
//! The commands used to be copies of `stackyard.exe` itself. A 14 MB program
//! named `node.exe` that is not Node.js, with no signature, looked enough
//! like malware for Windows Defender's machine-learning check to quarantine
//! it (Trojan:Win32/Bearfoos.A!ml) every time a command ran. This one only
//! starts another program, carries version details, and stays small.

use std::path::Path;
use std::process::{Command, ExitCode};

/// Must match `SHIM_FOR` in the stackyard command.
const SHIM_FOR: &str = "--stackyard-shim-for";

fn main() -> ExitCode {
    let mut args = std::env::args_os();
    let first = args.next();
    let me = std::env::current_exe().ok();
    // The command's name: the file this copy was started as.
    let name = me
        .as_deref()
        .or(first.as_deref().map(Path::new))
        .and_then(Path::file_stem)
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    let Some(dir) = me.as_deref().and_then(Path::parent) else {
        eprintln!("stackyard: can't tell where this command is");
        return ExitCode::FAILURE;
    };
    let program = dir.join(format!("stackyard{}", std::env::consts::EXE_SUFFIX));
    ignore_ctrl_c();
    let mut command = Command::new(&program);
    command.arg(SHIM_FOR).arg(&name).args(args);
    match command.status() {
        Ok(status) => match status.code() {
            // Windows exit codes are 32-bit, more than `ExitCode` holds.
            Some(code) => std::process::exit(code),
            None => ExitCode::FAILURE,
        },
        Err(e) => {
            eprintln!(
                "stackyard: could not start {} for {}: {e}",
                program.display(),
                name.to_string_lossy()
            );
            ExitCode::FAILURE
        }
    }
}

/// Ctrl+C reaches every program in the console window. The shim leaves it to
/// the tool, which decides whether to stop, and ends when the tool ends.
#[cfg(windows)]
fn ignore_ctrl_c() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleCtrlHandler(handler: *const core::ffi::c_void, add: i32) -> i32;
    }
    // SAFETY: a null handler with TRUE only makes this process ignore Ctrl+C.
    unsafe {
        SetConsoleCtrlHandler(core::ptr::null(), 1);
    }
}

#[cfg(not(windows))]
fn ignore_ctrl_c() {}
