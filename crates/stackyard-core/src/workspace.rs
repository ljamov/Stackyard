//! A whole workspace in one file, to move to a new computer: every site
//! (its files, settings and database, as a site file inside) and
//! Stackyard's settings.
//!
//! A workspace file is a zip with `workspace.json` (what is inside),
//! `settings.toml`, and `sites/<name>.zip`, one site file per site, stored
//! without packing them again. Bringing one in adds each site picked that
//! isn't there yet; a site with the same address is left alone. Settings
//! are replaced only when asked, and the old ones are kept beside them.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sitepack::{self, ImportOptions, PackStep};
use crate::sites::Site;
use crate::{Error, Result};

const FORMAT: u32 = 1;
const MANIFEST: &str = "workspace.json";
const SETTINGS: &str = "settings.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSite {
    pub name: String,
    pub domain: String,
    /// The site file's name inside, e.g. `sites/shop.zip`.
    pub file: String,
    pub has_database: bool,
    /// The site file's size in bytes.
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contents {
    pub format: u32,
    /// Milliseconds since 1970.
    pub created: u64,
    pub made_by: String,
    pub sites: Vec<WorkspaceSite>,
    pub has_settings: bool,
    /// Sites that could not be packed, with why.
    #[serde(default)]
    pub left_out: Vec<(String, String)>,
}

/// Where an export or import is: which site, and what it is doing.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceStep {
    /// The site's domain, or empty for the settings.
    pub site: String,
    /// 1-based position and how many there are.
    pub index: usize,
    pub total: usize,
    #[serde(flatten)]
    pub step: Option<PackStep>,
}

fn archive_err(path: &Path) -> impl Fn(zip::result::ZipError) -> Error + '_ {
    move |e| Error::Archive {
        path: path.to_owned(),
        message: e.to_string(),
    }
}

fn io_err(path: &Path) -> impl Fn(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Packs `sites` and the settings into a workspace file at `dest`. A site
/// that can't be packed is left out and named in the result; the rest go on.
pub fn export(
    home: &Path,
    sites: &[Site],
    dest: &Path,
    progress: &mut dyn FnMut(WorkspaceStep),
) -> Result<Contents> {
    let temp_dir = home.join("downloads").join("workspace-export");
    std::fs::create_dir_all(&temp_dir).map_err(io_err(&temp_dir))?;
    let partial = dest.with_extension("partial");
    let file = File::create(&partial).map_err(io_err(&partial))?;
    let mut zip = zip::ZipWriter::new(BufWriter::new(file));
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    let mut contents = Contents {
        format: FORMAT,
        created: crate::share::now_ms(),
        made_by: env!("CARGO_PKG_VERSION").into(),
        sites: Vec::new(),
        has_settings: false,
        left_out: Vec::new(),
    };
    let total = sites.len();
    let result: Result<()> = (|| {
        for (i, site) in sites.iter().enumerate() {
            let domain = site.domain();
            let index = i + 1;
            progress(WorkspaceStep {
                site: domain.clone(),
                index,
                total,
                step: None,
            });
            let temp = temp_dir.join(format!("{}.zip", site.key()));
            let packed = sitepack::pack(home, site, &temp, &mut |step| {
                progress(WorkspaceStep {
                    site: domain.clone(),
                    index,
                    total,
                    step: Some(step),
                })
            });
            match packed {
                Ok(_) => {
                    let name = format!("sites/{}.zip", site.key());
                    zip.start_file(name.as_str(), stored)
                        .map_err(archive_err(dest))?;
                    let mut input = File::open(&temp).map_err(io_err(&temp))?;
                    let size = std::io::copy(&mut input, &mut zip).map_err(io_err(dest))?;
                    let has_database = sitepack::read_manifest(&temp)
                        .map(|m| m.database.is_some())
                        .unwrap_or(false);
                    contents.sites.push(WorkspaceSite {
                        name: site.name.clone(),
                        domain,
                        file: name,
                        has_database,
                        size,
                    });
                }
                Err(e) => contents.left_out.push((domain, e.to_string())),
            }
            let _ = std::fs::remove_file(&temp);
        }
        let settings = home.join(SETTINGS);
        if let Ok(text) = std::fs::read(&settings) {
            zip.start_file(SETTINGS, stored)
                .map_err(archive_err(dest))?;
            std::io::Write::write_all(&mut zip, &text).map_err(io_err(dest))?;
            contents.has_settings = true;
        }
        zip.start_file(MANIFEST, stored)
            .map_err(archive_err(dest))?;
        let json = serde_json::to_vec_pretty(&contents).map_err(|e| Error::Shell(e.to_string()))?;
        std::io::Write::write_all(&mut zip, &json).map_err(io_err(dest))?;
        zip.finish().map_err(archive_err(dest))?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&temp_dir);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    std::fs::rename(&partial, dest).map_err(io_err(dest))?;
    Ok(contents)
}

fn open(file: &Path) -> Result<zip::ZipArchive<BufReader<File>>> {
    let f = File::open(file).map_err(io_err(file))?;
    zip::ZipArchive::new(BufReader::new(f)).map_err(|_| not_a_workspace(file))
}

fn not_a_workspace(file: &Path) -> Error {
    Error::Shell(format!(
        "{} is not a Stackyard workspace file",
        file.display()
    ))
}

/// What a workspace file holds.
pub fn read(file: &Path) -> Result<Contents> {
    let mut zip = open(file)?;
    let mut text = String::new();
    zip.by_name(MANIFEST)
        .map_err(|_| not_a_workspace(file))?
        .read_to_string(&mut text)
        .map_err(io_err(file))?;
    let contents: Contents = serde_json::from_str(&text).map_err(|_| not_a_workspace(file))?;
    if contents.format > FORMAT {
        return Err(Error::Shell(
            "this workspace file was made by a newer Stackyard; update Stackyard first".into(),
        ));
    }
    Ok(contents)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ImportChoice {
    /// The domains of the sites to bring in.
    pub sites: Vec<String>,
    /// Replace Stackyard's settings with the file's.
    #[serde(default)]
    pub settings: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportSummary {
    /// Domains of the sites added.
    pub added: Vec<String>,
    /// Sites not added, with why.
    pub skipped: Vec<(String, String)>,
    /// Things that need a look (a database that didn't load, …).
    pub notes: Vec<String>,
    pub settings_replaced: bool,
}

/// Brings in the sites picked from a workspace file, and the settings when
/// asked. `existing` are the domains this computer has already.
pub fn import(
    home: &Path,
    file: &Path,
    choice: &ImportChoice,
    existing: &[String],
    progress: &mut dyn FnMut(WorkspaceStep),
) -> Result<ImportSummary> {
    let contents = read(file)?;
    let mut summary = ImportSummary::default();
    // Settings first, so the sites land in the sites folder they name.
    if choice.settings && contents.has_settings {
        let mut zip = open(file)?;
        let mut text = Vec::new();
        zip.by_name(SETTINGS)
            .map_err(archive_err(file))?
            .read_to_end(&mut text)
            .map_err(io_err(file))?;
        let parsed: std::result::Result<crate::settings::Settings, _> =
            toml::from_str(&String::from_utf8_lossy(&text));
        if parsed.is_ok() {
            let path = home.join(SETTINGS);
            if path.is_file() {
                let _ = std::fs::copy(&path, home.join("settings.before-import.toml"));
            }
            std::fs::write(&path, &text).map_err(io_err(&path))?;
            summary.settings_replaced = true;
        } else {
            summary
                .notes
                .push("The settings in the file could not be read, so yours were kept.".into());
        }
    }
    let picked: Vec<&WorkspaceSite> = contents
        .sites
        .iter()
        .filter(|s| choice.sites.contains(&s.domain))
        .collect();
    let temp_dir = home.join("downloads").join("workspace-import");
    std::fs::create_dir_all(&temp_dir).map_err(io_err(&temp_dir))?;
    let total = picked.len();
    for (i, entry) in picked.into_iter().enumerate() {
        let index = i + 1;
        if existing.contains(&entry.domain) {
            summary.skipped.push((
                entry.domain.clone(),
                "a site with this address is here already".into(),
            ));
            continue;
        }
        progress(WorkspaceStep {
            site: entry.domain.clone(),
            index,
            total,
            step: None,
        });
        let temp = temp_dir.join(format!("{index}.zip"));
        let unpacked: Result<()> = (|| {
            let mut zip = open(file)?;
            let mut inner = zip.by_name(&entry.file).map_err(archive_err(file))?;
            let mut out = File::create(&temp).map_err(io_err(&temp))?;
            std::io::copy(&mut inner, &mut out).map_err(io_err(&temp))?;
            Ok(())
        })();
        let made = unpacked.and_then(|()| {
            sitepack::import(
                home,
                &temp,
                ImportOptions {
                    name: Some(entry.name.clone()),
                    path: None,
                    database: None,
                },
                &mut |step| {
                    progress(WorkspaceStep {
                        site: entry.domain.clone(),
                        index,
                        total,
                        step: Some(step),
                    })
                },
            )
        });
        let _ = std::fs::remove_file(&temp);
        match made {
            Ok((site, warning)) => {
                summary.added.push(site.domain());
                if let Some(w) = warning {
                    summary.notes.push(format!("{}: {w}", site.domain()));
                }
            }
            Err(e) => summary.skipped.push((entry.domain.clone(), e.to_string())),
        }
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
    Ok(summary)
}

/// A default file name for an export, e.g. `stackyard-workspace-2026-11-30.zip`.
pub fn default_name() -> String {
    let days = crate::share::now_ms() / 86_400_000;
    let (y, m, d) = civil(days as i64);
    format!("stackyard-workspace-{y:04}-{m:02}-{d:02}.zip")
}

/// Days since 1970 as a calendar date.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

pub fn exports_dir(home: &Path) -> PathBuf {
    home.join("downloads")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::{SiteRuntime, SiteStore};

    #[test]
    fn dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_422), (2025, 11, 30));
        assert!(default_name().starts_with("stackyard-workspace-"));
    }

    #[test]
    fn moves_sites_and_settings() {
        let home = crate::testutil::tempdir();
        let dir = home.join("Code/blog");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), "hello").unwrap();
        std::fs::write(home.join("settings.toml"), "").unwrap();
        let site = Site {
            name: "blog".into(),
            tld: ".stack".into(),
            path: dir,
            runtime: SiteRuntime::Static,
            https: true,
            dev_server: false,
            settings: Default::default(),
        };
        let file = home.join("ws.zip");
        let mut steps = 0;
        let contents = export(&home, std::slice::from_ref(&site), &file, &mut |_| {
            steps += 1
        })
        .unwrap();
        assert!(steps > 0);
        assert_eq!(contents.sites.len(), 1);
        assert!(contents.has_settings);
        assert_eq!(read(&file).unwrap(), contents);

        // A new computer.
        let other = crate::testutil::tempdir();
        std::fs::write(
            other.join("settings.toml"),
            format!(
                "sites_folder = {:?}\n",
                other.join("Sites").display().to_string()
            ),
        )
        .unwrap();
        let choice = ImportChoice {
            sites: vec!["blog.stack".into()],
            settings: false,
        };
        let summary = import(&other, &file, &choice, &[], &mut |_| {}).unwrap();
        assert_eq!(summary.added, vec!["blog.stack".to_string()], "{summary:?}");
        let store = SiteStore::load_from(&other.join("sites.toml")).unwrap();
        let added = &store.list()[0];
        assert_eq!(
            std::fs::read_to_string(added.path.join("index.html")).unwrap(),
            "hello"
        );
        // Never over a site that is there.
        let again = import(&other, &file, &choice, &["blog.stack".into()], &mut |_| {}).unwrap();
        assert!(again.added.is_empty());
        assert_eq!(again.skipped.len(), 1);
        assert!(read(&home.join("Code/blog/index.html")).is_err());
    }
}
