//! Fix problems on Home: runs the checks of `stackyard_core::doctor` and
//! the fixes they offer, off the interface thread.

use std::sync::Arc;

use stackyard_core::debugbundle;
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

/// Makes a zip for a bug report in the Downloads folder (passwords and
/// keys blanked out), shows it in its folder and returns its path.
#[tauri::command]
pub async fn debug_bundle(app: AppHandle) -> CmdResult<String> {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    let version = app.package_info().version.to_string();
    let path = tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        let checks = doctor::check(&home, &|id| engine.state(id));
        let services = stackyard_core::catalog::SERVICES
            .iter()
            .map(|def| (def.id.to_string(), format!("{:?}", engine.state(def.id))))
            .collect();
        let dir = debugbundle::default_dir(&home);
        debugbundle::write(
            &home,
            &dir,
            &debugbundle::Extra {
                version: &version,
                services,
                checks: &checks,
                app_log: crate::applog::path(),
            },
        )
        .map_err(err)
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(dir) = path.parent() {
        let _ = crate::sitetools::open_with_system(dir.as_os_str());
    }
    Ok(path.display().to_string())
}
