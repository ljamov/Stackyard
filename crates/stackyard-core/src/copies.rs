//! Copies of a site to try changes on, beside the site itself: a redesign
//! of `shop.stack` at `redesign.shop.stack`, with its own folder
//! (`shop@redesign`) and its own database (`shop_redesign`), for any kind
//! of site. When the copy is right, its changes are merged back into the
//! site, and the copy can go.
//!
//! When a copy is made, both folders are listed with a checksum per file
//! (the *base*). A merge compares each side with its base: what changed in
//! the copy goes to the site, and a file the site changed too, differently,
//! is a conflict that is only taken when picked. The files a merge is about
//! to replace or delete are kept first, so it can be undone.
//!
//! The database is not merged row by row; replacing the site's database
//! with the copy's is a separate choice, taken after a backup of it.
//!
//! WordPress sites have stagings for this (see [`crate::wordpress::staging`]),
//! which also rewrite addresses inside the database and merge settings.
//!
//! `node_modules` is shared with the site through a link instead of being
//! copied, so a copy of a Node project is made in seconds; Git's own folder
//! stays with the site.
//!
//! Kept under `copies/<copy domain>/` in Stackyard's home.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::databases::Client;
use crate::settings::{read_toml, write_toml};
use crate::sites::{Site, SiteDatabase, SiteStore};
use crate::wordpress::copy::{copy_file, copy_tree};
use crate::wordpress::snapshot::{self, FileEntry, Manifest};
use crate::{domain, sitepack, Error, Result};

const INFO: &str = "copy.toml";
const BASE_SITE: &str = "base-site.json";
const BASE_COPY: &str = "base-copy.json";
/// Folders shared with the site through a link.
const SHARED: &[&str] = &["node_modules"];
/// Folders a copy leaves out.
const LEFT_OUT: &[&str] = &[".git"];
/// Files each side keeps for itself: the copy's `.env` points at its own
/// address and database, so it never goes to the site.
const KEPT_APART: &[&str] = &[".env"];

fn fail(message: impl Into<String>) -> Error {
    Error::Project(message.into())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Copies a file, making the folders it goes in.
fn copy_into(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(io(dir))?;
    }
    copy_file(from, to).map(|_| ()).map_err(io(to))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyInfo {
    /// `redesign`.
    pub name: String,
    /// `redesign.shop.stack`.
    pub domain: String,
    /// `shop.stack`.
    pub parent: String,
    pub folder: PathBuf,
    /// Milliseconds since 1970.
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<SiteDatabase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_database: Option<SiteDatabase>,
    /// Folders linked to the site's instead of copied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<String>,
    /// Milliseconds since 1970 of the last merge into the site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<u64>,
}

pub fn dir(home: &Path, domain: &str) -> PathBuf {
    home.join("copies").join(domain)
}

fn load_info(home: &Path, domain: &str) -> Result<Option<CopyInfo>> {
    read_toml(&dir(home, domain).join(INFO))
}

fn save_info(home: &Path, info: &CopyInfo) -> Result<()> {
    write_toml(&dir(home, &info.domain).join(INFO), info)
}

/// The copy `domain` is, if it is one.
pub fn get(home: &Path, domain: &str) -> Option<CopyInfo> {
    load_info(home, domain).ok().flatten()
}

/// Every copy, or only the copies of `parent`, oldest first.
pub fn list(home: &Path, parent: Option<&str>) -> Vec<CopyInfo> {
    let Ok(entries) = std::fs::read_dir(home.join("copies")) else {
        return Vec::new();
    };
    let mut out: Vec<CopyInfo> = entries
        .flatten()
        .filter_map(|e| get(home, &e.file_name().to_string_lossy()))
        .filter(|c| parent.is_none_or(|p| c.parent == p))
        .collect();
    out.sort_by_key(|c| c.created);
    out
}

fn read_manifest(path: &Path) -> Manifest {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write_manifest(path: &Path, manifest: &Manifest) -> Result<()> {
    let bytes = serde_json::to_vec(manifest).map_err(|e| fail(e.to_string()))?;
    std::fs::write(path, bytes).map_err(io(path))
}

/// The folder, address and database a copy named `name` would get.
fn place(store: &SiteStore, parent: &Site, name: &str) -> Result<(String, PathBuf)> {
    domain::validate_site_name(name)?;
    let domain = format!("{name}.{}", parent.domain());
    if store.list().iter().any(|s| s.domain() == domain) {
        return Err(Error::SiteExists(domain));
    }
    let base = parent
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| parent.name.clone());
    let folder = parent.path.with_file_name(format!("{base}@{name}"));
    if folder.exists() {
        return Err(fail(format!(
            "{} already exists; pick another name or move that folder",
            folder.display()
        )));
    }
    Ok((domain, folder))
}

/// A free port for a copy of a Node site, whose dev server Stackyard runs.
fn free_port(store: &SiteStore, from: u16) -> u16 {
    let taken: Vec<u16> = store
        .list()
        .iter()
        .filter_map(|s| s.runtime.port())
        .collect();
    (from.saturating_add(1)..from.saturating_add(200))
        .find(|p| !taken.contains(p) && crate::ports::is_free(*p))
        .unwrap_or(from.saturating_add(1))
}

/// Sets `KEY=value` in `.env` text, where it is or at the end.
fn set_env(text: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let is_key = line
                .trim_start()
                .strip_prefix(key)
                .is_some_and(|r| r.trim_start().starts_with('='));
            if is_key && !found {
                found = true;
                format!("{key}={value}")
            } else {
                line.to_string()
            }
        })
        .collect();
    if !found {
        lines.push(format!("{key}={value}"));
    }
    lines.join("\n") + "\n"
}

/// Points the copy's `.env` at its own address and database.
fn adjust_env(folder: &Path, url: &str, database: Option<&str>) -> Result<()> {
    let path = folder.join(".env");
    let Ok(mut text) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    for key in ["APP_URL", "SITE_URL", "BASE_URL"] {
        if text
            .lines()
            .any(|l| l.trim_start().starts_with(&format!("{key}=")))
        {
            text = set_env(&text, key, url);
        }
    }
    if let Some(db) = database {
        text = set_env(&text, "DB_DATABASE", db);
    }
    std::fs::write(&path, text).map_err(io(&path))
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NewCopy {
    /// The site's domain, e.g. `shop.stack`.
    pub parent: String,
    /// `redesign` for `redesign.shop.stack`.
    pub name: String,
    /// Copy the site's database too (MySQL and MariaDB).
    pub database: bool,
}

/// Makes a copy. The site's database server must be running when its
/// database is copied.
pub fn create(home: &Path, new: &NewCopy, progress: &mut dyn FnMut(String)) -> Result<CopyInfo> {
    let mut store = SiteStore::load_from(&home.join("sites.toml"))?;
    let parent = store
        .list()
        .iter()
        .find(|s| s.domain() == new.parent)
        .cloned()
        .ok_or_else(|| Error::SiteNotFound(new.parent.clone()))?;
    if crate::wordpress::root_of(&parent.path).is_some() {
        return Err(fail(
            "WordPress sites have stagings for this, which also change addresses inside the database: WordPress › Environments",
        ));
    }
    let name = new.name.trim().to_lowercase();
    let (domain, folder) = place(&store, &parent, &name)?;

    let parent_database = sitepack::site_database(&parent);
    let database = match (&parent_database, new.database) {
        (Some(db), true) if db.server == "mysql" => {
            let client = Client::open(home)?;
            let wanted = format!("{}_{}", db.name, crate::starters::database_name(&name));
            crate::databases::check_name(&wanted)?;
            if client.databases()?.iter().any(|d| d.name == wanted) {
                return Err(fail(format!(
                    "a database named {wanted} already exists; pick another name"
                )));
            }
            Some(SiteDatabase {
                server: "mysql".into(),
                name: wanted,
            })
        }
        (Some(db), true) => {
            return Err(fail(format!(
                "copying a {} database isn't done yet; make the copy without its database",
                if db.server == "postgres" {
                    "PostgreSQL"
                } else {
                    db.server.as_str()
                }
            )))
        }
        _ => None,
    };

    progress(format!("Listing the files of {}…", parent.domain()));
    let base_site = snapshot::manifest(&parent.path)?;
    progress("Copying the files…".into());
    let total = base_site.values().map(|e| e.size).sum::<u64>().max(1);
    let result = copy_tree(&parent.path, &folder, LEFT_OUT, &mut |bytes| {
        if bytes % (8 << 20) < 65_536 {
            progress(format!("Copying the files… {}%", bytes * 100 / total));
        }
    });
    let undo = |folder: &Path| {
        let _ = std::fs::remove_dir_all(folder);
    };
    if let Err(e) = result {
        undo(&folder);
        return Err(io(&folder)(e));
    }
    let mut shared = Vec::new();
    for name in SHARED {
        let target = parent.path.join(name);
        if target.is_dir() {
            crate::projects::make_link(&target, &folder.join(name))?;
            shared.push(name.to_string());
        }
    }

    if let (Some(from), Some(to)) = (&parent_database, &database) {
        progress(format!(
            "Copying the database {} to {}…",
            from.name, to.name
        ));
        let copied = (|| {
            let client = Client::open(home)?;
            let dump = home
                .join("downloads")
                .join(format!("copy-{}.sql.gz", to.name));
            std::fs::create_dir_all(home.join("downloads")).map_err(io(home))?;
            client.dump_to(&from.name, &[], &dump)?;
            let loaded = client.load(&to.name, &dump);
            let _ = std::fs::remove_file(&dump);
            loaded
        })();
        if let Err(e) = copied {
            undo(&folder);
            return Err(e);
        }
    }

    let tld = format!(".{}", parent.domain());
    let mut runtime = parent.runtime.clone();
    if let (Some(port), Some(slot)) = (parent.runtime.port(), runtime.port_mut()) {
        *slot = free_port(&store, port);
    }
    let mut settings = parent.settings.clone();
    settings.database = database.clone();
    settings.lan_port = None;
    let site = Site {
        name: name.clone(),
        tld,
        path: folder.clone(),
        runtime,
        https: parent.https,
        dev_server: parent.dev_server,
        settings,
    };
    adjust_env(
        &folder,
        &site.url(),
        database.as_ref().map(|d| d.name.as_str()),
    )?;
    progress("Listing the copy's files…".into());
    let base_copy = snapshot::manifest(&folder)?;
    store.add(site)?;
    store.save()?;

    let info = CopyInfo {
        name,
        domain: domain.clone(),
        parent: parent.domain(),
        folder,
        created: now_ms(),
        database,
        parent_database,
        shared,
        merged: None,
    };
    std::fs::create_dir_all(dir(home, &domain)).map_err(io(home))?;
    write_manifest(&dir(home, &domain).join(BASE_SITE), &base_site)?;
    write_manifest(&dir(home, &domain).join(BASE_COPY), &base_copy)?;
    save_info(home, &info)?;
    Ok(info)
}

// ---------------------------------------------------------------------------
// Changes and merging

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Added,
    Changed,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    /// Relative to the folders, with `/` between folders.
    pub path: String,
    pub what: What,
    /// The site changed this file too, differently.
    pub conflict: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Changes {
    pub copy: CopyInfo,
    pub files: Vec<FileChange>,
    /// Files the site changed that the copy didn't; a merge keeps them.
    pub site_only: usize,
}

fn same(a: &FileEntry, b: &FileEntry) -> bool {
    match (&a.hash, &b.hash) {
        (Some(x), Some(y)) => x == y,
        _ => a.size == b.size && a.modified == b.modified,
    }
}

fn is_shared(rel: &str, shared: &[String]) -> bool {
    KEPT_APART.contains(&rel)
        || shared
            .iter()
            .any(|s| rel == s || rel.starts_with(&format!("{s}/")))
}

/// What changed from `base` to `now`.
fn diff(base: &Manifest, now: &Manifest, shared: &[String]) -> BTreeMap<String, What> {
    let mut out = BTreeMap::new();
    for (path, entry) in now {
        if is_shared(path, shared) {
            continue;
        }
        match base.get(path) {
            None => {
                out.insert(path.clone(), What::Added);
            }
            Some(old) if !same(old, entry) => {
                out.insert(path.clone(), What::Changed);
            }
            _ => {}
        }
    }
    for path in base.keys() {
        if !now.contains_key(path) && !is_shared(path, shared) {
            out.insert(path.clone(), What::Deleted);
        }
    }
    out
}

struct State {
    info: CopyInfo,
    parent: PathBuf,
    base_site: Manifest,
    base_copy: Manifest,
    now_site: Manifest,
    now_copy: Manifest,
}

fn state(home: &Path, domain: &str) -> Result<State> {
    let info = load_info(home, domain)?.ok_or_else(|| fail(format!("{domain} is not a copy")))?;
    let store = SiteStore::load_from(&home.join("sites.toml"))?;
    let parent = store
        .list()
        .iter()
        .find(|s| s.domain() == info.parent)
        .map(|s| s.path.clone())
        .ok_or_else(|| Error::SiteNotFound(info.parent.clone()))?;
    let d = dir(home, domain);
    let base_site = read_manifest(&d.join(BASE_SITE));
    let base_copy = read_manifest(&d.join(BASE_COPY));
    let now_site = snapshot::manifest_with(&parent, &base_site)?;
    let now_copy = snapshot::manifest_with(&info.folder, &base_copy)?;
    Ok(State {
        info,
        parent,
        base_site,
        base_copy,
        now_site,
        now_copy,
    })
}

fn changes_of(s: &State) -> Changes {
    let in_copy = diff(&s.base_copy, &s.now_copy, &s.info.shared);
    let in_site = diff(&s.base_site, &s.now_site, &s.info.shared);
    let files = in_copy
        .iter()
        .map(|(path, what)| {
            let conflict = match in_site.get(path) {
                None => false,
                Some(What::Deleted) => *what != What::Deleted,
                Some(_) => match (s.now_site.get(path), s.now_copy.get(path)) {
                    (Some(a), Some(b)) => !same(a, b),
                    _ => true,
                },
            };
            FileChange {
                path: path.clone(),
                what: *what,
                conflict,
                size: s.now_copy.get(path).map_or(0, |e| e.size),
            }
        })
        .collect();
    let site_only = in_site.keys().filter(|p| !in_copy.contains_key(*p)).count();
    Changes {
        copy: s.info.clone(),
        files,
        site_only,
    }
}

/// What the copy changed since it was made or last merged.
pub fn changes(home: &Path, domain: &str) -> Result<Changes> {
    Ok(changes_of(&state(home, domain)?))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UndoFile {
    path: String,
    /// The file was kept (it existed in the site); else it was added.
    kept: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UndoList {
    created: u64,
    #[serde(default)]
    files: Vec<UndoFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Merged {
    pub files: usize,
    /// Conflicts left out because they weren't picked.
    pub skipped: usize,
    /// For [`undo`].
    pub undo: String,
}

fn safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Takes the copy's changes into the site: every change that isn't a
/// conflict, and the conflicts in `take` (paths). Files the site has that
/// are about to change are kept first, for [`undo`].
pub fn merge(home: &Path, domain: &str, take: &[String]) -> Result<Merged> {
    let mut s = state(home, domain)?;
    let changes = changes_of(&s);
    let undo_id = now_ms().to_string();
    let undo_dir = dir(home, domain).join("undo").join(&undo_id);
    let mut list = UndoList {
        created: now_ms(),
        files: Vec::new(),
    };
    let (mut files, mut skipped) = (0, 0);
    for change in &changes.files {
        if change.conflict && !take.contains(&change.path) {
            skipped += 1;
            continue;
        }
        if !safe_rel(&change.path) {
            continue;
        }
        let target = s.parent.join(&change.path);
        let kept = target.is_file();
        if kept {
            let saved = undo_dir.join(&change.path);
            copy_into(&target, &saved)?;
        }
        list.files.push(UndoFile {
            path: change.path.clone(),
            kept,
        });
        match change.what {
            What::Added | What::Changed => {
                let from = s.info.folder.join(&change.path);
                copy_into(&from, &target)?;
            }
            What::Deleted => {
                if kept {
                    std::fs::remove_file(&target).map_err(io(&target))?;
                }
            }
        }
        // Both sides now agree on this file: it is the new base.
        match s.now_copy.get(&change.path) {
            Some(entry) => {
                s.base_copy.insert(change.path.clone(), entry.clone());
                let meta = std::fs::metadata(&target).map_err(io(&target))?;
                let site_entry = snapshot::entry_of(&target, &change.path, &meta)?;
                s.base_site.insert(change.path.clone(), site_entry);
            }
            None => {
                s.base_copy.remove(&change.path);
                s.base_site.remove(&change.path);
            }
        }
        files += 1;
    }
    std::fs::create_dir_all(&undo_dir).map_err(io(&undo_dir))?;
    let undo_file = undo_dir.join("undo.json");
    let bytes = serde_json::to_vec(&list).map_err(|e| fail(e.to_string()))?;
    std::fs::write(&undo_file, bytes).map_err(io(&undo_file))?;
    let d = dir(home, domain);
    write_manifest(&d.join(BASE_SITE), &s.base_site)?;
    write_manifest(&d.join(BASE_COPY), &s.base_copy)?;
    s.info.merged = Some(now_ms());
    save_info(home, &s.info)?;
    Ok(Merged {
        files,
        skipped,
        undo: undo_id,
    })
}

/// Puts back the site's files as they were before the merge `id`.
pub fn undo(home: &Path, domain: &str, id: &str) -> Result<usize> {
    if !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(fail("not a merge"));
    }
    let info = load_info(home, domain)?.ok_or_else(|| fail(format!("{domain} is not a copy")))?;
    let store = SiteStore::load_from(&home.join("sites.toml"))?;
    let parent = store
        .list()
        .iter()
        .find(|s| s.domain() == info.parent)
        .map(|s| s.path.clone())
        .ok_or_else(|| Error::SiteNotFound(info.parent.clone()))?;
    let undo_dir = dir(home, domain).join("undo").join(id);
    let list: UndoList =
        serde_json::from_slice(&std::fs::read(undo_dir.join("undo.json")).map_err(io(&undo_dir))?)
            .map_err(|e| fail(e.to_string()))?;
    let mut done = 0;
    for file in &list.files {
        if !safe_rel(&file.path) {
            continue;
        }
        let target = parent.join(&file.path);
        if file.kept {
            copy_into(&undo_dir.join(&file.path), &target)?;
        } else {
            let _ = std::fs::remove_file(&target);
        }
        done += 1;
    }
    // The base is listed again from both folders, so the copy's changes
    // show as not merged.
    let d = dir(home, domain);
    write_manifest(&d.join(BASE_SITE), &snapshot::manifest(&parent)?)?;
    let _ = std::fs::remove_dir_all(&undo_dir);
    Ok(done)
}

/// Replaces the site's database with the copy's, after a backup of the
/// site's (listed in Databases › Backups).
pub fn merge_database(home: &Path, domain: &str) -> Result<String> {
    let info = load_info(home, domain)?.ok_or_else(|| fail(format!("{domain} is not a copy")))?;
    let (Some(from), Some(to)) = (&info.database, &info.parent_database) else {
        return Err(fail("this copy has no database of its own"));
    };
    let client = Client::open(home)?;
    let backup = client.backup(&to.name)?;
    let dump = home
        .join("downloads")
        .join(format!("merge-{}.sql.gz", from.name));
    std::fs::create_dir_all(home.join("downloads")).map_err(io(home))?;
    client.dump_to(&from.name, &[], &dump)?;
    // Tables only the site had would stay behind a plain load.
    client.drop(&to.name)?;
    client.create(&to.name)?;
    let loaded = client.load(&to.name, &dump);
    let _ = std::fs::remove_file(&dump);
    if let Err(e) = loaded {
        let _ = client.restore(&to.name, &backup.file, None);
        return Err(e);
    }
    Ok(backup.file)
}

/// Removes the copy: its site, its folder and its database.
pub fn remove(home: &Path, domain: &str) -> Result<()> {
    let info = load_info(home, domain)?.ok_or_else(|| fail(format!("{domain} is not a copy")))?;
    let mut store = SiteStore::load_from(&home.join("sites.toml"))?;
    if store.list().iter().any(|s| s.domain() == domain) {
        store.remove(domain)?;
        store.save()?;
    }
    for name in &info.shared {
        crate::projects::remove_link(&info.folder.join(name))?;
    }
    if info.folder.exists() {
        std::fs::remove_dir_all(&info.folder).map_err(io(&info.folder))?;
    }
    if let Some(db) = &info.database {
        if let Ok(client) = Client::open(home) {
            let _ = client.drop(&db.name);
        }
    }
    let d = dir(home, domain);
    std::fs::remove_dir_all(&d).map_err(io(&d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::SiteRuntime;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn setup() -> (PathBuf, PathBuf) {
        let home = crate::testutil::tempdir();
        let code = crate::testutil::tempdir();
        let site = code.join("shop");
        write(&site.join("index.php"), "<?php echo 'shop';");
        write(&site.join("css/app.css"), "body{}");
        write(&site.join("old.txt"), "old");
        write(
            &site.join(".env"),
            "APP_URL=https://shop.stack\nAPP_NAME=Shop\n",
        );
        write(&site.join(".git/HEAD"), "ref: refs/heads/main");
        let mut store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        store
            .add(Site {
                name: "shop".into(),
                tld: ".stack".into(),
                path: site.clone(),
                runtime: SiteRuntime::Static,
                https: true,
                dev_server: false,
                settings: Default::default(),
            })
            .unwrap();
        store.save().unwrap();
        (home, site)
    }

    #[test]
    fn copies_merges_and_undoes() {
        let (home, site) = setup();
        let new = NewCopy {
            parent: "shop.stack".into(),
            name: "redesign".into(),
            database: false,
        };
        let info = create(&home, &new, &mut |_| {}).unwrap();
        assert_eq!(info.domain, "redesign.shop.stack");
        assert!(info.folder.ends_with("shop@redesign"));
        assert!(info.folder.join("css/app.css").is_file());
        assert!(
            !info.folder.join(".git").exists(),
            "Git stays with the site"
        );
        let env = std::fs::read_to_string(info.folder.join(".env")).unwrap();
        assert!(env.contains("APP_URL=https://redesign.shop.stack"), "{env}");
        let store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        assert!(store
            .list()
            .iter()
            .any(|s| s.domain() == "redesign.shop.stack"));
        assert_eq!(list(&home, Some("shop.stack")).len(), 1);
        assert!(changes(&home, &info.domain).unwrap().files.is_empty());

        // The copy changes, adds and deletes; the site changes one file too.
        write(&info.folder.join("css/app.css"), "body{color:red}");
        write(&info.folder.join("new.html"), "<p>new</p>");
        std::fs::remove_file(info.folder.join("old.txt")).unwrap();
        write(&info.folder.join("index.php"), "<?php echo 'redesign';");
        write(&site.join("index.php"), "<?php echo 'hotfix';");

        let found = changes(&home, &info.domain).unwrap();
        let by = |p: &str| found.files.iter().find(|c| c.path == p).cloned().unwrap();
        assert_eq!(by("css/app.css").what, What::Changed);
        assert!(!by("css/app.css").conflict);
        assert_eq!(by("new.html").what, What::Added);
        assert_eq!(by("old.txt").what, What::Deleted);
        assert!(by("index.php").conflict);
        assert_eq!(found.site_only, 0);

        // The conflict is left out unless picked; .env never goes.
        let merged = merge(&home, &info.domain, &[]).unwrap();
        assert_eq!(merged.skipped, 1);
        assert_eq!(merged.files, 3);
        assert_eq!(
            std::fs::read_to_string(site.join("css/app.css")).unwrap(),
            "body{color:red}"
        );
        assert!(site.join("new.html").is_file());
        assert!(!site.join("old.txt").exists());
        assert!(std::fs::read_to_string(site.join("index.php"))
            .unwrap()
            .contains("hotfix"));
        assert!(std::fs::read_to_string(site.join(".env"))
            .unwrap()
            .contains("https://shop.stack"));

        // What was merged no longer shows; the conflict still does.
        let after = changes(&home, &info.domain).unwrap();
        let paths: Vec<&str> = after.files.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec!["index.php"]);

        undo(&home, &info.domain, &merged.undo).unwrap();
        assert_eq!(
            std::fs::read_to_string(site.join("css/app.css")).unwrap(),
            "body{}"
        );
        assert!(!site.join("new.html").exists());
        assert!(site.join("old.txt").is_file());

        // Picking the conflict takes the copy's version.
        merge(&home, &info.domain, &["index.php".into()]).unwrap();
        assert!(std::fs::read_to_string(site.join("index.php"))
            .unwrap()
            .contains("redesign"));

        remove(&home, &info.domain).unwrap();
        assert!(!info.folder.exists());
        assert!(site.join("index.php").is_file());
        assert!(list(&home, None).is_empty());
        let store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn refuses_taken_names_and_bad_paths() {
        let (home, site) = setup();
        std::fs::create_dir_all(site.with_file_name("shop@try")).unwrap();
        let new = NewCopy {
            parent: "shop.stack".into(),
            name: "try".into(),
            database: false,
        };
        assert!(create(&home, &new, &mut |_| {}).is_err());
        let bad = NewCopy {
            name: "../x".into(),
            ..new
        };
        assert!(create(&home, &bad, &mut |_| {}).is_err());
        assert!(!safe_rel("../etc"));
        assert!(safe_rel("a/b.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn node_modules_is_shared_not_copied() {
        let (home, site) = setup();
        write(&site.join("node_modules/pkg/index.js"), "x");
        let new = NewCopy {
            parent: "shop.stack".into(),
            name: "try".into(),
            database: false,
        };
        let info = create(&home, &new, &mut |_| {}).unwrap();
        assert_eq!(info.shared, vec!["node_modules".to_string()]);
        let meta = std::fs::symlink_metadata(info.folder.join("node_modules")).unwrap();
        assert!(meta.file_type().is_symlink());
        assert!(changes(&home, &info.domain)
            .unwrap()
            .files
            .iter()
            .all(|c| !c.path.starts_with("node_modules")));
        remove(&home, &info.domain).unwrap();
        assert!(site.join("node_modules/pkg/index.js").is_file());
    }
}
