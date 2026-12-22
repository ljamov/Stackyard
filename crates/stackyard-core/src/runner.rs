//! Stackyard on a Linux server ("own server"): the same remote link the
//! desktop app uses for Pro remote access, run by `stackyard runner` as a
//! systemd service. The phone page and AI apps then reach the server
//! through Stackyard Cloud, as they reach a PC, with nothing opened on the
//! server but the web ports.
//!
//! On a server the web server, PHP and databases are the system's own
//! packages run by systemd (set up by `deploy/server/install.sh`), so
//! services here are systemd units, and websites are Caddy site files in
//! [`SITES_DIR`], one per domain, that the main Caddyfile imports.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use serde_json::{json, Value};

use crate::{cloudlink, Error, Result};

/// Where `stackyard server site add` writes one Caddy file per website.
pub const SITES_DIR: &str = "/etc/caddy/sites";

/// Where websites' files go unless another folder is given.
pub const WEB_ROOT: &str = "/var/www";

/// Units shown as services, by the start of their name.
const UNIT_PREFIXES: &[(&str, &str)] = &[
    ("caddy", "Caddy"),
    ("mariadb", "MariaDB"),
    ("mysql", "MySQL"),
    ("php", "PHP"),
    ("redis", "Redis"),
    ("valkey", "Valkey"),
    ("postgresql", "PostgreSQL"),
];

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Unit {
    /// The systemd unit without `.service`, e.g. `php8.3-fpm`.
    pub id: String,
    pub name: String,
    /// `running`, `stopped` or `crashed`, as the phone page shows them.
    pub state: String,
}

/// A friendly name for a unit: `php8.3-fpm` is "PHP 8.3".
fn unit_name(id: &str) -> Option<String> {
    let (prefix, name) = UNIT_PREFIXES.iter().find(|(p, _)| id.starts_with(p))?;
    if *prefix == "php" {
        let version: String = id[3..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if !id.ends_with("-fpm") {
            return None;
        }
        return Some(if version.is_empty() {
            "PHP".into()
        } else {
            format!("PHP {version}")
        });
    }
    Some(name.to_string())
}

/// Reads `systemctl list-units` lines: unit, load, active, sub, description.
fn parse_units(text: &str) -> Vec<Unit> {
    let mut units: Vec<Unit> = text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let mut unit = parts.next()?;
            // A failed unit's line starts with a bullet.
            if unit == "●" || unit == "*" {
                unit = parts.next()?;
            }
            let id = unit.strip_suffix(".service")?;
            let _load = parts.next()?;
            let active = parts.next()?;
            let name = unit_name(id)?;
            let state = match active {
                "active" | "reloading" | "activating" => "running",
                "failed" => "crashed",
                _ => "stopped",
            };
            Some(Unit {
                id: id.to_string(),
                name,
                state: state.into(),
            })
        })
        .collect();
    units.sort_by(|a, b| a.id.cmp(&b.id));
    units.dedup_by(|a, b| a.id == b.id);
    units
}

/// The server's web, PHP and database services.
pub fn units() -> Vec<Unit> {
    let out = Command::new("systemctl")
        .args([
            "list-units",
            "--type=service",
            "--all",
            "--no-legend",
            "--plain",
        ])
        .output();
    match out {
        Ok(out) => parse_units(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Vec::new(),
    }
}

fn known_unit(id: &str) -> Result<()> {
    if units().iter().any(|u| u.id == id) {
        Ok(())
    } else {
        Err(Error::Setup(format!(
            "No service called {id} on this server."
        )))
    }
}

fn systemctl(verb: &str, id: &str) -> Result<()> {
    let out = Command::new("systemctl")
        .args([verb, &format!("{id}.service")])
        .output()
        .map_err(|e| Error::Setup(format!("Could not run systemctl: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Setup(format!(
            "systemctl {verb} {id} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// Free disk space, memory and load, for the phone page's Server section.
fn machine() -> Value {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let load = read("/proc/loadavg")
        .split_whitespace()
        .next()
        .and_then(|l| l.parse::<f64>().ok());
    let meminfo = read("/proc/meminfo");
    let kb = |key: &str| {
        meminfo
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let uptime = read("/proc/uptime")
        .split_whitespace()
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|s| s as u64);
    let disk = Command::new("df")
        .args(["--output=avail,size", "-B1", "/"])
        .output()
        .ok()
        .and_then(|o| {
            let text = String::from_utf8_lossy(&o.stdout).to_string();
            let line = text.lines().nth(1)?.to_string();
            let mut it = line.split_whitespace();
            Some((
                it.next()?.parse::<u64>().ok()?,
                it.next()?.parse::<u64>().ok()?,
            ))
        });
    json!({
        "host": std::fs::read_to_string("/etc/hostname").unwrap_or_default().trim(),
        "load": load,
        "memory_total": kb("MemTotal:").map(|k| k * 1024),
        "memory_free": kb("MemAvailable:").map(|k| k * 1024),
        "disk_free": disk.map(|d| d.0),
        "disk_total": disk.map(|d| d.1),
        "uptime": uptime,
        "sites": sites().iter().map(|s| json!({ "domain": s.domain, "php": s.php })).collect::<Vec<_>>(),
    })
}

/// Answers the phone page for a server: the same actions a PC answers,
/// with systemd units for services.
pub fn answer(action: &str, args: &Value) -> std::result::Result<Value, String> {
    let id = || {
        args["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "Missing id.".to_string())
    };
    let done = |r: Result<()>| r.map(|_| Value::Null).map_err(|e| e.to_string());
    match action {
        "status" => Ok(json!({
            "services": units(),
            "watch": [],
            "approvals": [],
            "agents": [],
            "server": machine(),
        })),
        "service_start" => {
            let id = id()?;
            done(known_unit(&id).and_then(|_| systemctl("start", &id)))
        }
        "service_stop" => {
            let id = id()?;
            done(known_unit(&id).and_then(|_| systemctl("stop", &id)))
        }
        "start_all" | "stop_all" => {
            let verb = if action == "start_all" {
                "start"
            } else {
                "stop"
            };
            let mut failed = Vec::new();
            for unit in units() {
                // Stopping Caddy from the phone would cut off every website;
                // it stays up for Stop all.
                if verb == "stop" && unit.id.starts_with("caddy") {
                    continue;
                }
                if let Err(e) = systemctl(verb, &unit.id) {
                    failed.push(e.to_string());
                }
            }
            if failed.is_empty() {
                Ok(Value::Null)
            } else {
                Err(failed.join("\n"))
            }
        }
        _ => Err(format!("A server can't do {action} yet.")),
    }
}

/// Keeps the server connected to Stackyard Cloud until the process ends.
pub fn run(home: &Path, program: &Path, version: &str) -> Result<()> {
    crate::licence::require(home, "remote", "Own server")?;
    let name = std::fs::read_to_string("/etc/hostname")
        .map(|h| h.trim().to_string())
        .unwrap_or_else(|_| "server".into());
    let link = cloudlink::start(
        home,
        program,
        &format!("{name} (server)"),
        version,
        std::sync::Arc::new(answer),
    );
    let mut last = None;
    loop {
        let state = link.state();
        if last.as_ref() != Some(&state) {
            match (&state.connected, &state.error) {
                (true, _) => println!("Connected to Stackyard Cloud."),
                (false, Some(e)) => println!("Not connected: {e}. Trying again soon."),
                (false, None) => println!("Connecting to Stackyard Cloud..."),
            }
            last = Some(state);
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// One website on the server.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ServerSite {
    pub domain: String,
    pub root: PathBuf,
    /// The PHP version it runs on, or none for a static site.
    pub php: Option<String>,
}

/// Domains a website can use: letters, digits, dots and dashes.
pub fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.contains('.')
        && !domain.starts_with(['.', '-'])
        && !domain.ends_with(['.', '-'])
        && !domain.contains("..")
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// The Caddy file for a website: HTTPS is automatic once the domain points
/// at the server. A `www.` name sends visitors to the bare domain.
pub fn site_file(site: &ServerSite) -> String {
    let root = site.root.display();
    let mut text = format!(
        "# Written by stackyard server site add\n{domain} {{\n\troot * {root}\n\tencode zstd gzip\n",
        domain = site.domain
    );
    if let Some(version) = &site.php {
        text.push_str(&format!(
            "\tphp_fastcgi unix//run/php/php{version}-fpm.sock\n"
        ));
    }
    text.push_str("\tfile_server\n\tlog {\n\t\toutput file /var/log/caddy/");
    text.push_str(&site.domain);
    text.push_str(".log\n\t}\n}\n");
    if !site.domain.starts_with("www.") {
        text.push_str(&format!(
            "www.{d} {{\n\tredir https://{d}{{uri}} permanent\n}}\n",
            d = site.domain
        ));
    }
    text
}

/// Reads a site back from its Caddy file.
fn parse_site(domain: &str, text: &str) -> ServerSite {
    let mut root = PathBuf::from(WEB_ROOT).join(domain);
    let mut php = None;
    for line in text.lines().map(str::trim) {
        if let Some(r) = line.strip_prefix("root * ") {
            root = PathBuf::from(r.trim());
        }
        if let Some(sock) = line.strip_prefix("php_fastcgi unix//run/php/php") {
            php = sock.strip_suffix("-fpm.sock").map(str::to_string);
        }
    }
    ServerSite {
        domain: domain.to_string(),
        root,
        php,
    }
}

fn sites_in(dir: &Path) -> Vec<ServerSite> {
    let mut sites: Vec<ServerSite> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let domain = path
                .file_name()?
                .to_str()?
                .strip_suffix(".caddy")?
                .to_string();
            Some(parse_site(&domain, &std::fs::read_to_string(&path).ok()?))
        })
        .collect();
    sites.sort_by(|a, b| a.domain.cmp(&b.domain));
    sites
}

/// Websites on this server.
pub fn sites() -> Vec<ServerSite> {
    sites_in(Path::new(SITES_DIR))
}

/// PHP versions with a running FPM socket, newest first.
pub fn php_versions() -> Vec<String> {
    let mut versions: Vec<String> = std::fs::read_dir("/run/php")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            Some(
                name.strip_prefix("php")?
                    .strip_suffix("-fpm.sock")?
                    .to_string(),
            )
        })
        .collect();
    versions.sort_by(|a, b| b.cmp(a));
    versions
}

fn reload_caddy() -> Result<()> {
    systemctl("reload", "caddy")
}

/// Adds a website: its folder (with a placeholder page when empty) and its
/// Caddy file, then reloads Caddy, which gets the certificate.
pub fn add_site(domain: &str, root: Option<&Path>, php: Option<&str>) -> Result<ServerSite> {
    add_site_in(Path::new(SITES_DIR), domain, root, php)?;
    reload_caddy()?;
    let domain = domain.trim().to_ascii_lowercase();
    sites()
        .into_iter()
        .find(|s| s.domain == domain)
        .ok_or_else(|| Error::Setup(format!("{domain} was not saved.")))
}

fn add_site_in(dir: &Path, domain: &str, root: Option<&Path>, php: Option<&str>) -> Result<()> {
    let domain = domain.trim().to_ascii_lowercase();
    if !valid_domain(&domain) {
        return Err(Error::Setup(format!("{domain} is not a domain name.")));
    }
    let file = dir.join(format!("{domain}.caddy"));
    if file.exists() {
        return Err(Error::Setup(format!("{domain} is already on this server.")));
    }
    if let Some(v) = php {
        if !v.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(Error::Setup(format!("{v} is not a PHP version.")));
        }
    }
    let root = root
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(WEB_ROOT).join(&domain));
    std::fs::create_dir_all(&root).map_err(|source| Error::Io {
        path: root.clone(),
        source,
    })?;
    let empty = std::fs::read_dir(&root)
        .map(|mut d| d.next().is_none())
        .unwrap_or(false);
    if empty {
        let _ = std::fs::write(
            root.join("index.html"),
            format!(
                "<!doctype html><title>{domain}</title><p>{domain} is ready on Stackyard.</p>\n"
            ),
        );
    }
    std::fs::create_dir_all(dir).map_err(|source| Error::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let site = ServerSite {
        domain: domain.clone(),
        root,
        php: php.map(str::to_string),
    };
    std::fs::write(&file, site_file(&site)).map_err(|source| Error::Io { path: file, source })
}

/// Takes a website off the server; its files stay.
pub fn remove_site(domain: &str) -> Result<()> {
    let file = Path::new(SITES_DIR).join(format!("{}.caddy", domain.trim()));
    if !valid_domain(domain.trim()) || !file.exists() {
        return Err(Error::Setup(format!("{domain} is not on this server.")));
    }
    std::fs::remove_file(&file).map_err(|source| Error::Io { path: file, source })?;
    reload_caddy()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_come_from_systemctl_lines() {
        let text = "caddy.service loaded active running Caddy\n\
                    ● mariadb.service loaded failed failed MariaDB 10.11 database server\n\
                    php8.3-fpm.service loaded inactive dead The PHP 8.3 FastCGI Process Manager\n\
                    phpsessionclean.service loaded inactive dead Clean php session files\n\
                    ssh.service loaded active running OpenBSD Secure Shell server\n";
        let units = parse_units(text);
        assert_eq!(
            units,
            vec![
                Unit {
                    id: "caddy".into(),
                    name: "Caddy".into(),
                    state: "running".into()
                },
                Unit {
                    id: "mariadb".into(),
                    name: "MariaDB".into(),
                    state: "crashed".into()
                },
                Unit {
                    id: "php8.3-fpm".into(),
                    name: "PHP 8.3".into(),
                    state: "stopped".into()
                },
            ]
        );
    }

    #[test]
    fn domains_are_checked() {
        assert!(valid_domain("example.com"));
        assert!(valid_domain("shop.example.co.uk"));
        assert!(!valid_domain("localhost"));
        assert!(!valid_domain("../etc/passwd"));
        assert!(!valid_domain("a b.com"));
        assert!(!valid_domain("-x.com"));
    }

    #[test]
    fn a_site_is_written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("stackyard-runner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sites = dir.join("sites");
        let root = dir.join("www").join("example.com");
        add_site_in(&sites, "Example.com", Some(&root), Some("8.3")).unwrap();
        let text = std::fs::read_to_string(sites.join("example.com.caddy")).unwrap();
        assert!(text.contains("php_fastcgi unix//run/php/php8.3-fpm.sock"));
        assert!(text.contains("www.example.com {"));
        assert!(root.join("index.html").exists());
        assert_eq!(
            sites_in(&sites),
            vec![ServerSite {
                domain: "example.com".into(),
                root: root.clone(),
                php: Some("8.3".into())
            }]
        );
        assert!(add_site_in(&sites, "example.com", Some(&root), None).is_err());
        assert!(add_site_in(&sites, "bad.com", Some(&root), Some("8;rm")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
