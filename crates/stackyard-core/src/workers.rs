//! Background workers: commands a site keeps running beside its server,
//! such as `php artisan queue:work`, Horizon, a Celery worker or a
//! project's own `npm run worker`.
//!
//! Each worker is a supervised process (`worker-<site>-<name>`) with its
//! own log that restarts when it crashes. Workers marked "start with the
//! web server" start with it; the others only when the user starts them.
//! Nothing runs, and nothing is read, for a site without workers.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sites::Site;
use crate::supervisor::ProcessSpec;
use crate::{Error, Result};

/// At most this many workers per site.
pub const MAX: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worker {
    /// Shown in lists and part of the process id, e.g. `queue`.
    pub name: String,
    /// Run by the system shell in the project folder.
    pub command: String,
    /// Starts whenever the web server starts.
    #[serde(default)]
    pub auto_start: bool,
}

/// The process id of a site's worker.
pub fn process_id(site_key: &str, name: &str) -> String {
    format!("worker-{site_key}-{}", slug(name))
}

/// The start of every process id of a site's workers.
pub fn prefix(site_key: &str) -> String {
    format!("worker-{site_key}-")
}

fn slug(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "worker".into()
    } else {
        s
    }
}

/// Trims what was typed and refuses empty, duplicate or multi-line entries.
pub fn validated(workers: Vec<Worker>) -> Result<Vec<Worker>> {
    let bad = |m: String| Err(Error::Shell(m));
    if workers.len() > MAX {
        return bad(format!("a site can have up to {MAX} workers"));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(workers.len());
    for w in workers {
        let name = w.name.trim().to_string();
        let command = w.command.trim().to_string();
        if name.is_empty() || command.is_empty() {
            return bad("each worker needs a name and a command".into());
        }
        if name.chars().count() > 40 {
            return bad(format!(
                "the worker name {name:?} is too long (40 letters at most)"
            ));
        }
        if command.contains(['\n', '\r', '\0']) {
            return bad(format!("the command of {name} must be one line"));
        }
        if !seen.insert(slug(&name)) {
            return bad(format!(
                "two workers are called {name:?}; give each its own name"
            ));
        }
        out.push(Worker {
            name,
            command,
            auto_start: w.auto_start,
        });
    }
    Ok(out)
}

/// Workers a project usually needs, found from its files (nothing is run).
pub fn suggest(project: &Path) -> Vec<Worker> {
    let mut out = Vec::new();
    let read = |f: &str| std::fs::read_to_string(project.join(f)).unwrap_or_default();
    let w = |name: &str, command: &str| Worker {
        name: name.into(),
        command: command.into(),
        auto_start: false,
    };
    if project.join("artisan").is_file() {
        let composer = read("composer.json");
        if composer.contains("laravel/horizon") {
            out.push(w("Horizon", "php artisan horizon"));
        } else {
            out.push(w("Queue", "php artisan queue:work --tries=3"));
        }
        out.push(w("Scheduler", "php artisan schedule:work"));
        if composer.contains("laravel/reverb") {
            out.push(w("Reverb", "php artisan reverb:start"));
        }
    }
    if project.join("bin/console").is_file() && read("composer.json").contains("symfony/messenger")
    {
        out.push(w(
            "Messenger",
            "php bin/console messenger:consume async -vv",
        ));
    }
    if project.join("manage.py").is_file() {
        let deps = ["requirements.txt", "pyproject.toml", "Pipfile"]
            .map(read)
            .join("\n")
            .to_ascii_lowercase();
        if deps.contains("celery") {
            let app = celery_app(project).unwrap_or_else(|| "config".into());
            out.push(w(
                "Celery",
                &format!("python -m celery -A {app} worker -l info --pool=solo"),
            ));
            if deps.contains("django-celery-beat") || deps.contains("celery[beat]") {
                out.push(w(
                    "Celery beat",
                    &format!("python -m celery -A {app} beat -l info"),
                ));
            }
        }
    }
    if let Ok(package) = serde_json::from_str::<serde_json::Value>(&read("package.json")) {
        if let Some(scripts) = package.get("scripts").and_then(|s| s.as_object()) {
            for script in ["worker", "queue", "jobs"] {
                if scripts.contains_key(script) {
                    out.push(w(script, &format!("npm run {script}")));
                }
            }
        }
    }
    out
}

/// The Django package that holds `celery.py`.
fn celery_app(project: &Path) -> Option<String> {
    let mut found: Vec<String> = std::fs::read_dir(project)
        .ok()?
        .flatten()
        .filter(|e| e.path().join("celery.py").is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Process specs for a site's workers, with the site's runtimes and
/// variables (see [`crate::web::shell_spec`]).
pub fn specs(context: &crate::shell::Context, site: &Site, domain: &str) -> Vec<ProcessSpec> {
    let key = site.key();
    site.settings
        .workers
        .iter()
        .map(|w| {
            crate::web::shell_spec(
                context,
                site,
                &w.command,
                process_id(&key, &w.name),
                format!("{domain} {}", w.name),
                false,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked_and_ids_are_plain() {
        assert_eq!(process_id("shop", "Celery beat"), "worker-shop-celery-beat");
        let one = |n: &str, c: &str| Worker {
            name: n.into(),
            command: c.into(),
            auto_start: false,
        };
        let ok = validated(vec![one(" queue ", " php artisan queue:work ")]).unwrap();
        assert_eq!(ok[0].name, "queue");
        assert_eq!(ok[0].command, "php artisan queue:work");
        assert!(validated(vec![one("a", "")]).is_err());
        assert!(validated(vec![one("Queue", "x"), one("queue", "y")]).is_err());
        assert!(validated(vec![one("q", "a\nb")]).is_err());
    }

    #[test]
    fn suggests_from_project_files() {
        let dir = crate::testutil::tempdir();
        std::fs::write(dir.join("artisan"), "").unwrap();
        std::fs::write(
            dir.join("composer.json"),
            r#"{"require":{"laravel/horizon":"^5"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"worker":"node w.js"}}"#,
        )
        .unwrap();
        let names: Vec<String> = suggest(&dir).into_iter().map(|w| w.name).collect();
        assert_eq!(names, ["Horizon", "Scheduler", "worker"]);

        let py = crate::testutil::tempdir();
        std::fs::write(py.join("manage.py"), "").unwrap();
        std::fs::create_dir_all(py.join("shop")).unwrap();
        std::fs::write(py.join("shop/celery.py"), "").unwrap();
        std::fs::write(py.join("requirements.txt"), "Django\ncelery\n").unwrap();
        let s = suggest(&py);
        assert_eq!(
            s[0].command,
            "python -m celery -A shop worker -l info --pool=solo"
        );
    }
}
