//! PHP settings per version on the Runtimes screen; see
//! `stackyard_core::phpconfig`. A change restarts that version's PHP so
//! the next page uses it.

use std::sync::Arc;

use stackyard_core::engine::Engine;
use stackyard_core::paths;
use stackyard_core::phpconfig::{self, Change, PhpSettings};
use tauri::{AppHandle, Manager};

use crate::{err, CmdResult};

#[tauri::command]
pub async fn php_settings(version: String) -> CmdResult<PhpSettings> {
    phpconfig::read(&paths::home(), &version).map_err(err)
}

#[tauri::command]
pub async fn set_php_setting(
    app: AppHandle,
    version: String,
    change: Change,
) -> CmdResult<PhpSettings> {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let settings = phpconfig::apply(&paths::home(), &version, change).map_err(err)?;
        engine.restart_php(&version).map_err(err)?;
        Ok(settings)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn add_xdebug(version: String, file: String) -> CmdResult<PhpSettings> {
    phpconfig::add_xdebug(&paths::home(), &version, std::path::Path::new(&file)).map_err(err)
}
