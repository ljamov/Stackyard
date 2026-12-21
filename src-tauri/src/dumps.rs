//! The Dumps panel: `dump()` and `dd()` calls from web pages; see
//! `stackyard_core::dumps`. Switching catching on or off restarts the PHP
//! versions whose `php.ini` changed, so the next page uses it.

use std::sync::Arc;

use stackyard_core::dumps::{self, Dump};
use stackyard_core::engine::Engine;
use stackyard_core::paths;
use tauri::{AppHandle, Manager};

use crate::{err, CmdResult};

#[tauri::command]
pub async fn dumps_list(host: Option<String>) -> Vec<Dump> {
    dumps::list(&paths::home(), 500, host.as_deref())
}

#[tauri::command(async)]
pub fn dumps_clear() -> CmdResult<()> {
    dumps::clear(&paths::home()).map_err(err)
}

#[tauri::command(async)]
pub fn dumps_catching() -> bool {
    dumps::catching(&paths::home())
}

#[tauri::command]
pub async fn dumps_set_catching(app: AppHandle, on: bool) -> CmdResult<bool> {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        for version in dumps::set_catching(&home, on).map_err(err)? {
            engine.restart_php(&version).map_err(err)?;
        }
        Ok(dumps::catching(&home))
    })
    .await
    .map_err(|e| e.to_string())?
}
