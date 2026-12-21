//! A site's AGENTS.md for AI coding tools, and the requests noted beside
//! its preview (see `stackyard_core::agents`).

use stackyard_core::agents::{self, Facts, Request};
use stackyard_core::catalog;
use stackyard_core::databases::Client as DbClient;
use stackyard_core::detect;
use stackyard_core::services::{self, ServiceManager};
use stackyard_core::settings::Settings;
use stackyard_core::sitepack;
use stackyard_core::sites::Site;

use crate::sitetools::find_site;
use crate::{err, CmdResult};

fn require(module: &str) -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module(module))
        .map_err(err)
}

fn runtime_label(site: &Site) -> String {
    match (site.runtime.kind(), site.runtime.version()) {
        (Some(kind), Some(version)) => format!("{} {version}", catalog::runtime(kind).name),
        (Some(kind), None) => catalog::runtime(kind).name.to_string(),
        _ => "Static files".to_string(),
    }
}

fn facts(site: &Site) -> Facts {
    let manager = ServiceManager::open();
    let home = manager.home().to_owned();
    let found = detect::detect(&site.path);
    let database = sitepack::site_database(site).map(|db| {
        let id = if db.server == "postgres" {
            "postgres".to_string()
        } else {
            DbClient::open(&home)
                .map(|c| c.id().to_string())
                .unwrap_or_else(|_| "mysql".into())
        };
        let (server, port) = catalog::service(&id)
            .map(|def| (def.name.to_string(), services::port(&home, def)))
            .unwrap_or_else(|| ("MySQL".into(), 3306));
        (db.name, server, port)
    });
    let mail = manager
        .get("mailpit")
        .and(catalog::service("mailpit"))
        .and_then(|def| services::web_page(&home, def));
    Facts {
        url: site.url(),
        runtime: runtime_label(site),
        framework: found.framework.map(str::to_string),
        root: site
            .settings
            .root
            .clone()
            .unwrap_or_else(|| found.root.to_string_lossy().replace('\\', "/")),
        database,
        mail,
        wordpress: site.path.join("wp-load.php").is_file()
            || site.path.join("web/wp/wp-load.php").is_file(),
        rules: Some(agents::load_rules(&home)),
    }
}

/// Writes or updates Stackyard's part of the site's AGENTS.md and returns
/// the file's path.
#[tauri::command]
pub async fn agents_write(domain: String) -> CmdResult<String> {
    require("ai")?;
    let (site, _) = find_site(&domain)?;
    tauri::async_runtime::spawn_blocking(move || {
        agents::write(&site, &facts(&site))
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The user's own rules for every project.
#[tauri::command]
pub async fn ai_rules() -> CmdResult<String> {
    Ok(agents::load_rules(ServiceManager::open().home()))
}

/// Saves the rules for every project. With `apply`, writes or updates
/// AGENTS.md (and the CLAUDE.md line that loads it) in every site, else
/// only in the sites that already have Stackyard's part. Returns how many
/// sites were written.
#[tauri::command]
pub async fn ai_rules_save(text: String, apply: bool) -> CmdResult<u32> {
    require("ai")?;
    tauri::async_runtime::spawn_blocking(move || {
        let manager = ServiceManager::open();
        agents::save_rules(manager.home(), &text).map_err(err)?;
        let mut written = 0;
        for s in manager.user_sites().map_err(err)? {
            let site = s.site;
            if (apply || agents::has_section(&site.path)) && site.path.is_dir() {
                agents::write(&site, &facts(&site)).map_err(err)?;
                written += 1;
            }
        }
        Ok(written)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
pub struct PreviewNotes {
    requests: Vec<Request>,
    /// Whether AGENTS.md has Stackyard's part.
    agents: bool,
    /// The open requests as a prompt for an AI tool.
    prompt: String,
}

fn notes(site: &Site, requests: Vec<Request>) -> PreviewNotes {
    PreviewNotes {
        agents: agents::has_section(&site.path),
        prompt: agents::prompt(site, &requests),
        requests,
    }
}

#[tauri::command]
pub async fn preview_notes(domain: String) -> CmdResult<PreviewNotes> {
    require("sitechecks")?;
    let (site, _) = find_site(&domain)?;
    let list = agents::requests(&site.path);
    Ok(notes(&site, list))
}

#[tauri::command]
pub fn preview_notes_save(domain: String, requests: Vec<Request>) -> CmdResult<PreviewNotes> {
    require("sitechecks")?;
    let (site, _) = find_site(&domain)?;
    agents::save_requests(&site.path, &requests).map_err(err)?;
    Ok(notes(&site, agents::requests(&site.path)))
}
