//! Undo for uploads: before an upload replaces or deletes files on a
//! server, their server copies are kept on this computer, in
//! `remote-backups/<connection>/<id>/files`, with what was done in
//! `kept.json`. Undo puts the old copies back and removes what the upload
//! added. The last [`KEEP`] backups of each connection are kept.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::sync::{Action, Kept, Outcome, PlannedFile, Progress, Reason};
use super::{Connection, Sessions};
use crate::{Error, Result};

/// Backups kept for each connection.
pub const KEEP: usize = 10;

/// One upload that can be undone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    /// Its folder's name: milliseconds when it was made.
    pub id: String,
    pub at: u64,
    pub connection: String,
    #[serde(flatten)]
    pub kept: Kept,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

fn folder(home: &Path, connection: &str) -> PathBuf {
    home.join("remote-backups").join(connection)
}

fn safe_id(id: &str) -> Result<&str> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(Error::Remote(format!("no backup named {id:?}")));
    }
    Ok(id)
}

/// A fresh folder for the next upload's backup, and its id.
pub fn start(home: &Path, connection: &str) -> Result<(String, PathBuf)> {
    let base = folder(home, connection);
    // Milliseconds, one more while taken, so ids sort in the order made.
    let mut at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let newest = list(home, connection).first().map_or(0, |b| order(&b.id));
    at = at.max(newest + 1);
    while base.join(at.to_string()).exists() {
        at += 1;
    }
    let id = at.to_string();
    let files = base.join(&id).join("files");
    std::fs::create_dir_all(&files).map_err(io(&files))?;
    Ok((id, files))
}

/// Records what an upload did; a backup with nothing in it is dropped.
pub fn finish(home: &Path, connection: &str, id: &str, kept: Kept) -> Result<Option<Backup>> {
    let dir = folder(home, connection).join(safe_id(id)?);
    if kept.replaced.is_empty() && kept.added.is_empty() && kept.deleted.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(None);
    }
    let backup = Backup {
        id: id.to_string(),
        at: now(),
        connection: connection.to_string(),
        kept,
    };
    let file = dir.join("kept.json");
    let text = serde_json::to_vec_pretty(&backup).map_err(|e| Error::Remote(e.to_string()))?;
    std::fs::write(&file, text).map_err(io(&file))?;
    prune(home, connection);
    Ok(Some(backup))
}

/// A connection's backups, newest first.
pub fn list(home: &Path, connection: &str) -> Vec<Backup> {
    let Ok(read) = std::fs::read_dir(folder(home, connection)) else {
        return Vec::new();
    };
    let mut out: Vec<Backup> = read
        .flatten()
        .filter_map(|e| std::fs::read(e.path().join("kept.json")).ok())
        .filter_map(|b| serde_json::from_slice(&b).ok())
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(order(&b.id)));
    out
}

/// An id (milliseconds when made) as a number, for sorting.
fn order(id: &str) -> u64 {
    id.parse().unwrap_or(0)
}

fn prune(home: &Path, connection: &str) {
    let base = folder(home, connection);
    for old in list(home, connection).into_iter().skip(KEEP) {
        let _ = std::fs::remove_dir_all(base.join(&old.id));
    }
    // Folders a crash left without a record.
    if let Ok(read) = std::fs::read_dir(&base) {
        for e in read.flatten() {
            let started = e.file_name().to_str().map(order).unwrap_or(0) / 1000;
            let old = started > 0 && now().saturating_sub(started) > 86_400;
            if old && !e.path().join("kept.json").exists() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

pub fn remove(home: &Path, connection: &str, id: &str) -> Result<()> {
    let dir = folder(home, connection).join(safe_id(id)?);
    std::fs::remove_dir_all(&dir).map_err(io(&dir))
}

/// What undoing a backup sends: the kept copies back up, and deletes for
/// what the upload added.
pub fn undo_plan(backup: &Backup) -> Vec<PlannedFile> {
    let up = |path: &String| PlannedFile {
        path: path.clone(),
        action: Action::Upload,
        reason: Reason::Picked,
        size: 0,
    };
    let mut files: Vec<PlannedFile> = backup
        .kept
        .replaced
        .iter()
        .chain(&backup.kept.deleted)
        .map(up)
        .collect();
    files.extend(backup.kept.added.iter().map(|path| PlannedFile {
        path: path.clone(),
        action: Action::DeleteRemote,
        reason: Reason::Picked,
        size: 0,
    }));
    files
}

/// Puts a backup back on the server. The backup is removed once every
/// file went back; otherwise it stays so Undo can be tried again.
pub fn undo(
    home: &Path,
    sessions: &Sessions,
    connection: &Connection,
    id: &str,
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<Outcome> {
    let backup = list(home, &connection.id)
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| Error::Remote(format!("no backup named {id:?}")))?;
    let files_dir = folder(home, &connection.id).join(&backup.id).join("files");
    let files = undo_plan(&backup);
    let outcome = sessions.run_raw(connection, &files_dir, &files, progress)?;
    if outcome.failed.is_empty() && !outcome.stopped {
        let _ = remove(home, &connection.id, id);
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(replaced: &[&str], added: &[&str], deleted: &[&str]) -> Kept {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Kept {
            replaced: v(replaced),
            added: v(added),
            deleted: v(deleted),
            ..Kept::default()
        }
    }

    #[test]
    fn keeps_the_last_ten_and_drops_empty_ones() {
        let home = crate::testutil::tempdir();
        let (id, files) = start(&home, "abc").unwrap();
        assert!(files.is_dir());
        assert!(finish(&home, "abc", &id, Kept::default())
            .unwrap()
            .is_none());
        assert!(!files.exists());
        for i in 0..12 {
            let (id, _) = start(&home, "abc").unwrap();
            let b = finish(&home, "abc", &id, kept(&[&format!("f{i}.php")], &[], &[])).unwrap();
            assert!(b.is_some());
        }
        let all = list(&home, "abc");
        assert_eq!(all.len(), KEEP);
        assert_eq!(all[0].kept.replaced, ["f11.php"]);
        assert!(remove(&home, "abc", "../x").is_err());
    }

    #[test]
    fn undo_puts_back_and_removes_what_was_added() {
        let b = Backup {
            id: "1".into(),
            at: 1,
            connection: "abc".into(),
            kept: kept(&["a.php"], &["new.php"], &["gone.php"]),
        };
        let plan: Vec<(String, Action)> = undo_plan(&b)
            .into_iter()
            .map(|f| (f.path, f.action))
            .collect();
        assert_eq!(
            plan,
            vec![
                ("a.php".into(), Action::Upload),
                ("gone.php".into(), Action::Upload),
                ("new.php".into(), Action::DeleteRemote),
            ]
        );
    }
}
