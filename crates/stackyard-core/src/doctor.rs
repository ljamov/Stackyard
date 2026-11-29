//! Fix problems: one pass over what usually goes wrong (the web server,
//! services that stopped, system setup for local names, sites whose PHP or
//! database is missing, free disk space, huge WordPress debug logs) with a
//! safe fix offered where there is one. Used by the Fix problems button on
//! Home and by `stackyard doctor`.

use std::net::ToSocketAddrs;
use std::path::Path;

use serde::Serialize;

use crate::catalog::{self, RuntimeKind, SERVICES};
use crate::engine::Engine;
use crate::install::Step;
use crate::runtimes::RuntimeManager;
use crate::services::ServiceManager;
use crate::settings::Settings;
use crate::supervisor::ProcessState;
use crate::web::{Backend, ServedSite};
use crate::{paths, sitedb, wordpress, Error, Result};

/// Below this much free space, downloads, backups and databases fail.
const LOW_DISK: u64 = 2 * 1024 * 1024 * 1024;
const VERY_LOW_DISK: u64 = 500 * 1024 * 1024;
/// A debug log this big is written to on every page and slows the site.
const BIG_LOG: u64 = 100 * 1024 * 1024;
/// Name lookups are quick, but a long site list shouldn't make the check slow.
const MAX_NAME_CHECKS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fix {
    /// Passed back to [`fix`], e.g. `start:caddy`, `install-php:8.4`,
    /// `clear-log:shop.stack`, or `system-setup` (the app shows the
    /// system's password prompt for that one).
    pub id: String,
    /// What the button says.
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// What was checked: `web`, `services`, `setup`, `names`, `php`,
    /// `databases`, `folders`, `disk`, `logs`.
    pub area: &'static str,
    pub level: Level,
    pub title: String,
    pub detail: String,
    pub fix: Option<Fix>,
}

impl Check {
    fn ok(area: &'static str, title: impl Into<String>) -> Self {
        Self {
            area,
            level: Level::Ok,
            title: title.into(),
            detail: String::new(),
            fix: None,
        }
    }

    fn problem(
        area: &'static str,
        level: Level,
        title: impl Into<String>,
        detail: impl Into<String>,
        fix: Option<(String, &str)>,
    ) -> Self {
        Self {
            area,
            level,
            title: title.into(),
            detail: detail.into(),
            fix: fix.map(|(id, label)| Fix {
                id,
                label: label.into(),
            }),
        }
    }
}

/// Runs every check. `state` says how each service is doing (from the
/// engine, or from the running app for the CLI).
pub fn check(home: &Path, state: &dyn Fn(&str) -> ProcessState) -> Vec<Check> {
    let settings = Settings::load_from(&home.join("settings.toml")).unwrap_or_default();
    let manager = ServiceManager::new(home);
    let sites = manager.user_sites().unwrap_or_default();
    let mut checks = Vec::new();
    checks.push(web_server(home, &manager, &settings, state));
    checks.extend(stopped_services(home, &manager, &settings, state));
    checks.extend(system_setup(&manager, &sites));
    checks.extend(php_versions(&sites));
    checks.extend(databases(home, &sites, state));
    checks.extend(folders(&sites));
    checks.push(disk(home, &settings));
    checks.extend(debug_logs(&sites));
    checks
}

fn web_server(
    home: &Path,
    manager: &ServiceManager,
    settings: &Settings,
    state: &dyn Fn(&str) -> ProcessState,
) -> Check {
    const AREA: &str = "web";
    if !settings.module_enabled("caddy") {
        return Check::problem(
            AREA,
            Level::Warn,
            "The web server is switched off",
            "Sites open only once the Caddy module is on (Settings › Modules).",
            None,
        );
    }
    if manager.get("caddy").is_none() {
        return Check::problem(
            AREA,
            Level::Fail,
            "The web server is not installed",
            "Sites need Caddy to open in the browser.",
            Some(("install:caddy".into(), "Install Caddy")),
        );
    }
    match state("caddy") {
        ProcessState::Running { .. } => Check::ok(AREA, "The web server is running"),
        ProcessState::Crashed { .. } => Check::problem(
            AREA,
            Level::Fail,
            "The web server stopped by a problem",
            last_log_line(home, "caddy"),
            Some(("start:caddy".into(), "Start it again")),
        ),
        _ => Check::problem(
            AREA,
            Level::Warn,
            "The web server is stopped",
            "Sites don't open until it runs.",
            Some(("start:caddy".into(), "Start the web server")),
        ),
    }
}

fn stopped_services(
    home: &Path,
    manager: &ServiceManager,
    settings: &Settings,
    state: &dyn Fn(&str) -> ProcessState,
) -> Vec<Check> {
    let crashed: Vec<Check> = SERVICES
        .iter()
        .filter(|def| def.id != "caddy" && settings.module_enabled(def.id))
        .filter(|def| manager.get(def.id).is_some())
        .filter(|def| matches!(state(def.id), ProcessState::Crashed { .. }))
        .map(|def| {
            Check::problem(
                "services",
                Level::Fail,
                format!("{} stopped by a problem", def.name),
                last_log_line(home, def.id),
                Some((format!("start:{}", def.id), "Start it again")),
            )
        })
        .collect();
    if crashed.is_empty() {
        vec![Check::ok("services", "No service stopped by a problem")]
    } else {
        crashed
    }
}

fn system_setup(manager: &ServiceManager, sites: &[ServedSite]) -> Vec<Check> {
    let mut checks = Vec::new();
    match manager.system_status() {
        Ok((_, status)) if !status.needed.is_empty() => checks.push(Check::problem(
            "setup",
            Level::Fail,
            "Local names and HTTPS need setting up",
            status.needed.join("; "),
            Some(("system-setup".into(), "Set up now")),
        )),
        Ok(_) => checks.push(Check::ok("setup", "Local names and HTTPS are set up")),
        Err(e) => checks.push(Check::problem(
            "setup",
            Level::Warn,
            "Could not read the system setup",
            e.to_string(),
            None,
        )),
    }
    let failing: Vec<String> = sites
        .iter()
        .filter(|s| !s.site.settings.no_address)
        .take(MAX_NAME_CHECKS)
        .map(ServedSite::domain)
        .filter(|domain| !points_here(domain))
        .collect();
    if failing.is_empty() {
        if !sites.is_empty() {
            checks.push(Check::ok(
                "names",
                "Every site's name points to this computer",
            ));
        }
    } else {
        checks.push(Check::problem(
            "names",
            Level::Fail,
            format!(
                "{} site name(s) don't point to this computer",
                failing.len()
            ),
            failing.join(", "),
            Some(("system-setup".into(), "Set up names again")),
        ));
    }
    checks
}

/// Whether the name is answered with this computer's own address.
fn points_here(domain: &str) -> bool {
    (domain, 443)
        .to_socket_addrs()
        .map(|mut addrs| addrs.any(|a| a.ip().is_loopback()))
        .unwrap_or(false)
}

fn php_versions(sites: &[ServedSite]) -> Vec<Check> {
    let mut missing: Vec<(String, Vec<String>)> = Vec::new();
    for site in sites {
        if let Backend::Php {
            version,
            installed: false,
            ..
        } = &site.backend
        {
            match missing.iter_mut().find(|(v, _)| v == version) {
                Some((_, list)) => list.push(site.domain()),
                None => missing.push((version.clone(), vec![site.domain()])),
            }
        }
    }
    if missing.is_empty() {
        let any = sites
            .iter()
            .any(|s| matches!(s.backend, Backend::Php { .. }));
        return any
            .then(|| Check::ok("php", "Every PHP version the sites use is installed"))
            .into_iter()
            .collect();
    }
    missing
        .into_iter()
        .map(|(version, list)| {
            Check::problem(
                "php",
                Level::Fail,
                format!("PHP {version} is not installed"),
                format!("Used by {}", list.join(", ")),
                Some((format!("install-php:{version}"), "Install it")),
            )
        })
        .collect()
}

fn databases(
    home: &Path,
    sites: &[ServedSite],
    state: &dyn Fn(&str) -> ProcessState,
) -> Vec<Check> {
    let up = |id: &str| state(id).is_up();
    sites
        .iter()
        .filter_map(|served| {
            let status = sitedb::status(home, &served.site, &up)?;
            if status.service.is_none() {
                Some(Check::problem(
                    "databases",
                    Level::Warn,
                    format!("{} has no database server", served.domain()),
                    format!(
                        "No installed MySQL or MariaDB has the database {}. Install one on the Services screen, or import the site's database.",
                        status.database
                    ),
                    None,
                ))
            } else if !status.found {
                Some(Check::problem(
                    "databases",
                    Level::Warn,
                    format!("{}'s database is missing", served.domain()),
                    format!(
                        "{} has no database named {}; the site shows a database error.",
                        status.service_name.unwrap_or_default(),
                        status.database
                    ),
                    None,
                ))
            } else {
                None
            }
        })
        .collect()
}

fn folders(sites: &[ServedSite]) -> Vec<Check> {
    sites
        .iter()
        .filter(|s| !s.site.path.is_dir())
        .map(|s| {
            Check::problem(
                "folders",
                Level::Warn,
                format!("{}'s folder is missing", s.domain()),
                format!(
                    "{} is not there any more (a drive not connected, or moved). Change the folder or remove the site on its page.",
                    s.site.path.display()
                ),
                None,
            )
        })
        .collect()
}

fn disk(home: &Path, settings: &Settings) -> Check {
    let mut worst: Option<(u64, String)> = None;
    for place in [home.to_path_buf(), settings.sites_folder(home)] {
        if let Some(free) = paths::free_space(&place) {
            if worst.as_ref().is_none_or(|(w, _)| free < *w) {
                worst = Some((free, place.display().to_string()));
            }
        }
    }
    match worst {
        Some((free, place)) if free < VERY_LOW_DISK => Check::problem(
            "disk",
            Level::Fail,
            "The disk is almost full",
            format!("{} free where {place} is", size(free)),
            Some(("cleanup".into(), "Open Clean up")),
        ),
        Some((free, place)) if free < LOW_DISK => Check::problem(
            "disk",
            Level::Warn,
            "Little free disk space",
            format!("{} free where {place} is", size(free)),
            Some(("cleanup".into(), "Open Clean up")),
        ),
        Some((free, _)) => Check::ok("disk", format!("{} free on the disk", size(free))),
        None => Check::ok("disk", "Free disk space unknown"),
    }
}

fn debug_logs(sites: &[ServedSite]) -> Vec<Check> {
    sites
        .iter()
        .filter_map(|served| {
            let wp = wordpress::WpSite::open(&served.site).ok()?;
            let file = wordpress::log_file(&wp);
            let len = std::fs::metadata(&file).ok()?.len();
            (len >= BIG_LOG).then(|| {
                Check::problem(
                    "logs",
                    Level::Warn,
                    format!("{}'s debug log is {}", served.domain(), size(len)),
                    "WordPress adds to it on every page, which slows the site down. Emptying it is safe; turn off debug logging on the WordPress tab if you don't need it.".to_string(),
                    Some((format!("clear-log:{}", served.domain()), "Empty the log")),
                )
            })
        })
        .collect()
}

fn last_log_line(home: &Path, id: &str) -> String {
    crate::supervisor::log_file(home, id)
        .ok()
        .and_then(|file| crate::supervisor::tail_file(&file, 20).ok())
        .and_then(|lines| {
            lines
                .into_iter()
                .rev()
                .find(|l| !l.trim().is_empty() && !l.starts_with("--- Stackyard"))
        })
        .map(|l| format!("Last log line: {}", l.trim()))
        .unwrap_or_else(|| "See its log for why.".into())
}

fn size(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{:.0} MB", b / (1024.0 * 1024.0))
    }
}

/// Runs a fix from a check. `system-setup` and `cleanup` are done by the
/// app (they need the password prompt or a screen) and are refused here.
pub fn fix(home: &Path, engine: &Engine, id: &str) -> Result<String> {
    let (what, arg) = id.split_once(':').unwrap_or((id, ""));
    match what {
        "start" => {
            catalog::service(arg).ok_or_else(|| Error::UnknownProcess(arg.into()))?;
            if engine.state(arg) != ProcessState::Stopped {
                engine.stop(arg)?;
            }
            engine.start(arg)?;
            Ok(format!("Started {arg}"))
        }
        "install" => {
            let def = catalog::service(arg).ok_or_else(|| Error::UnknownProcess(arg.into()))?;
            engine.manager().install(def.id, &mut |_: Step| {})?;
            engine.start(def.id)?;
            Ok(format!("Installed and started {}", def.name))
        }
        "install-php" => {
            if !catalog::runtime(RuntimeKind::Php).offers(arg) {
                return Err(Error::UnknownProcess(format!("PHP {arg}")));
            }
            RuntimeManager::new(home).install(RuntimeKind::Php, arg, &mut |_: Step| {})?;
            if engine.state("caddy").is_up() {
                engine.restart_web()?;
            }
            Ok(format!("Installed PHP {arg}"))
        }
        "clear-log" => {
            let served = engine
                .manager()
                .user_sites()?
                .into_iter()
                .find(|s| s.domain() == arg)
                .ok_or_else(|| Error::SiteNotFound(arg.into()))?;
            let wp = wordpress::WpSite::open(&served.site)?;
            wordpress::clear_log(&wp)?;
            Ok(format!("Emptied {}'s debug log", arg))
        }
        _ => Err(Error::UnknownProcess(id.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_home_reports_the_missing_web_server() {
        let home = crate::testutil::tempdir();
        let checks = check(&home, &|_| ProcessState::Stopped);
        let web = checks.iter().find(|c| c.area == "web").unwrap();
        assert_eq!(web.level, Level::Fail);
        assert_eq!(web.fix.as_ref().unwrap().id, "install:caddy");
        assert!(checks.iter().any(|c| c.area == "disk"));
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(size(200 * 1024 * 1024), "200 MB");
    }

    #[test]
    fn unknown_fixes_are_refused() {
        let home = crate::testutil::tempdir();
        let engine = Engine::for_tests(&home);
        assert!(fix(&home, &engine, "rm:-rf").is_err());
        assert!(fix(&home, &engine, "install-php:1.0").is_err());
        assert!(fix(&home, &engine, "start:nope").is_err());
    }
}
