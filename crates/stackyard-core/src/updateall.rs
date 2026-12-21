//! "Update everything": brings every installed runtime (PHP, Node and the
//! rest) and service to the newest patch release of its version line, e.g.
//! PHP 8.4.26 to 8.4.27. Version lines never change here: PHP 8.4 stays 8.4.

use std::cmp::Ordering;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::catalog::{self, RuntimeKind};
use crate::install::Release;
use crate::runtimes::RuntimeManager;
use crate::services::ServiceManager;

/// One installed runtime or service that has a newer patch release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// `runtime` or `service`.
    pub kind: String,
    /// The runtime kind (`php`, `node`) or the service id (`mysql`).
    pub id: String,
    /// The version line, e.g. `8.4`.
    pub version: String,
    pub name: String,
    pub installed: String,
    pub newest: String,
}

impl Pending {
    pub fn key(&self) -> String {
        format!("{}/{}/{}", self.kind, self.id, self.version)
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Check {
    pub pending: Vec<Pending>,
    /// How many installed things were looked up.
    pub checked: usize,
    /// Lookups that failed, e.g. `Go 1.24: no network`.
    pub failed: Vec<String>,
}

/// Compares dotted release numbers part by part (`8.4.10` > `8.4.9`);
/// parts that are not numbers compare as text.
pub fn compare(a: &str, b: &str) -> Ordering {
    let parts = |s: &str| {
        s.trim_start_matches(['v', 'V'])
            .split(['.', '-', '+'])
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i), b.get(i));
        let order = match (x, y) {
            (Some(x), Some(y)) => match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(x), Ok(y)) => x.cmp(&y),
                _ => x.cmp(y),
            },
            (Some(_), None) => Ordering::Greater,
            (None, Some(_)) => Ordering::Less,
            (None, None) => Ordering::Equal,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

struct Job {
    kind: &'static str,
    id: String,
    version: String,
    name: String,
    installed: String,
}

/// Looks up the newest release of everything installed, 6 at a time.
pub fn check(home: &Path) -> Check {
    let runtimes = RuntimeManager::new(home);
    let services = ServiceManager::new(home);
    let mut jobs: Vec<Job> = runtimes
        .installed()
        .into_iter()
        .map(|i| Job {
            kind: "runtime",
            id: i.kind.id().to_string(),
            name: format!("{} {}", catalog::runtime(i.kind).name, i.version),
            version: i.version,
            installed: i.release,
        })
        .collect();
    for def in catalog::SERVICES {
        if let Some(i) = services.get(def.id) {
            jobs.push(Job {
                kind: "service",
                id: def.id.to_string(),
                version: def.version.to_string(),
                name: def.name.to_string(),
                installed: i.release,
            });
        }
    }
    let mut out = Check {
        checked: jobs.len(),
        ..Default::default()
    };
    for chunk in jobs.chunks(6) {
        let found: Vec<(&Job, crate::Result<Release>)> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|job| {
                    let (runtimes, services) = (&runtimes, &services);
                    scope.spawn(move || (job, newest(runtimes, services, job)))
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (job, result) in found {
            match result {
                Ok(release) if compare(&release.version, &job.installed) == Ordering::Greater => {
                    out.pending.push(Pending {
                        kind: job.kind.to_string(),
                        id: job.id.clone(),
                        version: job.version.clone(),
                        name: job.name.clone(),
                        installed: job.installed.clone(),
                        newest: release.version,
                    })
                }
                Ok(_) => {}
                Err(e) => out.failed.push(format!("{}: {e}", job.name)),
            }
        }
    }
    out
}

fn newest(
    runtimes: &RuntimeManager,
    services: &ServiceManager,
    job: &Job,
) -> crate::Result<Release> {
    if job.kind == "runtime" {
        let kind = RuntimeKind::from_id(&job.id)
            .ok_or_else(|| crate::Error::UnknownModule(job.id.clone()))?;
        runtimes.resolve(kind, &job.version)
    } else {
        services.resolve(&job.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_numbers() {
        assert_eq!(compare("8.4.10", "8.4.9"), Ordering::Greater);
        assert_eq!(compare("22.12.0", "22.12.0"), Ordering::Equal);
        assert_eq!(compare("v22.13.1", "22.12.0"), Ordering::Greater);
        assert_eq!(compare("11.4.5", "11.4.5.1"), Ordering::Less);
        assert_eq!(compare("1.24.2", "1.24.10"), Ordering::Less);
    }

    #[test]
    fn nothing_installed_means_nothing_to_check() {
        let home = crate::testutil::tempdir();
        let found = check(&home);
        assert_eq!(found.checked, 0);
        assert!(found.pending.is_empty() && found.failed.is_empty());
    }
}
