//! Stackyard Pro licence: the Settings page's commands and the regular check-in.

use std::time::Duration;

use serde::Serialize;
use stackyard_core::licence::{self, Status};
use stackyard_core::paths;
use tauri::{AppHandle, Emitter};

/// The licence plus whether this build carries Pro at all.
#[derive(Serialize)]
pub struct LicenceInfo {
    #[serde(flatten)]
    status: Status,
    /// False for builds made from the public source: there is nothing to unlock.
    included: bool,
}

fn info(status: Status) -> LicenceInfo {
    LicenceInfo {
        status,
        included: stackyard_pro::INCLUDED,
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> stackyard_core::Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn licence_status() -> Result<LicenceInfo, String> {
    blocking(|| Ok(licence::status(&paths::home())))
        .await
        .map(info)
}

#[tauri::command]
pub async fn licence_activate(app: AppHandle, key: String) -> Result<LicenceInfo, String> {
    let status = blocking(move || licence::activate(&paths::home(), &key)).await?;
    crate::applog::info(&format!("licence activated ({:?})", status.state));
    let _ = app.emit("licence-changed", &status);
    recheck_updates(&app);
    Ok(info(status))
}

#[tauri::command]
pub async fn licence_refresh(app: AppHandle) -> Result<LicenceInfo, String> {
    let status = blocking(|| licence::refresh(&paths::home(), true)).await?;
    let _ = app.emit("licence-changed", &status);
    recheck_updates(&app);
    Ok(info(status))
}

#[tauri::command]
pub async fn licence_deactivate(app: AppHandle) -> Result<LicenceInfo, String> {
    let status = blocking(|| licence::deactivate(&paths::home())).await?;
    crate::applog::info("licence removed from this computer");
    let _ = app.emit("licence-changed", &status);
    recheck_updates(&app);
    Ok(info(status))
}

/// Looks for updates again: a licence that becomes active switches to the
/// Pro feed (and a free build then offers to install Pro), one that ends
/// switches back to the free releases.
fn recheck_updates(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::updates::check(&app).await;
    });
}

/// Checks in with the licence server when the licence file asks for it:
/// shortly after start, then every few hours. Nothing runs without a key.
pub fn follow(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        loop {
            let home = paths::home();
            if licence::load(&home).is_some() {
                let before = licence::status(&home).state;
                match licence::refresh(&home, false) {
                    Ok(status) if status.state != before => {
                        crate::applog::info(&format!("licence is now {:?}", status.state));
                        let _ = app.emit("licence-changed", &status);
                        recheck_updates(&app);
                        crate::remoteaccess::follow(&app);
                    }
                    Ok(_) => {}
                    Err(e) => crate::applog::info(&format!("licence check-in later: {e}")),
                }
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}
