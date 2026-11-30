//! Move in from XAMPP, Laragon, Local and WordPress Studio (see
//! `stackyard_core::movein`).

use serde::{Deserialize, Serialize};
use stackyard_core::movein::{self, DbServer, Found, MovedDatabase};
use stackyard_core::paths;
use stackyard_core::services::ServiceManager;
use stackyard_core::settings::Settings;
use stackyard_core::sites::{Site, SiteStore};
use tauri::{AppHandle, Emitter};

use crate::{err, sites_changed, CmdResult};

#[derive(Serialize)]
pub struct FoundView {
    #[serde(flatten)]
    found: Found,
    /// For each site, why it can't be added (already here), or `None`.
    taken: Vec<Option<String>>,
}

#[tauri::command]
pub async fn movein_find() -> CmdResult<Vec<FoundView>> {
    tauri::async_runtime::spawn_blocking(|| {
        let settings = Settings::load().map_err(err)?;
        let ours: Vec<Site> = ServiceManager::open()
            .user_sites()
            .map_err(err)?
            .into_iter()
            .map(|s| s.site)
            .collect();
        Ok(movein::find(&movein::Places::current())
            .into_iter()
            .map(|found| {
                let taken = found
                    .sites
                    .iter()
                    .map(|s| {
                        let domain = stackyard_core::domain::site_domain(
                            &movein::site_name(&s.name),
                            &settings.tld,
                        );
                        if ours.iter().any(|o| o.path == s.path) {
                            Some("already a Stackyard site".to_string())
                        } else if ours.iter().any(|o| o.domain() == domain) {
                            Some(format!("{domain} is taken"))
                        } else {
                            None
                        }
                    })
                    .collect();
                FoundView { found, taken }
            })
            .collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
pub struct MoveSite {
    name: String,
    path: String,
    database: Option<String>,
    server: Option<DbServer>,
}

#[derive(Serialize, Default)]
pub struct MoveResult {
    /// Domains of the sites added.
    added: Vec<String>,
    /// Databases copied, with their check.
    databases: Vec<MovedDatabase>,
    /// What didn't work, one line each.
    problems: Vec<String>,
}

/// Adds the picked sites where they are and copies their databases.
#[tauri::command]
pub async fn movein_bring(app: AppHandle, sites: Vec<MoveSite>) -> CmdResult<MoveResult> {
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        let settings = Settings::load().map_err(err)?;
        let mut result = MoveResult::default();
        let mut store = SiteStore::load().map_err(err)?;
        // Databases go per server, so each server is started once.
        let mut wanted: Vec<(DbServer, Vec<String>)> = Vec::new();
        for site in &sites {
            let path = std::path::PathBuf::from(&site.path);
            let name = movein::site_name(&site.name);
            let runtime = match crate::parse_runtime("Auto", &path, &settings) {
                Ok(r) => r,
                Err(e) => {
                    result.problems.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let added = store.add(Site {
                name: name.clone(),
                tld: settings.tld.clone(),
                path,
                runtime,
                https: true,
                dev_server: false,
                settings: Default::default(),
            });
            match added {
                Ok(_) => {
                    result
                        .added
                        .push(stackyard_core::domain::site_domain(&name, &settings.tld));
                }
                Err(e) => {
                    result.problems.push(format!("{name}: {e}"));
                    continue;
                }
            }
            if let (Some(db), Some(server)) = (&site.database, &site.server) {
                match wanted.iter_mut().find(|(s, _)| s == server) {
                    Some((_, list)) if !list.contains(db) => list.push(db.clone()),
                    Some(_) => {}
                    None => wanted.push((server.clone(), vec![db.clone()])),
                }
            }
        }
        store.save().map_err(err)?;
        for (server, databases) in wanted {
            let mut report = |db: &str| {
                let _ = worker.emit("movein-progress", db.to_string());
            };
            match movein::move_databases(&home, &server, &databases, &mut report) {
                Ok(list) => {
                    for (db, moved) in databases.iter().zip(list) {
                        match moved {
                            Ok(m) => {
                                for (table, before, after) in &m.mismatched {
                                    result.problems.push(format!(
                                        "{}: table {table} has {after} rows, {before} before the copy",
                                        m.name
                                    ));
                                }
                                result.databases.push(m);
                            }
                            Err(e) => result.problems.push(format!("database {db}: {e}")),
                        }
                    }
                }
                Err(e) => result
                    .problems
                    .push(format!("databases {}: {e}", databases.join(", "))),
            }
        }
        Ok::<_, String>(result)
    })
    .await
    .map_err(|e| e.to_string())??;
    sites_changed(&app);
    Ok(result)
}
