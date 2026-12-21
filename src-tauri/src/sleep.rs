//! Sleep when idle: how long MySQL, MariaDB and PHP may sit unused before
//! they stop to free memory (see `stackyard_core::wake`).

use serde::{Deserialize, Serialize};
use stackyard_core::settings::{Settings, SleepSettings};

use crate::{err, CmdResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SleepView {
    /// The "Sleep when idle" module is on.
    pub on: bool,
    pub minutes: u32,
    pub keep_databases: bool,
    pub keep_php: bool,
}

fn view(settings: &Settings) -> SleepView {
    SleepView {
        on: settings.module_enabled("sleep"),
        minutes: settings
            .sleep
            .minutes
            .unwrap_or(SleepSettings::DEFAULT_MINUTES),
        keep_databases: settings.sleep.keep_running.contains("databases"),
        keep_php: settings.sleep.keep_running.contains("php"),
    }
}

#[tauri::command(async)]
pub fn sleep_settings() -> CmdResult<SleepView> {
    Ok(view(&Settings::load().map_err(err)?))
}

/// Saves the idle time and what keeps running; used from the next start of
/// each service.
#[tauri::command(async)]
pub fn set_sleep_settings(
    minutes: u32,
    keep_databases: bool,
    keep_php: bool,
) -> CmdResult<SleepView> {
    let mut settings = Settings::load().map_err(err)?;
    let minutes = minutes.clamp(1, 24 * 60);
    settings.sleep.minutes = (minutes != SleepSettings::DEFAULT_MINUTES).then_some(minutes);
    for (kind, keep) in [("databases", keep_databases), ("php", keep_php)] {
        if keep {
            settings.sleep.keep_running.insert(kind.to_string());
        } else {
            settings.sleep.keep_running.remove(kind);
        }
    }
    settings.save().map_err(err)?;
    Ok(view(&settings))
}
