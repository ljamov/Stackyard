//! Move to a new computer: one file with every site and the settings (see
//! `stackyard_core::workspace`). Progress goes to the window as
//! `workspace-progress`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use stackyard_core::paths;
use stackyard_core::services::ServiceManager;
use stackyard_core::settings::Settings;
use stackyard_core::workspace::{self, Contents, ImportChoice, ImportSummary, WorkspaceStep};
use tauri::{AppHandle, Emitter};

use crate::{err, sites_changed, CmdResult};

fn require() -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module("sitetransfer"))
        .map_err(err)
}

/// Sends progress at most every 100 ms, and always when the site changes.
fn progress(app: &AppHandle) -> impl FnMut(WorkspaceStep) + Send + 'static {
    let app = app.clone();
    let mut last: Option<(String, Instant)> = None;
    move |step| {
        let due = match &last {
            Some((site, at)) => *site != step.site || at.elapsed() >= Duration::from_millis(100),
            None => true,
        };
        if due {
            last = Some((step.site.clone(), Instant::now()));
            let _ = app.emit("workspace-progress", step);
        }
    }
}

/// A file name to offer when saving an export.
#[tauri::command(async)]
pub fn workspace_default_name() -> String {
    workspace::default_name()
}

#[tauri::command]
pub async fn export_workspace(app: AppHandle, dest: String) -> CmdResult<Contents> {
    require()?;
    let mut dest = PathBuf::from(dest);
    if dest.extension().is_none() {
        dest.set_extension("zip");
    }
    let mut report = progress(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let sites: Vec<_> = ServiceManager::open()
            .user_sites()
            .map_err(err)?
            .into_iter()
            .map(|s| s.site)
            .collect();
        workspace::export(&paths::home(), &sites, &dest, &mut report).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn inspect_workspace(path: String) -> CmdResult<Contents> {
    workspace::read(std::path::Path::new(&path)).map_err(err)
}

#[tauri::command]
pub async fn import_workspace(
    app: AppHandle,
    path: String,
    choice: ImportChoice,
) -> CmdResult<ImportSummary> {
    require()?;
    let mut report = progress(&app);
    let worker = app.clone();
    let summary = tauri::async_runtime::spawn_blocking(move || {
        let existing: Vec<String> = ServiceManager::open()
            .user_sites()
            .map_err(err)?
            .into_iter()
            .map(|s| s.site.domain())
            .collect();
        workspace::import(
            &paths::home(),
            std::path::Path::new(&path),
            &choice,
            &existing,
            &mut report,
        )
        .map_err(err)
    })
    .await
    .map_err(|e| e.to_string())??;
    sites_changed(&worker);
    Ok(summary)
}
