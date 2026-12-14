//! The Stackyard Connect plugin as a way to a site's files, for sites whose
//! FTP or SSH login isn't known.
//!
//! The connection's secret is the plugin's connection code (see
//! [`crate::wordpress::connect`]). Each request goes to the site's
//! `admin-ajax.php` over HTTPS with the code's key in a header; the plugin
//! lists, reads, writes and deletes files in WordPress's folder only, and
//! writes only when the code was made to allow changes. Uploads go in
//! pieces small enough for any host's request limit, into a side file that
//! takes the file's place once complete. There is no shell, so the
//! database goes through Stackyard's helper, as with FTP.
//!
//! From plugin 0.5.0, many small files go in one request (`putmany`, a
//! plain tar), several requests at a time, sized to the host's limits,
//! and the plugin gives checksums (`sums`) so files the host already has
//! aren't sent again. Older plugins get one file per request, still
//! several at a time. Every request that fails in a way that may pass is
//! tried again (see [`Link::retrying`]), and a piece the host broke off
//! goes on from the byte it has.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};

use serde::Deserialize;

use super::check::{self, Stage, Stopped, Whose};
use super::{
    io_error, not_sent, Connection, Entry, OnBytes, OnFile, Remote, Upload, MAX_FAILURES_IN_A_ROW,
};
use crate::wordpress::connect::{Info, Link};
use crate::{Error, Result};

/// Bytes sent in one upload request when the host doesn't say less: under
/// the 8 MB PHP allows by default, with room to spare on hosts that set it
/// lower.
const PIECE: usize = 2 * 1024 * 1024;

/// Room left in a request for its headers and form, under the host's limit.
const ROOM: u64 = 64 * 1024;

/// The smallest piece Stackyard sends, whatever the host says.
const LEAST_PIECE: usize = 256 * 1024;

/// Files this small or smaller go many to a request (`putmany`).
const SMALL_FILE: u64 = 512 * 1024;

/// The most bytes and files in one `putmany` request.
const BATCH_BYTES: u64 = 8 * 1024 * 1024;
const BATCH_FILES: usize = 200;

/// Paths asked for in one `sums` request (the plugin takes 500).
const SUMS_AT_ONCE: usize = 500;

/// Times a 409 (the host has fewer bytes of a file than sent) is followed
/// before the upload gives up.
const RESUMES: u32 = 3;

fn fail(message: impl Into<String>) -> Error {
    Error::Remote(message.into())
}

pub(crate) struct Plugin {
    link: Link,
    agent: ureq::Agent,
    /// What the plugin says about itself and the host, asked once before
    /// the first upload: its requests and the host's limits.
    info: Option<Info>,
    /// WordPress's folder, asked once: a reused session is checked with
    /// `Remote::start_dir` before each use, which over FTP is one quick
    /// command but here would be a web request each time. A code that
    /// stopped working shows on the next real request instead.
    root: Option<String>,
}

#[derive(Deserialize)]
struct Root {
    root: String,
}

#[derive(Deserialize)]
struct Listed {
    name: String,
    dir: bool,
    size: u64,
    modified: i64,
}

#[derive(Deserialize)]
struct Stat {
    size: u64,
    modified: i64,
}

impl Plugin {
    pub(crate) fn connect(connection: &Connection, secret: Option<&str>) -> Result<Plugin> {
        let code = secret.filter(|s| !s.is_empty()).ok_or_else(|| {
            fail(format!(
                "the connection code for {} is missing; paste it again in the connection's settings",
                connection.host
            ))
        })?;
        let mut plugin = Plugin {
            link: Link::parse(code)?,
            agent: crate::wordpress::connect::agent(),
            info: None,
            root: None,
        };
        plugin.start_dir()?;
        Ok(plugin)
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, op: &str, path: &str) -> Result<T> {
        self.link.request(&self.agent, op, &[("path", path)])
    }

    /// The plugin's info, asked once. An old plugin or a host that fails
    /// to answer gets the plain defaults.
    fn info(&mut self) -> &Info {
        if self.info.is_none() {
            self.info = Some(self.link.info().unwrap_or_default());
        }
        self.info.as_ref().unwrap()
    }

    /// Bytes in one upload piece: [`PIECE`], or less when the host takes
    /// less in a request.
    fn piece(&mut self) -> usize {
        piece_for(self.info().limits.unwrap_or_default())
    }
}

/// Bytes in one upload piece for a host with `limits`.
fn piece_for(limits: crate::wordpress::connect::Limits) -> usize {
    let host = [limits.post_max_size, limits.upload_max_filesize]
        .into_iter()
        .filter(|&n| n > 0)
        .min()
        .map_or(u64::MAX, |n| n.saturating_sub(ROOM));
    (PIECE as u64).min(host).max(LEAST_PIECE as u64) as usize
}

/// The most bytes of files in one `putmany` request for a host with
/// `limits`: [`BATCH_BYTES`], less when its `post_max_size` is lower.
fn batch_bytes_for(limits: crate::wordpress::connect::Limits) -> u64 {
    let post = match limits.post_max_size {
        0 => u64::MAX,
        n => n.saturating_sub(ROOM),
    };
    BATCH_BYTES.min(post).max(LEAST_PIECE as u64)
}

/// Uploads one file in pieces of `piece` bytes, keeping its local date.
/// When the host says it has fewer bytes than were sent (409), the upload
/// goes on from the byte it has.
fn upload_one(
    link: &Link,
    agent: &ureq::Agent,
    header: bool,
    piece: usize,
    local: &Path,
    remote: &str,
    on_bytes: OnBytes,
) -> Result<()> {
    let mut file = std::fs::File::open(local).map_err(io_error(local))?;
    let meta = file.metadata().map_err(io_error(local))?;
    let size = meta.len();
    let mtime = super::mtime_of(&meta).unwrap_or(0).to_string();
    let mut buf = vec![0u8; piece];
    let mut offset = 0u64;
    let mut resumes = 0;
    loop {
        let mut filled = 0;
        while filled < piece {
            let n = file.read(&mut buf[filled..]).map_err(io_error(local))?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        let last = offset + filled as u64 >= size;
        let offset_text = offset.to_string();
        let mut params = vec![("path", remote), ("offset", offset_text.as_str())];
        if last {
            params.push(("last", "1"));
            params.push(("mtime", mtime.as_str()));
        }
        let sent = link.send_body(agent, "put", &params, &buf[..filled], header)?;
        if sent.status == 409 && resumes < RESUMES {
            // The host lost or never got part of the file: go on from what it has.
            let have = sent.data.get("have").and_then(|h| h.as_u64()).unwrap_or(0);
            resumes += 1;
            offset = have.min(size);
            file.seek(SeekFrom::Start(offset))
                .map_err(io_error(local))?;
            continue;
        }
        sent.taken::<serde_json::Value>()?;
        offset += filled as u64;
        if !on_bytes(offset) {
            return Err(fail("stopped"));
        }
        if last {
            return Ok(());
        }
    }
}

/// Work for one request of [`Plugin::upload_many`].
enum Job {
    /// Small files, by index, sent together in one tar.
    Batch(Vec<usize>),
    /// One file, in pieces.
    One(usize),
}

/// What `putmany` answers.
#[derive(Deserialize)]
struct Many {
    files: Vec<ManyFile>,
}

#[derive(Deserialize)]
struct ManyFile {
    name: String,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

/// A tar of the batch's files, named by their paths under the folder sent.
fn batch_body(files: &[Upload], batch: &[usize]) -> Result<Vec<u8>> {
    let mut builder = tar::Builder::new(Vec::new());
    for &i in batch {
        let file = &files[i];
        let data = std::fs::read(&file.local).map_err(io_error(&file.local))?;
        let meta = std::fs::metadata(&file.local).map_err(io_error(&file.local))?;
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(super::mtime_of(&meta).unwrap_or(0).max(0) as u64);
        header.set_entry_type(tar::EntryType::Regular);
        builder
            .append_data(&mut header, &file.rel, data.as_slice())
            .map_err(io_error(&file.local))?;
    }
    builder
        .into_inner()
        .map_err(|e| fail(format!("putting the files together failed: {e}")))
}

/// Sends a batch of small files with `putmany`, again with what the host
/// had no time for, until each has its result. A file the host refused
/// gets its error; when a request makes no progress, the files left go
/// one at a time instead.
#[allow(clippy::too_many_arguments)]
fn send_batch(
    link: &Link,
    agent: &ureq::Agent,
    header: bool,
    root: &str,
    piece: usize,
    files: &[Upload],
    batch: &[usize],
    done: &dyn Fn(usize, Result<()>),
) -> Result<()> {
    let mut left: Vec<usize> = batch.to_vec();
    while !left.is_empty() {
        let body = batch_body(files, &left)?;
        let many: Many = link
            .send_body(agent, "putmany", &[("path", root)], &body, header)?
            .taken()?;
        if many.files.is_empty() {
            // The host stopped before writing any: one at a time instead.
            for i in left {
                let f = &files[i];
                let remote = super::join(root, &f.rel);
                done(
                    i,
                    upload_one(link, agent, header, piece, &f.local, &remote, &mut |_| true),
                );
            }
            return Ok(());
        }
        let mut answered = std::collections::HashSet::new();
        for got in many.files {
            let Some(&i) = left.iter().find(|&&i| files[i].rel == got.name) else {
                continue;
            };
            answered.insert(i);
            done(
                i,
                if got.ok {
                    Ok(())
                } else {
                    Err(fail(
                        got.error
                            .unwrap_or_else(|| "the host did not take it".into()),
                    ))
                },
            );
        }
        left.retain(|i| !answered.contains(i));
    }
    Ok(())
}

impl Remote for Plugin {
    fn list(&mut self, dir: &str) -> Result<Vec<Entry>> {
        let listed: Vec<Listed> = self.ask("ls", dir)?;
        Ok(listed
            .into_iter()
            .map(|l| Entry {
                name: l.name,
                dir: l.dir,
                size: l.size,
                modified: (l.modified > 0).then_some(l.modified),
            })
            .collect())
    }

    fn download(&mut self, remote: &str, local: &Path, on_bytes: OnBytes) -> Result<()> {
        let stat: Stat = self.ask("stat", remote)?;
        let modified = (stat.modified > 0).then_some(stat.modified);
        let part = super::partial_name(local);
        let (mut file, mut done) = super::open_partial(&part, Some(stat.size), modified)?;
        let mut response = self
            .link
            .get(&self.agent, "get", &[("path", remote)], done)?;
        if response.status().as_u16() == 200 && done > 0 {
            // The server sent all of it; start the file over.
            (file, done) = super::open_partial(&part, None, None)?;
        }
        let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
        let mut buf = vec![0u8; 256 * 1024];
        let copied = loop {
            match reader.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    if let Err(e) = file.write_all(&buf[..n]) {
                        break Err(Error::Io {
                            path: part.clone(),
                            source: e,
                        });
                    }
                    done += n as u64;
                    if !on_bytes(done) {
                        break Err(fail("stopped"));
                    }
                }
                Err(e) => break Err(fail(format!("download failed: {e}"))),
            }
        };
        let copied = copied.and_then(|()| {
            if done == stat.size {
                Ok(())
            } else {
                Err(fail(format!(
                    "the download of {remote} broke off at {done} of {} bytes",
                    stat.size
                )))
            }
        });
        if let Err(e) = copied {
            super::keep_partial(file, &part, modified);
            return Err(e);
        }
        if let Some(at) = modified {
            super::set_mtime(&file, at);
        }
        drop(file);
        std::fs::rename(&part, local).map_err(io_error(local))
    }

    fn upload(&mut self, local: &Path, remote: &str, on_bytes: OnBytes) -> Result<()> {
        let piece = self.piece();
        let header = self.info().has("pathheader");
        upload_one(
            &self.link,
            &self.agent,
            header,
            piece,
            local,
            remote,
            on_bytes,
        )
    }

    fn make_dir(&mut self, dir: &str) -> Result<()> {
        self.ask::<serde_json::Value>("mkdir", dir).map(|_| ())
    }

    fn makes_folders(&self) -> bool {
        // Its `put` makes the folders a file goes in.
        true
    }

    fn upload_many(
        &mut self,
        root: &str,
        files: &[Upload],
        at_once: usize,
        on_file: OnFile,
    ) -> Vec<Result<()>> {
        let piece = self.piece();
        let info = self.info().clone();
        let limits = info.limits.unwrap_or_default();
        let many = info.has("putmany");
        let header = info.has("pathheader");
        let most = batch_bytes_for(limits);
        let small = SMALL_FILE.min(most);

        // Small files many to a request; the rest one by one.
        let mut jobs = VecDeque::new();
        let mut batch = Vec::new();
        let mut bytes = 0u64;
        for (i, file) in files.iter().enumerate() {
            if !many || file.size > small {
                jobs.push_back(Job::One(i));
                continue;
            }
            if !batch.is_empty() && (bytes + file.size > most || batch.len() >= BATCH_FILES) {
                jobs.push_back(Job::Batch(std::mem::take(&mut batch)));
                bytes = 0;
            }
            bytes += file.size;
            batch.push(i);
        }
        if !batch.is_empty() {
            jobs.push_back(Job::Batch(batch));
        }

        let jobs = Mutex::new(jobs);
        let stop = AtomicBool::new(false);
        let in_a_row = AtomicUsize::new(0);
        let mut results: Vec<Option<Result<()>>> = (0..files.len()).map(|_| None).collect();
        let (tx, rx) = mpsc::channel::<(usize, Result<()>)>();
        let link = &self.link;
        let agent = &self.agent;
        std::thread::scope(|scope| {
            for _ in 0..at_once.clamp(1, 8) {
                let tx = tx.clone();
                let (jobs, stop, in_a_row) = (&jobs, &stop, &in_a_row);
                scope.spawn(move || loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some(job) = jobs.lock().unwrap().pop_front() else {
                        return;
                    };
                    let done = |i: usize, result: Result<()>| {
                        let _ = tx.send((i, result));
                    };
                    let failed = match job {
                        Job::One(i) => {
                            let f = &files[i];
                            let result = upload_one(
                                link,
                                agent,
                                header,
                                piece,
                                &f.local,
                                &super::join(root, &f.rel),
                                &mut |_| !stop.load(Ordering::Relaxed),
                            );
                            let failed = result.is_err();
                            done(i, result);
                            failed
                        }
                        Job::Batch(batch) => {
                            match send_batch(link, agent, header, root, piece, files, &batch, &done)
                            {
                                Ok(()) => false,
                                Err(e) => {
                                    let text = e.to_string();
                                    for i in batch {
                                        done(i, Err(fail(text.clone())));
                                    }
                                    true
                                }
                            }
                        }
                    };
                    if failed {
                        if in_a_row.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_FAILURES_IN_A_ROW {
                            stop.store(true, Ordering::Relaxed);
                        }
                    } else {
                        in_a_row.store(0, Ordering::Relaxed);
                    }
                });
            }
            drop(tx);
            for (i, result) in rx {
                if results[i].is_some() {
                    continue;
                }
                if !on_file(i, &result) {
                    stop.store(true, Ordering::Relaxed);
                }
                results[i] = Some(result);
            }
        });
        let why = if in_a_row.load(Ordering::Relaxed) >= MAX_FAILURES_IN_A_ROW {
            "too many uploads in a row failed"
        } else {
            "stopped"
        };
        results
            .into_iter()
            .map(|r| r.unwrap_or_else(|| Err(not_sent(why))))
            .collect()
    }

    fn may_write(&mut self) -> Option<bool> {
        self.info().write.or(Some(self.link.write).filter(|w| !w))
    }

    fn checksums(&mut self, paths: &[String]) -> Result<Option<Vec<Option<String>>>> {
        if !self.info().has("sums") {
            return Ok(None);
        }
        #[derive(Deserialize)]
        struct Sums {
            sums: std::collections::HashMap<String, Option<String>>,
        }
        let mut found: std::collections::HashMap<String, Option<String>> = Default::default();
        let mut left: Vec<&String> = paths.iter().collect();
        while !left.is_empty() {
            let ask: Vec<&String> = left.iter().take(SUMS_AT_ONCE).copied().collect();
            let joined = ask
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let got: Sums =
                self.link
                    .request(&self.agent, "sums", &[("paths", joined.as_str())])?;
            if got.sums.is_empty() {
                return Err(fail("the host gave no checksums"));
            }
            found.extend(got.sums);
            left.retain(|p| !found.contains_key(*p));
        }
        Ok(Some(
            paths
                .iter()
                .map(|p| found.get(p).cloned().flatten())
                .collect(),
        ))
    }

    fn remove_file(&mut self, path: &str) -> Result<()> {
        self.ask::<serde_json::Value>("rm", path).map(|_| ())
    }

    fn start_dir(&mut self) -> Result<String> {
        if let Some(root) = &self.root {
            return Ok(root.clone());
        }
        let root: Root = self.link.request(&self.agent, "root", &[])?;
        self.root = Some(root.root.clone());
        Ok(root.root)
    }
}

/// Checks a plugin connection step by step: the code, then WordPress's
/// folder.
pub(crate) fn check(connection: &Connection, secret: Option<&str>) -> check::Report {
    let mut done = Vec::new();
    let mut plugin = match Plugin::connect(connection, secret) {
        Ok(plugin) => plugin,
        Err(e) => {
            let stop = Stopped::new(
                Stage::Login,
                Whose::Access,
                format!("{} did not take the connection code: {e}.", connection.host),
                "Make a new connection code under Tools › Stackyard Connect on the live site and paste it into this connection. A code stops working after a day without use.",
            );
            return check::report(connection.protocol, done, Some(stop), None);
        }
    };
    done.push(check::ok(
        Stage::Login,
        format!("{} took the connection code.", connection.host),
    ));
    let listed = plugin
        .start_dir()
        .and_then(|root| plugin.list(&root).map(|l| (root, l.len())));
    let stop = match listed {
        Ok((root, count)) => {
            done.push(check::ok(
                Stage::Files,
                format!("WordPress's folder {root} holds {count} files and folders."),
            ));
            None
        }
        Err(e) => Some(Stopped::new(
            Stage::Files,
            Whose::Server,
            format!("Listing WordPress's folder failed: {e}."),
            "Update the Stackyard Connect plugin on the live site.",
        )),
    };
    check::report(connection.protocol, done, stop, None)
}
