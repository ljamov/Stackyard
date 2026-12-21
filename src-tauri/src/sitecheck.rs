//! A site's preview with reload on save (see `stackyard_core::watch`).
//! Its link and SEO check and static export are Stackyard Pro's.

use std::collections::HashMap;
use std::sync::Mutex;

use stackyard_core::watch::{self, Watch};
use tauri::{AppHandle, Emitter};

use crate::sitetools::find_site;
use crate::CmdResult;

/// Folders being watched for a preview, by site domain.
static WATCHES: Mutex<Option<HashMap<String, Watch>>> = Mutex::new(None);

/// Starts or stops telling the window (`site-files-changed`) when the
/// site's files are saved.
#[tauri::command(async)]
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
