//! Fix problems on Home: runs the checks of `stackyard_core::doctor` and
//! the fixes they offer, off the interface thread.

use std::sync::Arc;

use stackyard_core::doctor::{self, Check};
use stackyard_core::engine::Engine;
use stackyard_core::paths;
use tauri::{AppHandle, Manager};

use crate::{err, CmdResult};

#[tauri::command]
pub async fn doctor_check(app: AppHandle) -> CmdResult<Vec<Check>> {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        doctor::check(&paths::home(), &|id| engine.state(id))
    })
    .await
    .map_err(|e| e.to_string())
}

/// Runs one fix and returns what was done.
#[tauri::command]
pub async fn doctor_fix(app: AppHandle, id: String) -> CmdResult<String> {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        doctor::fix(&paths::home(), &engine, &id).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}
