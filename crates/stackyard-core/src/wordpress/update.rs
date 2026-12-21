//! Updating a site's WordPress, plugins, themes and translations one step
//! at a time, saying how far along each is. Packages are downloaded here
//! first, so a download that breaks off goes on where it stopped (also
//! after a stop, or on the next try), then WP-CLI installs them from the
//! file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{cli::Load, loose_option, loose_string, Kind, WpSite};
use crate::download::Http;
use crate::{Error, Result};

/// What an update step changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateKind {
    Core,
    Plugin,
    Theme,
    /// Every language pack of WordPress, its plugins and themes.
    Translations,
}

/// One update to make.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateItem {
    pub kind: UpdateKind,
    /// The plugin or theme folder; `wordpress` for WordPress itself.
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    /// The zip to download, when WordPress knows it; premium plugins often
    /// leave it out, and WP-CLI then updates them its own way.
    #[serde(default)]
    pub package: Option<String>,
}

/// The step an update is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateStage {
    Download,
    Install,
    /// Running the database changes the new version needs.
    Database,
    Check,
}

/// How far along a run of updates is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateProgress {
    /// Which update, from 0, of `count`.
    pub index: usize,
    pub count: usize,
    pub name: String,
    pub title: String,
    pub stage: UpdateStage,
    /// Bytes downloaded and the package's size (0 when unknown).
    pub done: u64,
    pub total: u64,
}

/// How one update went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateResult {
    pub kind: UpdateKind,
    pub name: String,
    pub ok: bool,
    pub error: Option<String>,
    /// Things worth knowing that didn't stop it.
    pub notes: Vec<String>,
}

/// How a run of updates went: a result for each update tried, in order.
/// Those after a stop are not tried and have no result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateRun {
    pub results: Vec<UpdateResult>,
    pub stopped: bool,
}

#[derive(Deserialize)]
struct CoreOffer {
    #[serde(deserialize_with = "loose_string")]
    version: String,
    #[serde(default, deserialize_with = "loose_option")]
    package_url: Option<String>,
}

#[derive(Deserialize)]
struct ExtensionOffer {
    #[serde(deserialize_with = "loose_string")]
    name: String,
    #[serde(default, deserialize_with = "loose_string")]
    title: String,
    #[serde(default, deserialize_with = "loose_string")]
    version: String,
    #[serde(default, deserialize_with = "loose_option")]
    update_version: Option<String>,
    #[serde(default, deserialize_with = "loose_option")]
    update_package: Option<String>,
}

/// Every update the site has: WordPress first, then plugins, then themes.
/// `check` asks wordpress.org now instead of using what WordPress last found.
pub fn available_updates(home: &Path, wp: &WpSite, check: bool) -> Result<Vec<UpdateItem>> {
    let mut items = Vec::new();
    let offers: Vec<CoreOffer> = wp
        .wp_json(home, Load::Core, &["core", "check-update", "--format=json"])
        .or_else(|e| match e {
            // An up-to-date site prints a success line, not JSON.
            Error::WordPress(m) if m.contains("understand") => Ok(Vec::new()),
            e => Err(e),
        })?;
    // The newest, when both a major and a minor release are offered.
    if let Some(offer) = offers.into_iter().max_by_key(|o| version_key(&o.version)) {
        items.push(UpdateItem {
            kind: UpdateKind::Core,
            name: "wordpress".into(),
            title: "WordPress".into(),
            from: wp.version().unwrap_or_default(),
            package: full_package(offer.package_url, &offer.version),
            to: offer.version,
        });
    }
    for kind in [Kind::Plugin, Kind::Theme] {
        items.extend(extension_updates(home, wp, kind, check)?);
    }
    Ok(items)
}

/// WordPress offers a minor release as a partial package (only the files
/// that changed), which only its own updater can apply; installing from a
/// file takes the whole release.
fn full_package(url: Option<String>, version: &str) -> Option<String> {
    let url = url?;
    if !url.contains("partial") {
        return Some(url);
    }
    safe_name(version)
        .then(|| format!("https://downloads.wordpress.org/release/wordpress-{version}.zip"))
}

/// The site's plugins or themes that have a new version.
pub fn extension_updates(
    home: &Path,
    wp: &WpSite,
    kind: Kind,
    check: bool,
) -> Result<Vec<UpdateItem>> {
    let mut args = vec![
        kind.word(),
        "list",
        "--update=available",
        "--format=json",
        "--fields=name,title,version,update_version,update_package",
    ];
    if !check {
        args.push("--skip-update-check");
    }
    let offers: Vec<ExtensionOffer> = wp.wp_json(home, Load::Core, &args)?;
    Ok(offers
        .into_iter()
        .map(|o| UpdateItem {
            kind: match kind {
                Kind::Plugin => UpdateKind::Plugin,
                Kind::Theme => UpdateKind::Theme,
            },
            title: if o.title.is_empty() {
                o.name.clone()
            } else {
                o.title
            },
            name: o.name,
            from: o.version,
            to: o.update_version.unwrap_or_default(),
            package: o.update_package,
        })
        .collect())
}

/// `6.8.10` → [6, 8, 10], for comparing versions.
fn version_key(version: &str) -> Vec<u64> {
    version
        .split(['.', '-'])
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

fn fail(message: impl Into<String>) -> Error {
    Error::WordPress(message.into())
}

/// Where packages are downloaded to before they are installed; a part
/// left there by a download that broke off is gone on with next time.
pub fn packages_dir(home: &Path) -> PathBuf {
    home.join("cache").join("wordpress-updates")
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && !name.starts_with('.')
}

/// Makes the updates in order. `progress` hears how far along each is and
/// returns `false` to stop: a download stops at once (and goes on from
/// there next time), an install that started is finished first.
pub fn run_updates(
    home: &Path,
    wp: &WpSite,
    items: &[UpdateItem],
    progress: &mut dyn FnMut(UpdateProgress) -> bool,
) -> UpdateRun {
    let http = Http::new();
    let mut run = UpdateRun {
        results: Vec::new(),
        stopped: false,
    };
    let count = items.len();
    for (index, item) in items.iter().enumerate() {
        let mut say = |stage: UpdateStage, done: u64, total: u64| {
            progress(UpdateProgress {
                index,
                count,
                name: item.name.clone(),
                title: item.title.clone(),
                stage,
                done,
                total,
            })
        };
        if !say(UpdateStage::Download, 0, 0) {
            run.stopped = true;
            break;
        }
        let mut notes = Vec::new();
        let done = one(home, wp, &http, item, &mut notes, &mut say);
        let stopped = matches!(&done, Err(Step::Stopped));
        run.results.push(UpdateResult {
            kind: item.kind,
            name: item.name.clone(),
            ok: done.is_ok(),
            error: match done {
                Ok(()) => None,
                Err(Step::Stopped) => Some("stopped".into()),
                Err(Step::Failed(e)) => Some(e.to_string()),
            },
            notes,
        });
        if stopped {
            run.stopped = true;
            break;
        }
    }
    run
}

enum Step {
    Stopped,
    Failed(Error),
}

impl From<Error> for Step {
    fn from(e: Error) -> Self {
        Step::Failed(e)
    }
}

type Say<'a> = &'a mut dyn FnMut(UpdateStage, u64, u64) -> bool;

fn one(
    home: &Path,
    wp: &WpSite,
    http: &Http,
    item: &UpdateItem,
    notes: &mut Vec<String>,
    say: Say,
) -> std::result::Result<(), Step> {
    if item.kind != UpdateKind::Translations && !safe_name(&item.name) {
        return Err(fail(format!("{:?} is not a plugin or theme name", item.name)).into());
    }
    match item.kind {
        UpdateKind::Translations => {
            say(UpdateStage::Install, 0, 0);
            for args in [
                &["language", "core", "update"][..],
                &["language", "plugin", "update", "--all"],
                &["language", "theme", "update", "--all"],
            ] {
                if let Err(e) = wp.wp(home, Load::Core, args) {
                    notes.push(format!("{}: {e}", args[..2].join(" ")));
                }
            }
            Ok(())
        }
        UpdateKind::Core => {
            let zip = fetch(home, http, item, say)?;
            say(UpdateStage::Install, 0, 0);
            match &zip {
                Some(zip) => {
                    let zip = zip.to_string_lossy().into_owned();
                    let version = format!("--version={}", item.to);
                    wp.wp(home, Load::Core, &["core", "update", &zip, &version])?;
                }
                None => {
                    wp.wp(home, Load::Core, &["core", "update"])?;
                }
            }
            say(UpdateStage::Database, 0, 0);
            wp.wp(home, Load::Core, &["core", "update-db"])?;
            say(UpdateStage::Check, 0, 0);
            if let Err(e) = wp.wp(home, Load::Core, &["core", "verify-checksums"]) {
                notes.push(format!(
                    "WordPress's own files don't all match wordpress.org's: {e}"
                ));
            }
            forget(zip);
            Ok(())
        }
        UpdateKind::Plugin | UpdateKind::Theme => {
            let word = if item.kind == UpdateKind::Plugin {
                "plugin"
            } else {
                "theme"
            };
            let zip = match fetch(home, http, item, say) {
                Ok(zip) => zip,
                Err(Step::Stopped) => return Err(Step::Stopped),
                // A premium plugin's own updater may know the way in.
                Err(Step::Failed(e)) => {
                    notes.push(format!(
                        "Its package could not be downloaded ({e}); WP-CLI updated it its own way."
                    ));
                    None
                }
            };
            say(UpdateStage::Install, 0, 0);
            match &zip {
                // Installing over it keeps it switched on, and its settings.
                Some(zip) => {
                    let zip = zip.to_string_lossy().into_owned();
                    wp.wp(home, Load::Core, &[word, "install", &zip, "--force"])?;
                }
                None => {
                    wp.wp(home, Load::Core, &[word, "update", &item.name])?;
                }
            }
            if item.kind == UpdateKind::Plugin && item.name == "woocommerce" {
                say(UpdateStage::Database, 0, 0);
                if let Err(e) = wp.wp(home, Load::Everything, &["wc", "update"]) {
                    notes.push(format!(
                        "WooCommerce's database update didn't run ({e}); wp-admin offers it."
                    ));
                }
            }
            forget(zip);
            Ok(())
        }
    }
}

/// Downloads the item's package, when it has one, going on from a part
/// left by an earlier try. `None` when there is nothing to download.
fn fetch(
    home: &Path,
    http: &Http,
    item: &UpdateItem,
    say: Say,
) -> std::result::Result<Option<PathBuf>, Step> {
    let Some(url) = item
        .package
        .as_deref()
        .filter(|u| u.starts_with("https://"))
    else {
        return Ok(None);
    };
    let version = if safe_name(&item.to) { &item.to } else { "new" };
    let kind = match item.kind {
        UpdateKind::Core => "core",
        UpdateKind::Plugin => "plugin",
        UpdateKind::Theme => "theme",
        UpdateKind::Translations => return Ok(None),
    };
    let file = packages_dir(home).join(format!("{kind}-{}-{version}.zip", item.name));
    if file.is_file() {
        return Ok(Some(file));
    }
    let mut stopped = false;
    let got = http.download_resumable(url, &file, &mut |done, total| {
        let go = say(UpdateStage::Download, done, total.unwrap_or(0));
        stopped |= !go;
        go
    });
    match got {
        Ok(()) => Ok(Some(file)),
        Err(_) if stopped => Err(Step::Stopped),
        Err(e) => Err(Step::Failed(e)),
    }
}

/// Removes an installed package; a failure only leaves it in the cache.
fn forget(zip: Option<PathBuf>) {
    if let Some(zip) = zip {
        let _ = std::fs::remove_file(zip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_offers_with_wp_cli_gaps() {
        let core: Vec<CoreOffer> = serde_json::from_str(
            r#"[{"version":"6.9","update_type":"major","package_url":"https://downloads.wordpress.org/release/wordpress-6.9.zip"}]"#,
        )
        .unwrap();
        assert_eq!(core[0].version, "6.9");
        assert!(core[0].package_url.as_deref().unwrap().ends_with(".zip"));
        let plugins: Vec<ExtensionOffer> = serde_json::from_str(
            r#"[{"name":"woocommerce","title":"WooCommerce","version":"9.4.1","update_version":"10.4.0","update_package":"https://downloads.wordpress.org/plugin/woocommerce.10.4.0.zip"},
                {"name":"pro-thing","title":false,"version":2.1,"update_version":"2.2","update_package":false}]"#,
        )
        .unwrap();
        assert_eq!(plugins[0].update_version.as_deref(), Some("10.4.0"));
        assert_eq!(plugins[1].version, "2.1");
        assert_eq!(plugins[1].update_package, None);
    }

    #[test]
    fn takes_the_whole_release_over_a_partial_one() {
        let partial = "https://downloads.wordpress.org/release/wordpress-6.8.4-partial-3.zip";
        assert_eq!(
            full_package(Some(partial.into()), "6.8.4").as_deref(),
            Some("https://downloads.wordpress.org/release/wordpress-6.8.4.zip")
        );
        let full = "https://downloads.wordpress.org/release/mk_MK/wordpress-6.9.zip";
        assert_eq!(
            full_package(Some(full.into()), "6.9").as_deref(),
            Some(full)
        );
        assert_eq!(full_package(None, "6.9"), None);
    }

    #[test]
    fn keeps_odd_names_out_of_paths() {
        assert!(safe_name("woocommerce"));
        assert!(safe_name("10.4.0"));
        assert!(!safe_name("../x"));
        assert!(!safe_name(".hidden"));
        assert!(!safe_name(""));
    }
}
