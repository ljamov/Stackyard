//! Copies of a site to try changes on, merged back when right (see
//! `stackyard_core::copies`).

use stackyard_core::copies::{self, Changes, CopyInfo, Merged, NewCopy};
use stackyard_core::paths;
use stackyard_core::sites::SiteStore;
use tauri::{AppHandle, Emitter};

use crate::{err, sites_changed, CmdResult};

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Clone, serde::Serialize)]
struct CopyProgress {
    parent: String,
    message: String,
}

/// The copies of `parent`, or every copy.
#[tauri::command]
pub async fn copies_list(parent: Option<String>) -> CmdResult<Vec<CopyInfo>> {
    blocking(move || Ok(copies::list(&paths::home(), parent.as_deref()))).await
}

/// The copy `domain` is, if it is one.
#[tauri::command]
pub async fn copy_of(domain: String) -> CmdResult<Option<CopyInfo>> {
    blocking(move || Ok(copies::get(&paths::home(), &domain))).await
}

#[tauri::command]
pub async fn copy_create(app: AppHandle, new: NewCopy) -> CmdResult<CopyInfo> {
    let events = app.clone();
    let made = blocking(move || {
        let parent = new.parent.clone();
        // A site found in a parked folder is saved first, like any change to it.
        let (site, parked) = crate::sitetools::find_site(&parent)?;
        if parked {
            let mut store = SiteStore::load().map_err(err)?;
            store.adopt(&site).map_err(err)?;
            store.save().map_err(err)?;
        }
        copies::create(&paths::home(), &new, &mut |message| {
            let _ = events.emit(
                "copy-progress",
                CopyProgress {
                    parent: parent.clone(),
                    message,
                },
            );
        })
        .map_err(err)
    })
    .await?;
    sites_changed(&app);
    Ok(made)
}

#[tauri::command]
pub async fn copy_changes(domain: String) -> CmdResult<Changes> {
    blocking(move || copies::changes(&paths::home(), &domain).map_err(err)).await
}

#[tauri::command]
pub async fn copy_merge(domain: String, take: Vec<String>) -> CmdResult<Merged> {
    blocking(move || copies::merge(&paths::home(), &domain, &take).map_err(err)).await
}

#[tauri::command]
pub async fn copy_undo(domain: String, id: String) -> CmdResult<usize> {
    blocking(move || copies::undo(&paths::home(), &domain, &id).map_err(err)).await
}

/// Returns the backup file of the site's database taken first.
#[tauri::command]
pub async fn copy_merge_database(domain: String) -> CmdResult<String> {
    blocking(move || copies::merge_database(&paths::home(), &domain).map_err(err)).await
}

#[tauri::command]
pub async fn copy_remove(app: AppHandle, domain: String) -> CmdResult<()> {
    blocking(move || copies::remove(&paths::home(), &domain).map_err(err)).await?;
    sites_changed(&app);
    Ok(())
}
