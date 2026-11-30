//! A site's cache in Redis, switched with one click (see
//! `stackyard_core::sitecache`).

use std::sync::Arc;

use stackyard_core::catalog;
use stackyard_core::engine::Engine;
use stackyard_core::services;
use stackyard_core::sitecache::{self, CacheStatus};
use stackyard_core::sites::Site;
use stackyard_core::supervisor::ProcessState;
use tauri::{AppHandle, Manager};

use crate::sitetools::find_site;
use crate::{err, CmdResult};

#[derive(serde::Serialize)]
pub struct SiteCache {
    #[serde(flatten)]
    status: CacheStatus,
    redis_installed: bool,
    redis_running: bool,
    port: u16,
}

fn view(engine: &Engine, site: &Site) -> SiteCache {
    let manager = engine.manager();
    let def = catalog::service("redis").expect("redis is in the catalog");
    let port = services::port(manager.home(), def);
    SiteCache {
        status: sitecache::status(site, port),
        redis_installed: manager.get("redis").is_some(),
        redis_running: matches!(
            engine.state("redis"),
            ProcessState::Running { .. } | ProcessState::Sleeping
        ),
        port,
    }
}

#[tauri::command]
pub async fn site_cache(app: AppHandle, domain: String) -> CmdResult<SiteCache> {
    let (site, _) = find_site(&domain)?;
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || Ok(view(&engine, &site)))
        .await
        .map_err(|e| e.to_string())?
}

/// Switches the site's cache to Redis or back. Redis is started first when
/// it is installed and stopped.
#[tauri::command]
pub async fn site_cache_set(app: AppHandle, domain: String, on: bool) -> CmdResult<SiteCache> {
    let (site, _) = find_site(&domain)?;
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let current = view(&engine, &site);
        if on && !current.redis_installed {
            return Err("install Redis in Services first".to_string());
        }
        if on && !current.redis_running {
            engine.start("redis").map_err(err)?;
        }
        sitecache::set(engine.manager().home(), &site, current.port, on).map_err(err)?;
        Ok(view(&engine, &site))
    })
    .await
    .map_err(|e| e.to_string())?
}
