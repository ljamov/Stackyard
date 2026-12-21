//! Start with Windows (a value under the user's Run key that opens
//! Stackyard in the tray, without its window), and starting the services
//! when Stackyard opens.

use serde::Serialize;
use stackyard_core::settings::Settings;

use crate::{err, CmdResult};

/// What Windows runs at sign-in opens the app with this, in the tray only.
pub(crate) const HIDDEN_ARG: &str = "--hidden";

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE: &str = "Stackyard";

#[derive(Debug, Clone, Serialize)]
pub struct StartupView {
    /// Starting with Windows can be set on this system.
    pub available: bool,
    pub with_windows: bool,
    pub start_services: bool,
}

#[cfg(windows)]
fn reg(args: &[&str]) -> std::io::Result<bool> {
    let mut command = std::process::Command::new("reg");
    command
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    stackyard_core::platform::hide_console(&mut command);
    Ok(command.status()?.success())
}

#[cfg(windows)]
fn with_windows() -> bool {
    reg(&["query", RUN_KEY, "/v", VALUE]).unwrap_or(false)
}

#[cfg(not(windows))]
fn with_windows() -> bool {
    false
}

#[cfg(windows)]
fn set_with_windows(on: bool) -> CmdResult<()> {
    let ok = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let line = format!("\"{}\" {HIDDEN_ARG}", exe.display());
        reg(&[
            "add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &line, "/f",
        ])
    } else if with_windows() {
        reg(&["delete", RUN_KEY, "/v", VALUE, "/f"])
    } else {
        Ok(true)
    };
    match ok {
        Ok(true) => Ok(()),
        Ok(false) => Err("Windows didn't take the change to the startup list".into()),
        Err(e) => Err(format!("could not run reg: {e}")),
    }
}

#[cfg(not(windows))]
fn set_with_windows(_on: bool) -> CmdResult<()> {
    Err("Starting with the system is set up on Windows only".into())
}

fn view() -> CmdResult<StartupView> {
    Ok(StartupView {
        available: cfg!(windows),
        with_windows: with_windows(),
        start_services: Settings::load().map_err(err)?.start_all_on_open,
    })
}

#[tauri::command(async)]
pub fn startup_settings() -> CmdResult<StartupView> {
    view()
}

#[tauri::command(async)]
pub fn set_startup_settings(with_windows: bool, start_services: bool) -> CmdResult<StartupView> {
    if with_windows != self::with_windows() {
        set_with_windows(with_windows)?;
    }
    let mut settings = Settings::load().map_err(err)?;
    if settings.start_all_on_open != start_services {
        settings.start_all_on_open = start_services;
        settings.save().map_err(err)?;
    }
    view()
}
