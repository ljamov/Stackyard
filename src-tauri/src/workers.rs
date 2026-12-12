//! A site's background workers: list, save, start, stop and read the log
//! (see `stackyard_core::workers`).

use std::sync::Arc;

use serde::Serialize;
use stackyard_core::engine::Engine;
use stackyard_core::settings::Settings;
use stackyard_core::sites::SiteStore;
use stackyard_core::supervisor::ProcessState;
use stackyard_core::workers::{self, Worker};
use tauri::{AppHandle, State};

use crate::sitetools::find_site;
use crate::{err, sites_changed, CmdResult};

#[derive(Debug, Clone, Serialize)]
pub struct WorkerView {
    pub name: String,
    pub command: String,
    pub auto_start: bool,
    pub id: String,
    pub state: ProcessState,
}

#[derive(Debug, Clone, Serialize)]
pub struct SiteWorkers {
    pub workers: Vec<WorkerView>,
    /// Workers the project seems to need that it doesn't have yet.
    pub suggestions: Vec<Worker>,
    /// The site comes from a parked folder, which keeps no settings.
    pub parked: bool,
}

fn require() -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module("workers"))
        .map_err(err)
}

fn view(engine: &Engine, domain: &str) -> CmdResult<SiteWorkers> {
    let (site, parked) = find_site(domain)?;
    let key = site.key();
    let list: Vec<WorkerView> = site
        .settings
        .workers
        .iter()
        .map(|w| {
            let id = workers::process_id(&key, &w.name);
            WorkerView {
                name: w.name.clone(),
                command: w.command.clone(),
                auto_start: w.auto_start,
                state: engine.supervisor().state(&id),
                id,
            }
        })
        .collect();
    let suggestions = workers::suggest(&site.path)
        .into_iter()
        .filter(|s| !list.iter().any(|w| w.command == s.command))
        .collect();
    Ok(SiteWorkers {
        workers: list,
        suggestions,
        parked,
    })
}

#[tauri::command]
pub async fn site_workers(
    domain: String,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<SiteWorkers> {
    require()?;
    view(&engine, &domain)
}

/// Saves the list; workers taken out (or renamed) stop.
#[tauri::command]
pub fn save_site_workers(
    app: AppHandle,
    domain: String,
    workers: Vec<Worker>,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<SiteWorkers> {
    require()?;
    let mut store = SiteStore::load().map_err(err)?;
    let site = store.set_workers(&domain, workers).map_err(err)?;
    store.save().map_err(err)?;
    let key = site.key();
    let prefix = workers::prefix(&key);
    let kept: Vec<String> = site
        .settings
        .workers
        .iter()
        .map(|w| workers::process_id(&key, &w.name))
        .collect();
    for (id, state) in engine.supervisor().states() {
        if id.starts_with(&prefix) && !kept.contains(&id) && state != ProcessState::Stopped {
            let _ = engine.supervisor().stop(&id);
        }
    }
    sites_changed(&app);
    view(&engine, &domain)
}

/// `start`, `stop` or `restart` one worker.
#[tauri::command]
pub async fn worker_action(
    domain: String,
    name: String,
    action: String,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<SiteWorkers> {
    require()?;
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (site, _) = find_site(&domain)?;
        let id = workers::process_id(&site.key(), &name);
        match action.as_str() {
            "stop" => engine.supervisor().stop(&id).map_err(err)?,
            "start" | "restart" => engine
                .manager()
                .start_worker(engine.supervisor(), &domain, &name, action == "restart")
                .map_err(err)?,
            other => return Err(format!("unknown worker action {other:?}")),
        }
        view(&engine, &domain)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The last lines of a worker's log.
#[tauri::command]
pub async fn worker_log(
    domain: String,
    name: String,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<Vec<String>> {
    let (site, _) = find_site(&domain)?;
    let id = workers::process_id(&site.key(), &name);
    match engine.supervisor().tail_log(&id, 200) {
        Ok(lines) => Ok(lines),
        Err(_) => Ok(Vec::new()),
    }
}
