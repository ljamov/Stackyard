//! Working out which files differ between a site's folder and its folder on
//! a server, then copying them one way.
//!
//! Which files count as changed is up to [`Compare`]. By default a file is
//! copied when its size differs, or when the side being copied from is newer
//! (by more than two seconds, since FTP servers round times). Transfers keep
//! modification times on both sides, so a file that was just copied is seen
//! as the same next time.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{is_relative_inside, join, mtime_of, Remote};
use crate::{Error, Result};

/// More files than any site should have; stops a wrong folder (say `/`)
/// from being walked for ever.
pub(crate) const MAX_FILES: usize = 200_000;
/// Seconds two modification times may differ by and still count as the same.
const SLACK: i64 = 2;
/// Failures in a row after which the server is taken to be gone.
const MAX_FAILURES_IN_A_ROW: usize = 5;
/// Downloads this small or smaller go several at a time, `BATCH` at once;
/// server folders are listed `BATCH` at once too.
const SMALL_FILE: u64 = 512 * 1024;
const BATCH: usize = 16;
/// Ignored names a plan lists; the rest are only left out.
pub const MAX_IGNORED_SHOWN: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// From the site's folder to the server.
    Upload,
    /// From the server to the site's folder.
    Download,
}

/// Which files a transfer copies, like the comparison settings of an FTP
/// program. Files only on the side copied from are copied in every mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Compare {
    /// Different size, or newer on the side copied from.
    #[default]
    Changed,
    /// Newer on the side copied from; size is not looked at.
    Newer,
    /// Different size or a different date, whichever side is newer.
    Different,
    /// Different size; dates are not looked at.
    Size,
    /// Only files missing on the other side; nothing is overwritten.
    Missing,
    /// Every file, even those that look the same.
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Upload,
    Download,
    DeleteRemote,
    DeleteLocal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// Only on the side copied from.
    New,
    /// On both sides, but different.
    Changed,
    /// Only on the side copied to, and deleting was asked for.
    Extra,
    /// Picked by hand.
    Picked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedFile {
    /// Relative to the connection's folders, `/`-separated.
    pub path: String,
    pub action: Action,
    pub reason: Reason,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub direction: Direction,
    pub files: Vec<PlannedFile>,
    /// Bytes to copy.
    pub bytes: u64,
    /// Files that are the same on both sides.
    pub unchanged: usize,
    /// Files that differ but stay as they are on each side: a WordPress
    /// site's own `wp-config.php` and the like (see
    /// [`crate::wordpress::KeptApart`]).
    pub kept_apart: Vec<String>,
    /// Files and folders the ignore list left out, on either side, e.g.
    /// `.claude` or `wp-content/debug.log`; at most [`MAX_IGNORED_SHOWN`].
    pub ignored: Vec<String>,
    /// How many files each side held, for the next compare's estimate.
    #[serde(skip)]
    pub(crate) counted: Counts,
}

/// Files found on each side by a whole-folder compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Counts {
    pub local: Option<usize>,
    pub server: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Local,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum Progress {
    /// Looking through folders on one side; `found` files so far, of about
    /// `expected` when an earlier count gives a guess.
    Scanning {
        side: Side,
        folder: String,
        found: usize,
        expected: Option<usize>,
    },
    /// Copying file `index` (from 0) of `total`; `done` of its `size` bytes so far.
    Transfer {
        index: usize,
        total: usize,
        path: String,
        done: u64,
        size: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Failure {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Outcome {
    /// Files copied or deleted.
    pub done: usize,
    pub bytes: u64,
    pub failed: Vec<Failure>,
    /// Stopped by hand, or after too many failures in a row.
    pub stopped: bool,
    /// The backup that can undo this transfer (see [`super::history`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileInfo {
    pub size: u64,
    pub modified: Option<i64>,
}

pub(crate) struct Sides<'a> {
    pub local: &'a Path,
    pub remote: &'a str,
    pub skip: &'a [String],
    /// Counts from the last compare of these folders, if any.
    pub before: Counts,
}

fn stopped() -> Error {
    Error::Remote("stopped".into())
}

pub(crate) fn plan(
    remote: &mut dyn Remote,
    sides: &Sides,
    direction: Direction,
    compare: Compare,
    delete: bool,
    only: Option<&[String]>,
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<Plan> {
    let mut files = Vec::new();
    let mut unchanged = 0;
    let mut counted = Counts::default();
    let mut ignored = Vec::new();
    if let Some(picked) = only {
        for rel in picked {
            let rel = rel.trim_matches('/');
            if !is_relative_inside(rel) {
                return Err(Error::Remote(format!(
                    "{rel:?} is outside this connection's folder"
                )));
            }
            let found = match direction {
                Direction::Upload => {
                    walk_local(sides.local, rel, sides.skip, None, &mut ignored, progress)?
                }
                Direction::Download => walk_remote(
                    remote,
                    sides.remote,
                    rel,
                    sides.skip,
                    None,
                    &mut ignored,
                    progress,
                )?,
            };
            let action = match direction {
                Direction::Upload => Action::Upload,
                Direction::Download => Action::Download,
            };
            files.extend(found.into_iter().map(|(path, info)| PlannedFile {
                path,
                action,
                reason: Reason::Picked,
                size: info.size,
            }));
        }
    } else {
        let local = walk_local(
            sides.local,
            "",
            sides.skip,
            sides.before.local,
            &mut ignored,
            progress,
        )?;
        // The site folder is mostly a copy of the server's, so its count is
        // a fair guess the first time.
        let guess = sides.before.server.unwrap_or(local.len());
        let server = walk_remote(
            remote,
            sides.remote,
            "",
            sides.skip,
            Some(guess),
            &mut ignored,
            progress,
        )?;
        counted = Counts {
            local: Some(local.len()),
            server: Some(server.len()),
        };
        let (from, to, copy, remove) = match direction {
            Direction::Upload => (&local, &server, Action::Upload, Action::DeleteRemote),
            Direction::Download => (&server, &local, Action::Download, Action::DeleteLocal),
        };
        for (path, source) in from {
            let reason = match to.get(path) {
                None => Some(Reason::New),
                Some(target) if differs(source, target, compare) => Some(Reason::Changed),
                Some(_) => None,
            };
            match reason {
                Some(reason) => files.push(PlannedFile {
                    path: path.clone(),
                    action: copy,
                    reason,
                    size: source.size,
                }),
                None => unchanged += 1,
            }
        }
        if delete {
            files.extend(to.iter().filter(|(path, _)| !from.contains_key(*path)).map(
                |(path, info)| PlannedFile {
                    path: path.clone(),
                    action: remove,
                    reason: Reason::Extra,
                    size: info.size,
                },
            ));
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    let bytes = files
        .iter()
        .filter(|f| matches!(f.action, Action::Upload | Action::Download))
        .map(|f| f.size)
        .sum();
    Ok(Plan {
        direction,
        files,
        bytes,
        unchanged,
        kept_apart: Vec::new(),
        ignored: {
            ignored.sort();
            ignored.dedup();
            ignored.truncate(MAX_IGNORED_SHOWN);
            ignored
        },
        counted,
    })
}

/// Whether the source file should replace the target.
fn differs(source: &FileInfo, target: &FileInfo, compare: Compare) -> bool {
    let sized = source.size != target.size;
    let (newer, dated) = match (source.modified, target.modified) {
        (Some(s), Some(t)) => (s > t + SLACK, (s - t).abs() > SLACK),
        _ => (false, false),
    };
    match compare {
        Compare::Changed => sized || newer,
        Compare::Newer => newer,
        Compare::Different => sized || dated,
        Compare::Size => sized,
        Compare::Missing => false,
        Compare::All => true,
    }
}

/// Whether a relative path is left out by the skip list. A pattern without
/// `/` matches a file or folder name anywhere (`*` and `?` work); one with
/// `/` matches that path from the top of the folder.
pub(crate) fn skipped(rel: &str, skip: &[String]) -> bool {
    skip.iter().any(|pattern| {
        if pattern.contains('/') {
            rel == pattern || rel.starts_with(&format!("{pattern}/"))
        } else {
            rel.split('/').any(|name| wildcard(pattern, name))
        }
    })
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

fn note_ignored(ignored: &mut Vec<String>, path: String) {
    // Both sides add theirs; repeats go when the plan is made.
    if ignored.len() < MAX_IGNORED_SHOWN * 2 {
        ignored.push(path);
    }
}

fn rel_join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// Files under `root/start`, by path relative to `root`.
fn walk_local(
    root: &Path,
    start: &str,
    skip: &[String],
    expected: Option<usize>,
    ignored: &mut Vec<String>,
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<BTreeMap<String, FileInfo>> {
    let mut found = BTreeMap::new();
    let first = root.join(start);
    let meta = match std::fs::metadata(&first) {
        Ok(meta) => meta,
        Err(_) if start.is_empty() => return Ok(found),
        Err(source) => {
            return Err(Error::Io {
                path: first,
                source,
            })
        }
    };
    if meta.is_file() {
        found.insert(
            start.to_string(),
            FileInfo {
                size: meta.len(),
                modified: mtime_of(&meta),
            },
        );
        return Ok(found);
    }
    let mut folders = vec![start.to_string()];
    while let Some(rel) = folders.pop() {
        if !progress(Progress::Scanning {
            side: Side::Local,
            folder: rel.clone(),
            found: found.len(),
            expected,
        }) {
            return Err(stopped());
        }
        let dir = root.join(&rel);
        let entries = std::fs::read_dir(&dir).map_err(super::io_error(&dir))?;
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let child = rel_join(&rel, &name);
            if name.ends_with(".part") {
                continue;
            }
            if skipped(&child, skip) {
                note_ignored(ignored, child);
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Follow links to files, never to folders, which could loop.
            let meta = if kind.is_symlink() {
                match std::fs::metadata(entry.path()) {
                    Ok(m) if m.is_file() => m,
                    _ => continue,
                }
            } else {
                match entry.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                }
            };
            if meta.is_dir() {
                folders.push(child);
            } else if meta.is_file() {
                found.insert(
                    child,
                    FileInfo {
                        size: meta.len(),
                        modified: mtime_of(&meta),
                    },
                );
            }
        }
        if found.len() > MAX_FILES {
            return Err(Error::Remote(format!(
                "{} has more than {MAX_FILES} files; pick a smaller folder",
                root.display()
            )));
        }
    }
    Ok(found)
}

/// Files under `root/start` on the server, by path relative to `root`.
pub(crate) fn walk_remote(
    remote: &mut dyn Remote,
    root: &str,
    start: &str,
    skip: &[String],
    expected: Option<usize>,
    ignored: &mut Vec<String>,
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<BTreeMap<String, FileInfo>> {
    let mut found = BTreeMap::new();
    if !start.is_empty() {
        // A single file: find it in its folder's listing.
        let (parent, name) = start.rsplit_once('/').unwrap_or(("", start));
        let listing = remote.list(&join(root, parent))?;
        match listing.iter().find(|e| e.name == name) {
            Some(entry) if !entry.dir => {
                found.insert(
                    start.to_string(),
                    FileInfo {
                        size: entry.size,
                        modified: entry.modified,
                    },
                );
                return Ok(found);
            }
            Some(_) => {}
            None => return Err(Error::Remote(format!("{start} is not on the server"))),
        }
    }
    let mut folders = vec![start.to_string()];
    while !folders.is_empty() {
        // Several folders are listed at once (SFTP asks for them together).
        let take = folders.len().min(BATCH);
        let batch: Vec<String> = folders.split_off(folders.len() - take);
        if !progress(Progress::Scanning {
            side: Side::Server,
            folder: batch[0].clone(),
            found: found.len(),
            expected,
        }) {
            return Err(stopped());
        }
        let dirs: Vec<String> = batch.iter().map(|rel| join(root, rel)).collect();
        let listed = remote.list_many(&dirs);
        for (rel, listed) in batch.into_iter().zip(listed) {
            let entries = match listed {
                Ok(entries) => entries,
                // Nothing uploaded yet: the folder is made on the first upload.
                Err(_) if rel.is_empty() => return Ok(found),
                Err(e) => return Err(e),
            };
            for entry in entries {
                if entry.name == "." || entry.name == ".." || entry.name.contains('/') {
                    continue;
                }
                if entry.name.ends_with(PART_SUFFIX) {
                    continue;
                }
                let child = rel_join(&rel, &entry.name);
                if skipped(&child, skip) {
                    note_ignored(ignored, child);
                    continue;
                }
                if entry.dir {
                    folders.push(child);
                } else {
                    found.insert(
                        child,
                        FileInfo {
                            size: entry.size,
                            modified: entry.modified,
                        },
                    );
                }
            }
        }
        if found.len() > MAX_FILES {
            return Err(Error::Remote(format!(
                "{root} has more than {MAX_FILES} files; pick a smaller folder"
            )));
        }
    }
    Ok(found)
}

/// Uploads this big or bigger go to a part file first, so a broken-off
/// upload goes on where it stopped and the live file is replaced at once.
pub(crate) const RESUME_FROM: u64 = 8 * 1024 * 1024;
/// Server files this big or bigger are not kept for Undo.
pub(crate) const KEEP_MAX: u64 = 100 * 1024 * 1024;
/// Ends the name of a part file on the server.
pub(crate) const PART_SUFFIX: &str = ".stackyard-part";

/// Where a transfer keeps the server's copies of the files it replaces
/// or deletes, and what it did, so it can be undone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// Relative paths whose old server copy is kept under the backup folder.
    pub replaced: Vec<String>,
    /// Uploaded where nothing was before: removed again on undo.
    pub added: Vec<String>,
    /// Deleted on the server, with their copy kept.
    pub deleted: Vec<String>,
    /// Replaced or deleted without a copy (too big, or unreadable).
    pub not_kept: Vec<String>,
    /// Bytes kept.
    pub bytes: u64,
}

pub(crate) fn run(
    remote: &mut dyn Remote,
    local_root: &Path,
    remote_root: &str,
    files: &[PlannedFile],
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<Outcome> {
    run_keeping(remote, local_root, remote_root, files, None, progress)
}

/// The server's copy of `rel`, saved under `keep_dir` before it is
/// replaced or deleted. False when there was no file to keep.
fn keep_copy(
    remote: &mut dyn Remote,
    remote_root: &str,
    rel: &str,
    keep_dir: &Path,
    kept: &mut Kept,
) -> std::result::Result<bool, Error> {
    let (parent, name) = rel.rsplit_once('/').unwrap_or(("", rel));
    let listed = remote.list(&join(remote_root, parent)).unwrap_or_default();
    let Some(entry) = listed.iter().find(|e| e.name == name && !e.dir) else {
        return Ok(false);
    };
    if entry.size >= KEEP_MAX {
        kept.not_kept.push(rel.to_string());
        return Ok(true);
    }
    let to = keep_dir.join(rel);
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p).map_err(super::io_error(p))?;
    }
    remote.download(&join(remote_root, rel), &to, &mut |_| true)?;
    kept.bytes += entry.size;
    Ok(true)
}

/// Uploads one file. A big one goes to a part file named after its size
/// and date, carrying on from what an earlier try left there, and is
/// renamed over the live file only once complete.
pub(crate) fn upload_file(
    remote: &mut dyn Remote,
    local: &Path,
    target: &str,
    on_bytes: OnBytesFn,
) -> Result<()> {
    let meta = std::fs::metadata(local).map_err(super::io_error(local))?;
    let size = meta.len();
    if size < RESUME_FROM || !remote.can_resume() {
        return remote.upload(local, target, on_bytes);
    }
    let modified = mtime_of(&meta).unwrap_or(0);
    let part = format!("{target}.{size}-{modified}{PART_SUFFIX}");
    let (parent, name) = part.rsplit_once('/').unwrap_or(("", part.as_str()));
    let have = remote
        .list(if parent.is_empty() { "/" } else { parent })
        .ok()
        .and_then(|l| l.into_iter().find(|e| e.name == name && !e.dir))
        .map_or(0, |e| e.size);
    if have > 0 && have < size {
        if remote.append(local, &part, have, on_bytes).is_err() {
            remote.upload(local, &part, &mut |_| true)?;
        }
    } else if have != size {
        remote.upload(local, &part, on_bytes)?;
    }
    if remote.rename(&part, target).is_ok() {
        return Ok(());
    }
    // Servers that won't rename over a file: take the old one away first.
    let _ = remote.remove_file(target);
    remote.rename(&part, target).map_err(|e| {
        Error::Remote(format!(
            "{target} was uploaded as {part} but could not be renamed: {e}"
        ))
    })
}

type OnBytesFn<'a> = super::OnBytes<'a>;

pub(crate) fn run_keeping(
    remote: &mut dyn Remote,
    local_root: &Path,
    remote_root: &str,
    files: &[PlannedFile],
    mut keep: Option<(&Path, &mut Kept)>,
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    let mut made: HashSet<String> = HashSet::new();
    let mut in_a_row = 0;
    if files.iter().any(|f| f.action == Action::Upload) {
        make_remote_dirs(remote, remote_root, "", &mut made);
    }
    for file in files {
        let path = file.path.trim_matches('/');
        if path.is_empty() || !is_relative_inside(path) {
            return Err(Error::Remote(format!(
                "{:?} is outside this connection's folder",
                file.path
            )));
        }
    }
    let small = |f: &PlannedFile| f.action == Action::Download && f.size <= SMALL_FILE;
    let mut index = 0;
    while index < files.len() {
        let file = &files[index];
        let path = file.path.trim_matches('/');
        // Small downloads go several at a time.
        let batch = files[index..]
            .iter()
            .take(BATCH)
            .take_while(|f| small(f))
            .count();
        if batch > 1 {
            if !progress(Progress::Transfer {
                index,
                total: files.len(),
                path: path.to_string(),
                done: 0,
                size: file.size,
            }) {
                outcome.stopped = true;
                break;
            }
            let group = &files[index..index + batch];
            let mut jobs = Vec::new();
            let mut results: Vec<Option<Result<()>>> = Vec::new();
            for f in group {
                let rel = f.path.trim_matches('/');
                let local = local_root.join(rel);
                match local
                    .parent()
                    .map(|p| std::fs::create_dir_all(p).map_err(super::io_error(p)))
                {
                    Some(Err(e)) => results.push(Some(Err(e))),
                    _ => {
                        jobs.push((join(remote_root, rel), local));
                        results.push(None);
                    }
                }
            }
            let mut fetched = remote.download_many(&jobs).into_iter();
            for (offset, (f, result)) in group.iter().zip(results).enumerate() {
                let result = result.unwrap_or_else(|| {
                    fetched
                        .next()
                        .unwrap_or_else(|| Err(Error::Remote("not downloaded".into())))
                });
                let rel = f.path.trim_matches('/');
                let go = progress(Progress::Transfer {
                    index: index + offset,
                    total: files.len(),
                    path: rel.to_string(),
                    done: f.size,
                    size: f.size,
                });
                match result {
                    Ok(()) => {
                        in_a_row = 0;
                        outcome.done += 1;
                        outcome.bytes += f.size;
                    }
                    Err(e) => {
                        in_a_row += 1;
                        outcome.failed.push(Failure {
                            path: rel.to_string(),
                            error: e.to_string(),
                        });
                    }
                }
                if !go {
                    outcome.stopped = true;
                }
            }
            index += batch;
            if outcome.stopped || in_a_row >= MAX_FAILURES_IN_A_ROW {
                outcome.stopped = true;
                break;
            }
            continue;
        }
        // One file on its own, with its progress as it goes.
        index += 1;
        let index = index - 1;
        let mut stop = false;
        let mut report = |done: u64| {
            let go = progress(Progress::Transfer {
                index,
                total: files.len(),
                path: path.to_string(),
                done,
                size: file.size,
            });
            stop |= !go;
            go
        };
        if !report(0) {
            outcome.stopped = true;
            break;
        }
        let local = local_root.join(path);
        let target = join(remote_root, path);
        let result = match file.action {
            Action::Upload => {
                let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
                make_remote_dirs(remote, remote_root, parent, &mut made);
                let before = match keep.as_mut() {
                    Some((dir, kept)) => keep_copy(remote, remote_root, path, dir, kept).map(Some),
                    None => Ok(None),
                };
                match before {
                    Err(e) => Err(Error::Remote(format!(
                        "not uploaded: the server's copy could not be kept for Undo ({e})"
                    ))),
                    Ok(had) => upload_file(remote, &local, &target, &mut report).inspect(|_| {
                        if let (Some(had), Some((_, kept))) = (had, keep.as_mut()) {
                            if had {
                                if !kept.not_kept.iter().any(|p| p == path) {
                                    kept.replaced.push(path.to_string());
                                }
                            } else {
                                kept.added.push(path.to_string());
                            }
                        }
                    }),
                }
            }
            Action::Download => {
                let made_parent = match local.parent() {
                    Some(parent) => {
                        std::fs::create_dir_all(parent).map_err(super::io_error(parent))
                    }
                    None => Ok(()),
                };
                made_parent.and_then(|_| remote.download(&target, &local, &mut report))
            }
            Action::DeleteRemote => match keep.as_mut() {
                Some((dir, kept)) => match keep_copy(remote, remote_root, path, dir, kept) {
                    Err(e) => Err(Error::Remote(format!(
                        "not deleted: the server's copy could not be kept for Undo ({e})"
                    ))),
                    Ok(had) => remote.remove_file(&target).inspect(|_| {
                        if had && !kept.not_kept.iter().any(|p| p == path) {
                            kept.deleted.push(path.to_string());
                        }
                    }),
                },
                None => remote.remove_file(&target),
            },
            Action::DeleteLocal => std::fs::remove_file(&local).map_err(super::io_error(&local)),
        };
        if stop {
            outcome.stopped = true;
            break;
        }
        match result {
            Ok(()) => {
                in_a_row = 0;
                outcome.done += 1;
                if matches!(file.action, Action::Upload | Action::Download) {
                    outcome.bytes += file.size;
                }
            }
            Err(e) => {
                in_a_row += 1;
                outcome.failed.push(Failure {
                    path: path.to_string(),
                    error: e.to_string(),
                });
                if in_a_row >= MAX_FAILURES_IN_A_ROW {
                    outcome.stopped = true;
                    break;
                }
            }
        }
    }
    Ok(outcome)
}

/// Makes `root/rel` and each folder above it, below `root`, on the server.
/// Failures are left for the upload to report.
fn make_remote_dirs(remote: &mut dyn Remote, root: &str, rel: &str, made: &mut HashSet<String>) {
    if made.insert(String::new()) {
        // The connection's own folder, and the folders above it.
        let mut path = String::new();
        for part in root.split('/').filter(|p| !p.is_empty()) {
            path = format!("{path}/{part}");
            let _ = remote.make_dir(&path);
        }
    }
    let mut so_far = String::new();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        so_far = rel_join(&so_far, part);
        if made.insert(so_far.clone()) {
            let _ = remote.make_dir(&join(root, &so_far));
        }
    }
}

/// What the local folder holds, for noticing saved files without asking
/// the server. Ignored files are left out.
pub type Snapshot = BTreeMap<String, (u64, Option<i64>)>;

/// Reads the local folder for watching.
pub fn snapshot(root: &Path, skip: &[String]) -> Result<Snapshot> {
    let mut ignored = Vec::new();
    Ok(
        walk_local(root, "", skip, None, &mut ignored, &mut |_| true)?
            .into_iter()
            .map(|(path, info)| (path, (info.size, info.modified)))
            .collect(),
    )
}

/// Files new or saved since `before`, as uploads. Files that went away are
/// listed apart: watching never deletes on the server by itself.
pub fn saved_since(before: &Snapshot, now: &Snapshot) -> (Vec<PlannedFile>, Vec<String>) {
    let saved = now
        .iter()
        .filter(|(path, info)| before.get(*path) != Some(info))
        .map(|(path, (size, _))| PlannedFile {
            path: path.clone(),
            action: Action::Upload,
            reason: if before.contains_key(path) {
                Reason::Changed
            } else {
                Reason::New
            },
            size: *size,
        })
        .collect();
    let gone = before
        .keys()
        .filter(|p| !now.contains_key(*p))
        .cloned()
        .collect();
    (saved, gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{Entry, OnBytes};
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// A server kept in memory: path → (contents, modified).
    #[derive(Default)]
    struct Memory {
        files: HashMap<String, (Vec<u8>, i64)>,
        dirs: HashSet<String>,
        /// Offers append and rename, like SFTP and FTP.
        resumable: bool,
        /// Where each append started.
        appended_from: Vec<u64>,
    }

    impl Remote for Memory {
        fn list(&mut self, dir: &str) -> Result<Vec<Entry>> {
            if dir != "/" && !self.dirs.contains(dir) {
                return Err(Error::Remote(format!("{dir}: no such folder")));
            }
            let prefix = if dir == "/" {
                "/".to_string()
            } else {
                format!("{dir}/")
            };
            let mut entries = Vec::new();
            for (path, (data, at)) in &self.files {
                if let Some(name) = path.strip_prefix(&prefix).filter(|n| !n.contains('/')) {
                    entries.push(Entry {
                        name: name.into(),
                        dir: false,
                        size: data.len() as u64,
                        modified: Some(*at),
                    });
                }
            }
            for path in &self.dirs {
                if let Some(name) = path.strip_prefix(&prefix).filter(|n| !n.contains('/')) {
                    entries.push(Entry {
                        name: name.into(),
                        dir: true,
                        size: 0,
                        modified: None,
                    });
                }
            }
            Ok(entries)
        }

        fn download(&mut self, remote: &str, local: &Path, on_bytes: OnBytes) -> Result<()> {
            let Some((data, at)) = self.files.get(remote).cloned() else {
                return Err(Error::Remote(format!("{remote}: no such file")));
            };
            std::fs::write(local, &data).unwrap();
            super::super::set_mtime(
                &std::fs::File::options().write(true).open(local).unwrap(),
                at,
            );
            on_bytes(data.len() as u64);
            Ok(())
        }

        fn upload(&mut self, local: &Path, remote: &str, on_bytes: OnBytes) -> Result<()> {
            let parent = remote.rsplit_once('/').unwrap().0;
            if !parent.is_empty() && !self.dirs.contains(parent) {
                return Err(Error::Remote(format!("{parent}: no such folder")));
            }
            let data = std::fs::read(local).unwrap();
            let at = mtime_of(&std::fs::metadata(local).unwrap()).unwrap();
            on_bytes(data.len() as u64);
            self.files.insert(remote.into(), (data, at));
            Ok(())
        }

        fn can_resume(&self) -> bool {
            self.resumable
        }

        fn append(
            &mut self,
            local: &Path,
            remote: &str,
            from: u64,
            on_bytes: OnBytes,
        ) -> Result<()> {
            let data = std::fs::read(local).unwrap();
            let at = mtime_of(&std::fs::metadata(local).unwrap()).unwrap();
            let (have, _) = self.files.get(remote).cloned().unwrap();
            assert_eq!(have.len() as u64, from);
            let mut whole = have;
            whole.extend_from_slice(&data[from as usize..]);
            on_bytes(whole.len() as u64);
            self.appended_from.push(from);
            self.files.insert(remote.into(), (whole, at));
            Ok(())
        }

        fn rename(&mut self, from: &str, to: &str) -> Result<()> {
            if self.files.contains_key(to) {
                return Err(Error::Remote(format!("{to} exists")));
            }
            let f = self.files.remove(from).unwrap();
            self.files.insert(to.into(), f);
            Ok(())
        }

        fn make_dir(&mut self, dir: &str) -> Result<()> {
            self.dirs.insert(dir.into());
            Ok(())
        }

        fn remove_file(&mut self, path: &str) -> Result<()> {
            self.files.remove(path);
            Ok(())
        }

        fn start_dir(&mut self) -> Result<String> {
            Ok("/".into())
        }
    }

    fn write(root: &Path, rel: &str, data: &str) -> PathBuf {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
        path
    }

    fn sides<'a>(local: &'a Path, skip: &'a [String]) -> Sides<'a> {
        Sides {
            local,
            remote: "/srv/site",
            skip,
            before: Counts::default(),
        }
    }

    fn go(_: Progress) -> bool {
        true
    }

    fn paths(plan: &Plan) -> Vec<(&str, Action, Reason)> {
        plan.files
            .iter()
            .map(|f| (f.path.as_str(), f.action, f.reason))
            .collect()
    }

    #[test]
    fn downloads_small_files_in_batches_and_stops_between_them() {
        let mut server = Memory::default();
        server.dirs.insert("/srv/site".into());
        server.dirs.insert("/srv/site/a".into());
        for i in 0..40 {
            server.files.insert(
                format!("/srv/site/a/f{i:02}.php"),
                (vec![b'x'; 10], 1_700_000_000),
            );
        }
        server.files.insert(
            "/srv/site/big.zip".into(),
            (vec![0; SMALL_FILE as usize + 1], 1_700_000_000),
        );
        let local = crate::testutil::tempdir();
        let skip = Vec::new();
        let plan = plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Download,
            Compare::Changed,
            false,
            None,
            &mut go,
        )
        .unwrap();
        assert_eq!(plan.files.len(), 41);

        // Stopped during the first batch: that batch finishes, nothing after.
        let mut seen = 0;
        let outcome = run(&mut server, &local, "/srv/site", &plan.files, &mut |p| {
            if matches!(p, Progress::Transfer { done, .. } if done > 0) {
                seen += 1;
            }
            seen < 3
        })
        .unwrap();
        assert!(outcome.stopped);
        assert_eq!(outcome.done, BATCH);

        // Each file is reported done once, by its own index.
        let mut done = vec![0; plan.files.len()];
        let outcome = run(&mut server, &local, "/srv/site", &plan.files, &mut |p| {
            if let Progress::Transfer {
                index,
                done: d,
                size,
                ..
            } = p
            {
                if d == size {
                    done[index] += 1;
                }
            }
            true
        })
        .unwrap();
        assert_eq!(outcome.done, 41, "{:?}", outcome.failed);
        assert!(done.iter().all(|n| *n >= 1), "{done:?}");
        assert_eq!(
            std::fs::read(local.join("a/f39.php")).unwrap(),
            vec![b'x'; 10]
        );
        assert!(local.join("big.zip").is_file());
        let again = super::plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Download,
            Compare::Changed,
            false,
            None,
            &mut go,
        )
        .unwrap();
        assert!(again.files.is_empty(), "{:?}", again.files);
    }

    #[test]
    fn uploads_then_sees_nothing_changed() {
        let local = crate::testutil::tempdir();
        write(&local, "index.php", "<?php echo 1;");
        write(&local, "css/app.css", "body{}");
        write(&local, ".git/HEAD", "ref");
        write(&local, "node_modules/x/i.js", "x");
        let skip = super::super::default_skip();
        let mut server = Memory::default();

        let plan = plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Upload,
            Compare::Changed,
            false,
            None,
            &mut go,
        )
        .unwrap();
        assert_eq!(
            paths(&plan),
            [
                ("css/app.css", Action::Upload, Reason::New),
                ("index.php", Action::Upload, Reason::New)
            ]
        );
        assert_eq!(plan.bytes, 19);
        let outcome = run(&mut server, &local, "/srv/site", &plan.files, &mut go).unwrap();
        assert_eq!(outcome.done, 2);
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert!(server.files.contains_key("/srv/site/css/app.css"));

        let again = super::plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Upload,
            Compare::Changed,
            false,
            None,
            &mut go,
        )
        .unwrap();
        assert!(again.files.is_empty());
        assert_eq!(again.unchanged, 2);

        write(&local, "index.php", "<?php echo 22;");
        let changed = super::plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Upload,
            Compare::Changed,
            false,
            None,
            &mut go,
        )
        .unwrap();
        assert_eq!(
            paths(&changed),
            [("index.php", Action::Upload, Reason::Changed)]
        );
    }

    #[test]
    fn server_listing_guesses_its_total_from_the_last_count() {
        let local = crate::testutil::tempdir();
        write(&local, "a.txt", "a");
        write(&local, "b/c.txt", "c");
        let skip = Vec::new();
        let mut server = Memory::default();
        let mut guesses = Vec::new();
        let mut watch = |p: Progress| {
            if let Progress::Scanning { side, expected, .. } = p {
                guesses.push((side, expected));
            }
            true
        };
        let first = plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Download,
            Compare::Changed,
            false,
            None,
            &mut watch,
        )
        .unwrap();
        // The first time, the site folder's own count stands in.
        assert!(guesses.contains(&(Side::Local, None)));
        assert!(guesses.contains(&(Side::Server, Some(2))));
        assert_eq!(
            first.counted,
            Counts {
                local: Some(2),
                server: Some(0)
            }
        );

        guesses.clear();
        let mut watch = |p: Progress| {
            if let Progress::Scanning { side, expected, .. } = p {
                guesses.push((side, expected));
            }
            true
        };
        let again = Sides {
            before: first.counted,
            ..sides(&local, &skip)
        };
        plan(
            &mut server,
            &again,
            Direction::Download,
            Compare::Changed,
            false,
            None,
            &mut watch,
        )
        .unwrap();
        assert!(guesses.contains(&(Side::Local, Some(2))));
        assert!(guesses.contains(&(Side::Server, Some(0))));
    }

    #[test]
    fn downloads_and_deletes_extras_only_when_asked() {
        let local = crate::testutil::tempdir();
        write(&local, "old.txt", "gone on the server");
        let mut server = Memory::default();
        server.dirs.extend([
            "/srv".to_string(),
            "/srv/site".into(),
            "/srv/site/img".into(),
        ]);
        server
            .files
            .insert("/srv/site/img/a.png".into(), (vec![1, 2, 3], 1_700_000_000));
        let skip = Vec::new();

        let plan = plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Download,
            Compare::Changed,
            false,
            None,
            &mut go,
        )
        .unwrap();
        assert_eq!(paths(&plan), [("img/a.png", Action::Download, Reason::New)]);
        let with_delete = super::plan(
            &mut server,
            &sides(&local, &skip),
            Direction::Download,
            Compare::Changed,
            true,
            None,
            &mut go,
        )
        .unwrap();
        assert_eq!(
            paths(&with_delete),
            [
                ("img/a.png", Action::Download, Reason::New),
                ("old.txt", Action::DeleteLocal, Reason::Extra)
            ]
        );
        let outcome = run(
            &mut server,
            &local,
            "/srv/site",
            &with_delete.files,
            &mut go,
        )
        .unwrap();
        assert_eq!(outcome.done, 2);
        assert_eq!(std::fs::read(local.join("img/a.png")).unwrap(), [1, 2, 3]);
        assert!(!local.join("old.txt").exists());
        let meta = std::fs::metadata(local.join("img/a.png")).unwrap();
        assert_eq!(mtime_of(&meta), Some(1_700_000_000));
    }

    #[test]
    fn picked_paths_go_even_when_unchanged() {
        let local = crate::testutil::tempdir();
        write(&local, "a/one.txt", "1");
        write(&local, "a/two.txt", "2");
        write(&local, "b.txt", "b");
        let mut server = Memory::default();
        let only = vec!["a".to_string()];
        let plan = plan(
            &mut server,
            &sides(&local, &[]),
            Direction::Upload,
            Compare::Changed,
            true,
            Some(&only),
            &mut go,
        )
        .unwrap();
        assert_eq!(
            paths(&plan),
            [
                ("a/one.txt", Action::Upload, Reason::Picked),
                ("a/two.txt", Action::Upload, Reason::Picked)
            ]
        );
        let outside = vec!["../x".to_string()];
        assert!(super::plan(
            &mut server,
            &sides(&local, &[]),
            Direction::Upload,
            Compare::Changed,
            false,
            Some(&outside),
            &mut go
        )
        .is_err());
    }

    #[test]
    fn refuses_paths_outside_the_folder() {
        let local = crate::testutil::tempdir();
        let mut server = Memory::default();
        let bad = [PlannedFile {
            path: "../../etc/passwd".into(),
            action: Action::Download,
            reason: Reason::Picked,
            size: 1,
        }];
        assert!(run(&mut server, &local, "/srv/site", &bad, &mut go).is_err());
    }

    #[test]
    fn skip_patterns() {
        let skip: Vec<String> = ["*.log", "storage/cache", ".env"]
            .map(String::from)
            .to_vec();
        assert!(skipped("storage/logs/laravel.log", &skip));
        assert!(skipped("storage/cache/x/y", &skip));
        assert!(skipped(".env", &skip));
        assert!(!skipped(".env.example", &skip));
        assert!(!skipped("storage/cachet", &skip));
        assert!(!skipped("app/Log.php", &skip));
        assert!(wildcard("a?c*", "abcdef"));
        assert!(!wildcard("a?c", "abcd"));
    }

    #[test]
    fn a_newer_target_is_left_alone() {
        let a = FileInfo {
            size: 3,
            modified: Some(100),
        };
        assert!(!differs(
            &a,
            &FileInfo {
                size: 3,
                modified: Some(200)
            },
            Compare::Changed,
        ));
        assert!(!differs(
            &a,
            &FileInfo {
                size: 3,
                modified: Some(99)
            },
            Compare::Changed,
        ));
        assert!(differs(
            &FileInfo {
                size: 3,
                modified: Some(110)
            },
            &a,
            Compare::Changed
        ));
        assert!(differs(
            &a,
            &FileInfo {
                size: 4,
                modified: Some(100)
            },
            Compare::Changed,
        ));
        assert!(!differs(
            &a,
            &FileInfo {
                size: 3,
                modified: None
            },
            Compare::Changed,
        ));
    }

    #[test]
    fn each_compare_mode_picks_its_files() {
        let info = |size, modified| FileInfo {
            size,
            modified: Some(modified),
        };
        let same = (info(3, 100), info(3, 100));
        let bigger = (info(4, 100), info(3, 100));
        let newer = (info(3, 200), info(3, 100));
        let older = (info(3, 100), info(3, 200));
        let check = |compare, expect: [bool; 4]| {
            for ((s, t), want) in [same, bigger, newer, older].iter().zip(expect) {
                assert_eq!(differs(s, t, compare), want, "{compare:?} {s:?} {t:?}");
            }
        };
        check(Compare::Changed, [false, true, true, false]);
        check(Compare::Newer, [false, false, true, false]);
        check(Compare::Different, [false, true, true, true]);
        check(Compare::Size, [false, true, false, false]);
        check(Compare::Missing, [false, false, false, false]);
        check(Compare::All, [true, true, true, true]);
    }

    fn upload_of(path: &str, reason: Reason) -> PlannedFile {
        PlannedFile {
            path: path.into(),
            action: Action::Upload,
            reason,
            size: 0,
        }
    }

    #[test]
    fn keeps_server_copies_so_an_upload_can_be_undone() {
        let local = crate::testutil::tempdir();
        let keep = crate::testutil::tempdir();
        write(&local, "a.php", "new a");
        write(&local, "dir/b.php", "new b");
        let mut server = Memory::default();
        server
            .dirs
            .extend(["/srv".to_string(), "/srv/site".to_string()]);
        server
            .files
            .insert("/srv/site/a.php".into(), (b"old a".to_vec(), 1));
        server
            .files
            .insert("/srv/site/gone.php".into(), (b"gone".to_vec(), 1));
        let files = vec![
            upload_of("a.php", Reason::Changed),
            upload_of("dir/b.php", Reason::New),
            PlannedFile {
                path: "gone.php".into(),
                action: Action::DeleteRemote,
                reason: Reason::Extra,
                size: 4,
            },
        ];
        let mut kept = Kept::default();
        let outcome = run_keeping(
            &mut server,
            &local,
            "/srv/site",
            &files,
            Some((&keep, &mut kept)),
            &mut go,
        )
        .unwrap();
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert_eq!(kept.replaced, ["a.php"]);
        assert_eq!(kept.added, ["dir/b.php"]);
        assert_eq!(kept.deleted, ["gone.php"]);
        assert_eq!(
            std::fs::read_to_string(keep.join("a.php")).unwrap(),
            "old a"
        );
        assert_eq!(server.files["/srv/site/a.php"].0, b"new a");

        let backup = crate::remote::history::Backup {
            id: "1".into(),
            at: 1,
            connection: "x".into(),
            kept,
        };
        let undo = crate::remote::history::undo_plan(&backup);
        let outcome = run(&mut server, &keep, "/srv/site", &undo, &mut go).unwrap();
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert_eq!(server.files["/srv/site/a.php"].0, b"old a");
        assert_eq!(server.files["/srv/site/gone.php"].0, b"gone");
        assert!(!server.files.contains_key("/srv/site/dir/b.php"));
    }

    #[test]
    fn a_big_upload_goes_on_where_it_stopped() {
        let local = crate::testutil::tempdir();
        let size = RESUME_FROM as usize + 10;
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let file = local.join("big.zip");
        std::fs::write(&file, &data).unwrap();
        let mtime = mtime_of(&std::fs::metadata(&file).unwrap()).unwrap();
        let mut server = Memory {
            resumable: true,
            ..Memory::default()
        };
        server
            .dirs
            .extend(["/srv".to_string(), "/srv/site".to_string()]);
        server
            .files
            .insert("/srv/site/big.zip".into(), (b"old".to_vec(), 1));
        // An earlier try got 1000 bytes up.
        let part = format!("/srv/site/big.zip.{size}-{mtime}{PART_SUFFIX}");
        server
            .files
            .insert(part.clone(), (data[..1000].to_vec(), 1));
        let outcome = run(
            &mut server,
            &local,
            "/srv/site",
            &[upload_of("big.zip", Reason::Changed)],
            &mut go,
        )
        .unwrap();
        assert!(outcome.failed.is_empty(), "{:?}", outcome.failed);
        assert_eq!(server.appended_from, [1000]);
        assert_eq!(server.files["/srv/site/big.zip"].0, data);
        assert!(!server.files.contains_key(&part));
        // Part files never show up in a compare.
        server.files.insert(part, (vec![1], 1));
        let listed = walk_remote(
            &mut server,
            "/srv/site",
            "",
            &[],
            None,
            &mut Vec::new(),
            &mut go,
        )
        .unwrap();
        assert_eq!(listed.keys().collect::<Vec<_>>(), ["big.zip"]);
    }

    #[test]
    fn watching_notices_saved_files_and_leaves_ignored_ones() {
        let root = crate::testutil::tempdir();
        std::fs::create_dir_all(root.join(".claude")).unwrap();
        std::fs::write(root.join(".claude/notes.md"), "x").unwrap();
        std::fs::write(root.join("a.php"), "one").unwrap();
        std::fs::write(root.join("b.php"), "two").unwrap();
        let skip = vec![".claude".to_string()];
        let before = snapshot(&root, &skip).unwrap();
        assert_eq!(before.len(), 2);
        std::fs::write(root.join("a.php"), "one more").unwrap();
        std::fs::write(root.join("c.php"), "three").unwrap();
        std::fs::remove_file(root.join("b.php")).unwrap();
        std::fs::write(root.join(".claude/notes.md"), "changed").unwrap();
        let now = snapshot(&root, &skip).unwrap();
        let (saved, gone) = saved_since(&before, &now);
        let names: Vec<_> = saved.iter().map(|f| (f.path.as_str(), f.reason)).collect();
        assert_eq!(
            names,
            vec![("a.php", Reason::Changed), ("c.php", Reason::New)]
        );
        assert!(saved.iter().all(|f| f.action == Action::Upload));
        assert_eq!(gone, vec!["b.php".to_string()]);
    }
}
