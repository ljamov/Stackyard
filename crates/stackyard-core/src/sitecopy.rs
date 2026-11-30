//! Copies of sites, and changes that touch a site's address:
//!
//! - Duplicate: a copy of a site (files, settings and database) under a new
//!   name, with its own database.
//! - Blueprints: a site saved as a starting point (a site file in
//!   `blueprints/`), and new sites made from one.
//! - Change address: a new name for a site, with WordPress's database
//!   pointed at the new address.
//! - WordPress reset: a backup, then an empty database, so WordPress's
//!   install page starts afresh with the files kept.
//!
//! A WordPress copy gets its own database in `wp-config.php` and the old
//! address replaced with the new one in its database (serialized data kept
//! intact).

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::databases::Client;
use crate::sitepack::{self, ImportOptions, PackStep};
use crate::sites::{Site, SiteStore};
use crate::{domain, wordpress, Error, Result};

/// A database name for `site` that the server doesn't have yet:
/// `shop_copy`, then `shop_copy_2` and on.
fn free_database_name(home: &Path, server: &str, base: &str) -> Result<String> {
    let base = crate::starters::database_name(base);
    let client = Client::open_server(home, Some(server))?;
    let taken: Vec<String> = client.databases()?.into_iter().map(|d| d.name).collect();
    Ok((1..1000)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base}_{n}")
            }
        })
        .find(|name| !taken.contains(name))
        .unwrap_or(base))
}

/// A new site from a site file (a duplicate's temporary file or a
/// blueprint): its own folder, name and database. Returns the site and
/// anything that needs the user's attention.
pub fn from_pack(
    home: &Path,
    pack: &Path,
    name: &str,
    path: Option<PathBuf>,
    progress: &mut dyn FnMut(PackStep),
) -> Result<(Site, Vec<String>)> {
    domain::validate_site_name(name)?;
    let manifest = sitepack::read_manifest(pack)?;
    let database = match &manifest.database {
        Some(db) => Some(free_database_name(home, &db.server, name)?),
        None => None,
    };
    let (site, warning) = sitepack::import(
        home,
        pack,
        ImportOptions {
            name: Some(name.to_string()),
            path,
            database: database.clone(),
        },
        progress,
    )?;
    let mut notes: Vec<String> = warning.into_iter().collect();
    if let (Some(database), true) = (&database, wordpress::is_wordpress(&site.path)) {
        if let Err(e) = point_wordpress(home, &site, database) {
            notes.push(format!("WordPress still needs its address changed: {e}"));
        }
    }
    Ok((site, notes))
}

/// `wp-config.php` names the copy's database, and the address in the
/// database becomes the copy's.
fn point_wordpress(home: &Path, site: &Site, database: &str) -> Result<()> {
    let wp = wordpress::WpSite::open(site)?;
    let text = std::fs::read_to_string(&wp.config_file).map_err(|source| Error::Io {
        path: wp.config_file.clone(),
        source,
    })?;
    let changed =
        wordpress::config::set_define(&text, "DB_NAME", &wordpress::config::quote(database));
    std::fs::write(&wp.config_file, changed).map_err(|source| Error::Io {
        path: wp.config_file.clone(),
        source,
    })?;
    let wp = wordpress::WpSite::open(site)?;
    readdress(home, &wp, &site.url())
}

/// Replaces WordPress's own address in its database with `to`.
fn readdress(home: &Path, wp: &wordpress::WpSite, to: &str) -> Result<()> {
    let from = wordpress::home_url(home, wp);
    if from.trim_end_matches('/') != to.trim_end_matches('/') && !from.is_empty() {
        wordpress::search_replace(home, wp, &from, to, true, false)?;
    }
    Ok(())
}

/// A copy of `site` named `name`, in a new folder beside the sites.
pub fn duplicate(
    home: &Path,
    site: &Site,
    name: &str,
    progress: &mut dyn FnMut(PackStep),
) -> Result<(Site, Vec<String>)> {
    let temp = home
        .join("downloads")
        .join(format!("duplicate-{}.zip", site.key()));
    sitepack::pack(home, site, &temp, progress)?;
    let made = from_pack(home, &temp, name, None, progress);
    let _ = std::fs::remove_file(&temp);
    made
}

// ---------------------------------------------------------------------------
// Blueprints

#[derive(Debug, Clone, Serialize)]
pub struct Blueprint {
    /// The file name in `blueprints/`, which is also its id.
    pub id: String,
    pub name: String,
    /// What the site was made with, e.g. `PHP 8.4`.
    pub runtime: String,
    pub has_database: bool,
    pub size: u64,
    /// Milliseconds since 1970.
    pub created: u64,
}

pub fn blueprints_dir(home: &Path) -> PathBuf {
    home.join("blueprints")
}

fn blueprint_path(home: &Path, id: &str) -> Result<PathBuf> {
    let plain = id.ends_with(".zip") && !id.contains(['/', '\\', ':']) && !id.starts_with('.');
    if !plain {
        return Err(Error::Shell(format!("{id:?} is not a blueprint")));
    }
    let path = blueprints_dir(home).join(id);
    if !path.is_file() {
        return Err(Error::Shell(format!("no blueprint {id}")));
    }
    Ok(path)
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
        "blueprint".into()
    } else {
        s
    }
}

/// Saves `site` as a blueprint called `title` (replacing one of that name).
pub fn save_blueprint(
    home: &Path,
    site: &Site,
    title: &str,
    progress: &mut dyn FnMut(PackStep),
) -> Result<Blueprint> {
    let id = format!("{}.zip", slug(title));
    let path = blueprints_dir(home).join(&id);
    sitepack::pack(home, site, &path, progress)?;
    let names = names_file(home);
    let mut map = read_names(home);
    map.insert(id.clone(), title.trim().to_string());
    let _ = std::fs::write(&names, toml::to_string(&map).unwrap_or_default());
    describe(home, &id)?.ok_or_else(|| Error::Shell("the blueprint was not saved".into()))
}

fn names_file(home: &Path) -> PathBuf {
    blueprints_dir(home).join("names.toml")
}

fn read_names(home: &Path) -> std::collections::BTreeMap<String, String> {
    std::fs::read_to_string(names_file(home))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

fn describe(home: &Path, id: &str) -> Result<Option<Blueprint>> {
    let path = blueprints_dir(home).join(id);
    let Ok(manifest) = sitepack::read_manifest(&path) else {
        return Ok(None);
    };
    let names = read_names(home);
    let runtime = match (
        manifest.site.runtime.kind(),
        manifest.site.runtime.version(),
    ) {
        (Some(kind), Some(v)) => format!("{} {v}", crate::catalog::runtime(kind).name),
        _ => "Static".into(),
    };
    Ok(Some(Blueprint {
        id: id.to_string(),
        name: names
            .get(id)
            .cloned()
            .unwrap_or_else(|| manifest.site.name.clone()),
        runtime,
        has_database: manifest.database.is_some(),
        size: std::fs::metadata(&path).map_or(0, |m| m.len()),
        created: manifest.created,
    }))
}

/// Every blueprint, newest first.
pub fn blueprints(home: &Path) -> Vec<Blueprint> {
    let mut list: Vec<Blueprint> = std::fs::read_dir(blueprints_dir(home))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| n.ends_with(".zip"))
        .filter_map(|id| describe(home, &id).ok().flatten())
        .collect();
    list.sort_by_key(|b| std::cmp::Reverse(b.created));
    list
}

pub fn remove_blueprint(home: &Path, id: &str) -> Result<()> {
    let path = blueprint_path(home, id)?;
    std::fs::remove_file(&path).map_err(|source| Error::Io { path, source })?;
    let mut map = read_names(home);
    if map.remove(id).is_some() {
        let _ = std::fs::write(names_file(home), toml::to_string(&map).unwrap_or_default());
    }
    Ok(())
}

/// A new site called `name` from a blueprint.
pub fn from_blueprint(
    home: &Path,
    id: &str,
    name: &str,
    path: Option<PathBuf>,
    progress: &mut dyn FnMut(PackStep),
) -> Result<(Site, Vec<String>)> {
    let pack = blueprint_path(home, id)?;
    from_pack(home, &pack, name, path, progress)
}

// ---------------------------------------------------------------------------
// Address and reset

/// Gives the site a new name (`shop.stack` → `store.stack`). A WordPress
/// site's database follows. Returns the site as it is now.
pub fn change_address(home: &Path, domain: &str, new_name: &str) -> Result<(Site, Vec<String>)> {
    let new_name = new_name.trim().to_ascii_lowercase();
    domain::validate_site_name(&new_name)?;
    let mut store = SiteStore::load_from(&home.join("sites.toml"))?;
    let before = store.get_mut(domain)?.clone();
    let new_domain = domain::site_domain(&new_name, &before.tld);
    if new_domain == before.domain() {
        return Ok((before, Vec::new()));
    }
    if store.list().iter().any(|s| s.domain() == new_domain) {
        return Err(Error::SiteExists(new_domain));
    }
    let site = store.get_mut(domain)?;
    site.name = new_name;
    let after = site.clone();
    store.save()?;
    wordpress::env::rename(home, &before.domain(), &after.domain());
    let mut notes = Vec::new();
    if wordpress::is_wordpress(&after.path) {
        let done =
            wordpress::WpSite::open(&after).and_then(|wp| readdress(home, &wp, &after.url()));
        if let Err(e) = done {
            notes.push(format!(
                "WordPress still has the old address in its database ({e}); use WordPress › Search and replace"
            ));
        }
    }
    Ok((after, notes))
}

/// Backs up a WordPress site, then empties its database so WordPress's
/// install page starts afresh. Files, plugins and uploads stay. Returns the
/// backup's file name.
pub fn reset_wordpress(
    home: &Path,
    site: &Site,
    progress: &mut dyn FnMut(PackStep),
) -> Result<String> {
    let wp = wordpress::WpSite::open(site)?;
    let database = wp.database()?;
    let client = wp.client(home)?;
    let packed = sitepack::backup(home, site, progress)?;
    client.drop(&database)?;
    client.create(&database)?;
    Ok(packed
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blueprint_ids_are_plain_file_names() {
        let home = crate::testutil::tempdir();
        assert!(blueprint_path(&home, "../sites.toml").is_err());
        assert!(blueprint_path(&home, "x.zip").is_err());
        assert_eq!(slug("My Shop!"), "my-shop");
        assert!(blueprints(&home).is_empty());
    }

    #[test]
    fn change_address_renames_and_refuses_taken_names() {
        let home = crate::testutil::tempdir();
        let dir = home.join("Code/shop");
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        for (name, path) in [("shop", dir.clone()), ("other", home.join("Code"))] {
            store
                .add(Site {
                    name: name.into(),
                    tld: ".stack".into(),
                    path,
                    runtime: crate::sites::SiteRuntime::Static,
                    https: true,
                    dev_server: false,
                    settings: Default::default(),
                })
                .unwrap();
        }
        store.save().unwrap();
        let (site, notes) = change_address(&home, "shop.stack", "Store").unwrap();
        assert_eq!(site.domain(), "store.stack");
        assert!(notes.is_empty());
        assert!(change_address(&home, "store.stack", "other").is_err());
        let store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        assert!(store.list().iter().any(|s| s.domain() == "store.stack"));
    }
}
