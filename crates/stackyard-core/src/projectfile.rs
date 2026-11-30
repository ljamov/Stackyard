//! `stackyard.toml`: a project's Stackyard settings kept in its own folder,
//! so they travel with the code (Git) and a teammate gets the same setup:
//! runtime version, served folder, HTTPS, variables, PHP values, start
//! command, background workers, the database and the services it uses.
//!
//! ```toml
//! [versions]
//! php = "8.4"
//!
//! root = "public"
//! services = ["mysql", "redis"]
//!
//! [env]
//! APP_ENV = "local"
//!
//! [[workers]]
//! name = "Queue"
//! command = "php artisan queue:work"
//! auto_start = true
//! ```
//!
//! Stackyard reads it when the folder is added as a site and when the user
//! applies it; it is written only when the user saves it. Variables that
//! look like secrets are left out when saving.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sites::{Site, SiteDatabase};
use crate::workers::Worker;
use crate::{Error, Result};

pub const FILE: &str = "stackyard.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFile {
    /// Served folder inside the project, e.g. `public`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub https: Option<bool>,
    /// Run in the project folder while the web server runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// MySQL/MariaDB database name that goes with the site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Services to start with the site, e.g. `mysql`, `redis`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<String>,
    /// Runtime versions by runtime id: `php`, `node`, `python`, `go`, `java`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// `php.ini` values for this site.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub php: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<Worker>,
}

pub fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The project's file, `None` when it has none.
pub fn read(folder: &Path) -> Result<Option<ProjectFile>> {
    let file = path(folder);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(Error::Io { path: file, source }),
    };
    toml::from_str(&text)
        .map(Some)
        .map_err(|e| Error::Shell(format!("{FILE} can't be read: {}", e.message())))
}

/// A variable name that probably holds a password or key.
fn secret(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    [
        "PASSWORD",
        "PASS",
        "SECRET",
        "TOKEN",
        "KEY",
        "PRIVATE",
        "CREDENTIAL",
        "AUTH",
    ]
    .iter()
    .any(|w| n.split('_').any(|part| part == *w) || n.ends_with(w))
}

/// What the site's settings would be as a project file.
pub fn from_site(site: &Site, services: Vec<String>) -> ProjectFile {
    let s = &site.settings;
    let mut versions = BTreeMap::new();
    if let (Some(kind), Some(version)) = (site.runtime.kind(), site.runtime.version()) {
        versions.insert(kind.id().to_string(), version.to_string());
    }
    ProjectFile {
        root: s.root.clone(),
        https: Some(site.https),
        command: s.command.clone(),
        database: s.database.as_ref().map(|d| d.name.clone()),
        services,
        versions,
        env: s
            .env
            .iter()
            .filter(|(k, _)| !secret(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        php: s.php.clone(),
        workers: s.workers.clone(),
    }
}

/// Writes the file into the project folder.
pub fn write(folder: &Path, file: &ProjectFile) -> Result<PathBuf> {
    let target = path(folder);
    let body = toml::to_string_pretty(file).map_err(|e| Error::Shell(e.to_string()))?;
    let text = format!(
        "# Stackyard settings for this project. Keep it in Git so others get the same setup.\n# Don't put passwords here.\n\n{body}"
    );
    std::fs::write(&target, text).map_err(|source| Error::Io {
        path: target.clone(),
        source,
    })?;
    Ok(target)
}

/// Applies the file to `site` and says what changed, one line each.
/// Values that are already the same are left alone; nothing is removed
/// that the file doesn't mention.
pub fn apply(site: &mut Site, file: &ProjectFile) -> Result<Vec<String>> {
    let mut changed = Vec::new();
    let mut settings = site.settings.clone();
    if let (Some(kind), Some(now)) = (site.runtime.kind(), site.runtime.version()) {
        if let Some(want) = file.versions.get(kind.id()) {
            if want != now {
                changed.push(format!(
                    "{} {now} → {want}",
                    crate::catalog::runtime(kind).name
                ));
                site.runtime.set_version(want);
            }
        }
    }
    if let Some(https) = file.https {
        if https != site.https {
            changed.push(format!("HTTPS {}", if https { "on" } else { "off" }));
            site.https = https;
        }
    }
    if file.root.is_some() && file.root != settings.root {
        changed.push(format!(
            "served folder {}",
            file.root.as_deref().unwrap_or("")
        ));
        settings.root = file.root.clone();
    }
    if file.command.is_some() && file.command != settings.command {
        changed.push(format!(
            "start command {}",
            file.command.as_deref().unwrap_or("")
        ));
        settings.command = file.command.clone();
    }
    for (k, v) in &file.env {
        if settings.env.get(k) != Some(v) {
            changed.push(format!("variable {k}"));
            settings.env.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in &file.php {
        if settings.php.get(k) != Some(v) {
            changed.push(format!("PHP {k} = {v}"));
            settings.php.insert(k.clone(), v.clone());
        }
    }
    if let Some(db) = &file.database {
        if settings.database.as_ref().map(|d| &d.name) != Some(db) {
            changed.push(format!("database {db}"));
            settings.database = Some(SiteDatabase {
                server: "mysql".into(),
                name: db.clone(),
            });
        }
    }
    for w in &file.workers {
        match settings.workers.iter_mut().find(|x| x.name == w.name) {
            Some(x) if x == w => {}
            Some(x) => {
                changed.push(format!("worker {}", w.name));
                *x = w.clone();
            }
            None => {
                changed.push(format!("worker {}", w.name));
                settings.workers.push(w.clone());
            }
        }
    }
    let workers = crate::workers::validated(std::mem::take(&mut settings.workers))?;
    let mut settings = settings.validated()?;
    settings.workers = workers;
    site.settings = settings;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::SiteRuntime;

    fn site(dir: &Path) -> Site {
        Site {
            name: "shop".into(),
            tld: ".stack".into(),
            path: dir.to_owned(),
            runtime: SiteRuntime::Php {
                version: "8.3".into(),
            },
            https: true,
            dev_server: false,
            settings: Default::default(),
        }
    }

    #[test]
    fn saves_reads_and_applies() {
        let dir = crate::testutil::tempdir();
        let mut s = site(&dir);
        s.settings.root = Some("public".into());
        s.settings.env.insert("APP_ENV".into(), "local".into());
        s.settings
            .env
            .insert("DB_PASSWORD".into(), "hunter2".into());
        s.settings.workers.push(Worker {
            name: "Queue".into(),
            command: "php artisan queue:work".into(),
            auto_start: true,
        });
        let file = from_site(&s, vec!["mysql".into()]);
        assert!(!file.env.contains_key("DB_PASSWORD"));
        write(&dir, &file).unwrap();
        let text = std::fs::read_to_string(path(&dir)).unwrap();
        assert!(!text.contains("hunter2"), "{text}");
        let back = read(&dir).unwrap().unwrap();
        assert_eq!(back, file);

        let mut fresh = site(&dir);
        let mut wanted = back.clone();
        wanted.versions.insert("php".into(), "8.4".into());
        let changes = apply(&mut fresh, &wanted).unwrap();
        assert_eq!(fresh.runtime.version(), Some("8.4"));
        assert_eq!(fresh.settings.root.as_deref(), Some("public"));
        assert_eq!(fresh.settings.workers.len(), 1);
        assert!(
            changes.iter().any(|c| c.contains("8.3 → 8.4")),
            "{changes:?}"
        );
        // Applying again changes nothing.
        assert!(apply(&mut fresh, &wanted).unwrap().is_empty());
    }

    #[test]
    fn missing_or_bad_files() {
        let dir = crate::testutil::tempdir();
        assert!(read(&dir).unwrap().is_none());
        std::fs::write(path(&dir), "colour = \"red\"\n").unwrap();
        assert!(read(&dir).is_err());
        std::fs::write(path(&dir), "root = \"../etc\"\n").unwrap();
        let file = read(&dir).unwrap().unwrap();
        assert!(apply(&mut site(&dir), &file).is_err());
    }
}
