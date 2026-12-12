//! `stackyard.toml` in a project folder: see what applying it would change,
//! apply it, or save the site's settings into it (see
//! `stackyard_core::projectfile`).

use std::sync::Arc;

use serde::Serialize;
use stackyard_core::engine::Engine;
use stackyard_core::projectfile;
use stackyard_core::sites::SiteStore;
use tauri::{AppHandle, State};

use crate::sitetools::find_site;
use crate::{err, sites_changed, CmdResult};

#[derive(Debug, Clone, Serialize)]
pub struct ProjectFileView {
    pub path: String,
    pub exists: bool,
    /// What applying it would change, one line each.
    pub changes: Vec<String>,
    /// Services it asks for that aren't running.
    pub services: Vec<String>,
    /// The file can't be read (bad TOML, unknown keys or values).
    pub problem: Option<String>,
    pub parked: bool,
}

fn view(engine: &Engine, domain: &str) -> CmdResult<ProjectFileView> {
    let (mut site, parked) = find_site(domain)?;
    let path = projectfile::path(&site.path).display().to_string();
    let mut out = ProjectFileView {
        path,
        exists: false,
        changes: Vec::new(),
        services: Vec::new(),
        problem: None,
        parked,
    };
    match projectfile::read(&site.path) {
        Ok(None) => {}
        Ok(Some(file)) => {
            out.exists = true;
            match projectfile::apply(&mut site, &file) {
                Ok(changes) => out.changes = changes,
                Err(e) => out.problem = Some(e.to_string()),
            }
            let running = engine.running();
            out.services = file
                .services
                .into_iter()
                .filter(|s| !running.contains(s))
                .collect();
        }
        Err(e) => {
            out.exists = true;
            out.problem = Some(e.to_string());
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn project_file(
    domain: String,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<ProjectFileView> {
    view(&engine, &domain)
}

/// Applies the file to the site and starts the services it asks for.
pub(crate) fn apply_to(engine: &Engine, domain: &str) -> CmdResult<Vec<String>> {
    let (_, parked) = find_site(domain)?;
    if parked {
        return Err("This site comes from a parked folder, which keeps no settings. Add the folder as its own site first.".into());
    }
    let mut store = SiteStore::load().map_err(err)?;
    let site = store.get_mut(domain).map_err(err)?;
    let Some(file) = projectfile::read(&site.path).map_err(err)? else {
        return Ok(Vec::new());
    };
    let mut changes = projectfile::apply(site, &file).map_err(err)?;
    store.save().map_err(err)?;
    for id in &file.services {
        if stackyard_core::catalog::service(id).is_none() {
            changes.push(format!("{id} is not a service Stackyard knows; left out"));
            continue;
        }
        if !engine.running().contains(id) {
            match engine.start(id) {
                Ok(()) => changes.push(format!("started {id}")),
                Err(e) => changes.push(format!("{id} didn't start: {e}")),
            }
        }
    }
    Ok(changes)
}

#[tauri::command]
pub async fn apply_project_file(
    app: AppHandle,
    domain: String,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<Vec<String>> {
    let engine = engine.inner().clone();
    let changes = tauri::async_runtime::spawn_blocking(move || apply_to(&engine, &domain))
        .await
        .map_err(|e| e.to_string())??;
    sites_changed(&app);
    Ok(changes)
}

/// Writes the site's settings, and the services running now, into the file.
#[tauri::command]
pub fn save_project_file(
    domain: String,
    engine: State<'_, Arc<Engine>>,
) -> CmdResult<ProjectFileView> {
    let (site, _) = find_site(&domain)?;
    let services: Vec<String> = engine
        .running()
        .into_iter()
        .filter(|s| s != "caddy" && s != "mailpit")
        .collect();
    let file = projectfile::from_site(&site, services);
    projectfile::write(&site.path, &file).map_err(err)?;
    view(&engine, &domain)
}
