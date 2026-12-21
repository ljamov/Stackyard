//! "Delete completely": the files Stackyard keeps about a site in its own
//! data folder (backups, settings, logs, certificates), found and removed
//! once the site itself is gone.

use std::path::{Path, PathBuf};

/// The folders and files kept about `domain` that exist now. `database`
/// adds that database's backups, unless its name is one of the backups
/// folder's own (`sites`, `live`).
pub fn leftovers(home: &Path, domain: &str, database: Option<&str>) -> Vec<PathBuf> {
    if !plain_name(domain) {
        return Vec::new();
    }
    let mut all = vec![
        crate::sitepack::backups_dir(home).join(domain),
        home.join("backups").join("live").join(domain),
        home.join("config").join("sites").join(domain),
        crate::sharelog::log_file(home, domain),
        home.join("logs")
            .join("share")
            .join(format!("{domain}.cleared")),
        home.join("wordpress").join(format!("{domain}.toml")),
        crate::wordpress::env::sync_base_file(home, domain),
        // Caddy keeps its data in data/caddy (XDG_DATA_HOME) under caddy/.
        home.join("data")
            .join("caddy")
            .join("caddy")
            .join("certificates")
            .join("local")
            .join(domain),
    ];
    if let Some(db) = database.filter(|db| plain_name(db) && !matches!(*db, "sites" | "live")) {
        all.push(crate::databases::backups_dir(home).join(db));
    }
    all.retain(|p| p.symlink_metadata().is_ok());
    all
}

/// Removes what `leftovers` found; answers what could not be removed, with
/// why.
pub fn remove(paths: &[PathBuf]) -> Vec<String> {
    let mut failed = Vec::new();
    for path in paths {
        let gone = match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
            Ok(_) => std::fs::remove_file(path),
            Err(_) => Ok(()),
        };
        if let Err(e) = gone {
            failed.push(format!("{}: {e}", path.display()));
        }
    }
    failed
}

/// A name that stays inside the folder it is joined to.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_and_removes_what_is_kept_about_a_site() {
        let home = crate::testutil::tempdir();
        let home = home.as_path();
        let keep = home.join("backups").join("sites").join("other.stack");
        let backups = home.join("backups").join("sites").join("shop.stack");
        let config = home.join("config").join("sites").join("shop.stack");
        let db = home.join("backups").join("shop");
        for dir in [&keep, &backups, &config, &db] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("a.zip"), "x").unwrap();
        }
        std::fs::create_dir_all(home.join("wordpress")).unwrap();
        std::fs::write(home.join("wordpress").join("shop.stack.toml"), "").unwrap();

        let found = leftovers(home, "shop.stack", Some("shop"));
        assert_eq!(found.len(), 4);
        assert!(found.contains(&db));
        assert!(remove(&found).is_empty());
        assert!(leftovers(home, "shop.stack", Some("shop")).is_empty());
        assert!(keep.join("a.zip").exists());
    }

    #[test]
    fn never_leaves_the_data_folder() {
        let home = crate::testutil::tempdir();
        let home = home.as_path();
        std::fs::create_dir_all(home.join("backups").join("sites")).unwrap();
        assert!(leftovers(home, "..", None).is_empty());
        assert!(leftovers(home, "a/../..", None).is_empty());
        let found = leftovers(home, "shop.stack", Some("sites"));
        assert!(found.is_empty());
    }
}
