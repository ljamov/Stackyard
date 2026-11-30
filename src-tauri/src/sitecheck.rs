//! A site's preview with reload on save, its link and SEO check, and its
//! static export (see `stackyard_core::sitecheck` and `stackyard_core::watch`).

use std::collections::HashMap;
use std::sync::Mutex;

use stackyard_core::services::ServiceManager;
use stackyard_core::settings::Settings;
use stackyard_core::sitecheck::{self, Report};
use stackyard_core::watch::{self, Watch};
use stackyard_core::web::Ports;
use tauri::{AppHandle, Emitter};

use crate::sitetools::find_site;
use crate::{err, CmdResult};

/// Folders being watched for a preview, by site domain.
static WATCHES: Mutex<Option<HashMap<String, Watch>>> = Mutex::new(None);

fn require() -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module("sitechecks"))
        .map_err(err)
}

/// Starts or stops telling the window (`site-files-changed`) when the
/// site's files are saved.
#[tauri::command]
pub fn preview_watch(app: AppHandle, domain: String, on: bool) -> CmdResult<()> {
    let mut guard = WATCHES.lock().unwrap_or_else(|e| e.into_inner());
    let watches = guard.get_or_insert_with(HashMap::new);
    if !on {
        watches.remove(&domain);
        return Ok(());
    }
    if watches.contains_key(&domain) {
        return Ok(());
    }
    let (site, _) = find_site(&domain)?;
    let name = domain.clone();
    let watch = watch::start(&site.path, move || {
        let _ = app.emit("site-files-changed", name.clone());
    })
    .map_err(|e| format!("could not watch {}: {e}", site.path.display()))?;
    watches.insert(domain, watch);
    Ok(())
}

/// Every watch ends when Stackyard quits.
pub fn shutdown() {
    WATCHES.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// The site's address with the web server's real port (it moves off
/// 80/443 when another program has them), and the web server's root
/// certificate, which local `https://` addresses are signed by.
fn target(site: &stackyard_core::sites::Site) -> (String, std::path::PathBuf) {
    let home = stackyard_core::paths::home();
    let url = Ports::current(&home).url(&site.domain(), site.https);
    (url, ServiceManager::new(&home).root_certificate())
}

fn progress(app: &AppHandle, domain: &str) -> impl FnMut(&str, usize) + Send + 'static {
    let app = app.clone();
    let domain = domain.to_string();
    move |url, n| {
        let _ = app.emit(
            "site-check-progress",
            serde_json::json!({ "site": domain, "url": url, "pages": n }),
        );
    }
}

#[tauri::command]
pub async fn site_check(app: AppHandle, domain: String) -> CmdResult<Report> {
    require()?;
    let (site, _) = find_site(&domain)?;
    let (url, root) = target(&site);
    let mut report = progress(&app, &domain);
    tauri::async_runtime::spawn_blocking(move || {
        sitecheck::check(&url, Some(&root), &mut report).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn site_export_static(app: AppHandle, domain: String, dest: String) -> CmdResult<Report> {
    require()?;
    let (site, _) = find_site(&domain)?;
    let (url, root) = target(&site);
    let mut report = progress(&app, &domain);
    tauri::async_runtime::spawn_blocking(move || {
        sitecheck::export(&url, Some(&root), std::path::Path::new(&dest), &mut report).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}
