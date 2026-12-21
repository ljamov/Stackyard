//! Commands for a site's remote servers (SFTP, FTPS, FTP) and its Git
//! repository. Everything that talks to a server runs on a worker thread;
//! transfers report as `remote-progress` events and can be stopped.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use stackyard_core::git;
use stackyard_core::paths;
use stackyard_core::remote::{
    self, history, ignore, secrets, sync, Action, Compare, Connection, ConnectionInput, Direction,
    Listing, Outcome, Plan, PlannedFile, Progress, RemoteStore, Sessions,
};
use stackyard_core::services::ServiceManager;
use stackyard_core::settings::Settings;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{err, CmdResult};

/// Open logins, and a stop switch for each connection that is busy.
#[derive(Default)]
pub struct RemoteState {
    pub(crate) sessions: Sessions,
    busy: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// What each watched connection's local folder held at the last look.
    watched: Mutex<HashMap<String, sync::Snapshot>>,
}

#[derive(Serialize)]
pub struct ConnectionView {
    #[serde(flatten)]
    connection: Connection,
    has_password: bool,
    busy: bool,
}

#[derive(Serialize)]
pub struct RemoteView {
    connections: Vec<ConnectionView>,
    /// Where passwords are kept, e.g. "Windows Credential Manager".
    secret_store: &'static str,
}

#[derive(Serialize)]
pub struct TestView {
    /// Where the server starts, when logging in worked.
    start_dir: Option<String>,
    error: Option<String>,
    /// A certificate the system does not trust, which the user may choose to.
    certificate: Option<String>,
    /// The server's key is not the one trusted before.
    key_changed: bool,
}

#[derive(Clone, Serialize)]
struct ProgressEvent {
    id: String,
    #[serde(flatten)]
    progress: Progress,
}

fn require(module: &str) -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module(module))
        .map_err(err)
}

fn view(state: &RemoteState, site: &str) -> CmdResult<RemoteView> {
    let store = RemoteStore::load().map_err(err)?;
    let busy = state.busy.lock().unwrap();
    Ok(RemoteView {
        connections: store
            .for_site(site)
            .map(|c| ConnectionView {
                has_password: remote::has_password(&c.id),
                busy: busy.contains_key(&c.id),
                connection: c.clone(),
            })
            .collect(),
        secret_store: secrets::store_name(),
    })
}

fn connection(id: &str) -> CmdResult<Connection> {
    RemoteStore::load()
        .and_then(|s| s.get(id).cloned())
        .map_err(err)
}

/// The project folder of a site, parked ones included.
fn site_folder(domain: &str) -> CmdResult<PathBuf> {
    ServiceManager::open()
        .sites()
        .map_err(err)?
        .into_iter()
        .find(|s| s.site.domain() == domain)
        // A theme or plugin project: its own folder, not its WordPress.
        .map(|s| stackyard_core::projects::folder(&s.site).to_path_buf())
        .ok_or_else(|| format!("no site named {domain}"))
}

/// Runs server work on a worker thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

/// Marks a connection busy for one transfer; a second at once is refused.
struct Busy {
    app: AppHandle,
    id: String,
    stop: Arc<AtomicBool>,
}

impl Busy {
    fn start(app: &AppHandle, id: &str) -> CmdResult<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let state = app.state::<RemoteState>();
        let mut busy = state.busy.lock().unwrap();
        if busy.contains_key(id) {
            return Err("this connection is busy; wait for it or stop it first".into());
        }
        busy.insert(id.to_string(), stop.clone());
        Ok(Self {
            app: app.clone(),
            id: id.to_string(),
            stop,
        })
    }

    /// Sends progress to the interface; false once the user pressed Stop.
    fn report(&self, progress: Progress) -> bool {
        let _ = self.app.emit(
            "remote-progress",
            ProgressEvent {
                id: self.id.clone(),
                progress,
            },
        );
        !self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.app
            .state::<RemoteState>()
            .busy
            .lock()
            .unwrap()
            .remove(&self.id);
    }
}

#[tauri::command]
pub async fn remote_connections(
    site: String,
    state: State<'_, RemoteState>,
) -> CmdResult<RemoteView> {
    require("remote")?;
    view(&state, &site)
}

/// Adds a connection (no `id`) or changes one.
#[tauri::command(async)]
pub fn remote_save(
    id: Option<String>,
    input: ConnectionInput,
    state: State<'_, RemoteState>,
) -> CmdResult<RemoteView> {
    require("remote")?;
    let site = input.site.clone();
    let mut store = RemoteStore::load().map_err(err)?;
    match id {
        Some(id) => {
            store.update(&id, input).map_err(err)?;
            state.sessions.close(&id);
        }
        None => {
            store.add(input).map_err(err)?;
        }
    }
    store.save().map_err(err)?;
    view(&state, &site)
}

#[tauri::command(async)]
pub fn remote_remove(id: String, state: State<'_, RemoteState>) -> CmdResult<RemoteView> {
    let mut store = RemoteStore::load().map_err(err)?;
    let removed = store.remove(&id).map_err(err)?;
    store.save().map_err(err)?;
    state.sessions.close(&id);
    view(&state, &removed.site)
}

/// Trusts a certificate or server key (`None` forgets the trusted one).
#[tauri::command(async)]
pub fn remote_trust(
    id: String,
    fingerprint: Option<String>,
    state: State<'_, RemoteState>,
) -> CmdResult<RemoteView> {
    let mut store = RemoteStore::load().map_err(err)?;
    store.set_server_key(&id, fingerprint).map_err(err)?;
    store.save().map_err(err)?;
    state.sessions.close(&id);
    let site = store.get(&id).map_err(err)?.site.clone();
    view(&state, &site)
}

#[tauri::command]
pub async fn remote_test(app: AppHandle, id: String) -> CmdResult<TestView> {
    require("remote")?;
    let connection = connection(&id)?;
    blocking(move || {
        let state = app.state::<RemoteState>();
        Ok(match state.sessions.test(&connection) {
            Ok(dir) => TestView {
                start_dir: Some(dir),
                error: None,
                certificate: None,
                key_changed: false,
            },
            Err(e) => TestView {
                start_dir: None,
                certificate: match &e {
                    stackyard_core::Error::RemoteCertificate { fingerprint, .. } => {
                        Some(fingerprint.clone())
                    }
                    _ => None,
                },
                key_changed: matches!(e, stackyard_core::Error::ServerKeyChanged { .. }),
                error: Some(e.to_string()),
            },
        })
    })
    .await
}

/// Connects one step at a time and says where it stops and what to try.
#[tauri::command]
pub async fn remote_check(
    app: AppHandle,
    id: String,
) -> CmdResult<stackyard_core::remote::check::Report> {
    require("remote")?;
    let connection = connection(&id)?;
    blocking(move || Ok(app.state::<RemoteState>().sessions.check(&connection, None))).await
}

#[tauri::command]
pub async fn remote_browse(app: AppHandle, id: String, dir: Option<String>) -> CmdResult<Listing> {
    require("remote")?;
    let connection = connection(&id)?;
    blocking(move || {
        app.state::<RemoteState>()
            .sessions
            .browse(&connection, dir.as_deref())
            .map_err(err)
    })
    .await
}

/// Works out what to transfer. `paths`, relative to the connection's
/// folders, limits it to those files and folders.
#[tauri::command]
pub async fn remote_plan(
    app: AppHandle,
    id: String,
    direction: Direction,
    compare: Option<Compare>,
    delete: bool,
    paths: Option<Vec<String>>,
) -> CmdResult<Plan> {
    require("remote")?;
    let mut connection = connection(&id)?;
    let local = remote::local_root(&connection, &site_folder(&connection.site)?);
    // The ignore list goes with the connection's own.
    for pattern in ignore::for_site(&paths::home(), &connection.site) {
        if !connection.skip.contains(&pattern) {
            connection.skip.push(pattern);
        }
    }
    blocking(move || {
        let busy = Busy::start(&app, &id)?;
        app.state::<RemoteState>()
            .sessions
            .plan(
                &connection,
                &local,
                direction,
                compare.unwrap_or_default(),
                delete,
                paths.as_deref(),
                &mut |p| busy.report(p),
            )
            .map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn remote_run(app: AppHandle, id: String, files: Vec<PlannedFile>) -> CmdResult<Outcome> {
    require("remote")?;
    let connection = connection(&id)?;
    let local = remote::local_root(&connection, &site_folder(&connection.site)?);
    let home = paths::home();
    blocking(move || {
        let busy = Busy::start(&app, &id)?;
        let sessions = &app.state::<RemoteState>().sessions;
        let changes_server = files
            .iter()
            .any(|f| matches!(f.action, Action::Upload | Action::DeleteRemote));
        if !changes_server {
            return sessions
                .run(&connection, &local, &files, &mut |p| busy.report(p))
                .map_err(err);
        }
        // The server's copies of what changes are kept first, for Undo.
        let (backup, keep_dir) = history::start(&home, &connection.id).map_err(err)?;
        let ran = sessions.run_keeping(&connection, &local, &files, &keep_dir, &mut |p| {
            busy.report(p)
        });
        let (mut outcome, kept) = match ran {
            Ok(x) => x,
            Err(e) => {
                let _ = history::remove(&home, &connection.id, &backup);
                return Err(err(e));
            }
        };
        outcome.backup = history::finish(&home, &connection.id, &backup, kept)
            .map_err(err)?
            .map(|b| b.id);
        Ok(outcome)
    })
    .await
}

#[derive(Serialize)]
pub struct WatchCheck {
    /// Files new or saved since the last look, ready to upload.
    saved: Vec<PlannedFile>,
    /// Files gone from the folder since the last look; never deleted by watching.
    gone: Vec<String>,
    /// True on the first look, which only notes what is there.
    started: bool,
}

/// Looks at a connection's local folder for files saved since the last look.
/// The ignore list applies, so ignored files are never pushed.
#[tauri::command]
pub async fn remote_watch_check(app: AppHandle, id: String) -> CmdResult<WatchCheck> {
    require("remote")?;
    let mut connection = connection(&id)?;
    let local = remote::local_root(&connection, &site_folder(&connection.site)?);
    for pattern in ignore::for_site(&paths::home(), &connection.site) {
        if !connection.skip.contains(&pattern) {
            connection.skip.push(pattern);
        }
    }
    blocking(move || {
        let now = sync::snapshot(&local, &connection.skip).map_err(err)?;
        let state = app.state::<RemoteState>();
        let mut watched = state.watched.lock().unwrap_or_else(|e| e.into_inner());
        let check = match watched.get(&id) {
            None => WatchCheck {
                saved: Vec::new(),
                gone: Vec::new(),
                started: true,
            },
            Some(before) => {
                let (saved, gone) = sync::saved_since(before, &now);
                WatchCheck {
                    saved,
                    gone,
                    started: false,
                }
            }
        };
        watched.insert(id, now);
        Ok(check)
    })
    .await
}

/// Stops watching a connection's local folder.
#[tauri::command(async)]
pub fn remote_watch_stop(app: AppHandle, id: String) {
    let state = app.state::<RemoteState>();
    state
        .watched
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
}

/// Uploads that can be undone, newest first.
#[tauri::command]
pub async fn remote_backups(id: String) -> CmdResult<Vec<history::Backup>> {
    Ok(history::list(&paths::home(), &id))
}

/// Puts the server back as it was before an upload.
#[tauri::command]
pub async fn remote_undo(app: AppHandle, id: String, backup: String) -> CmdResult<Outcome> {
    require("remote")?;
    let connection = connection(&id)?;
    let home = paths::home();
    blocking(move || {
        let busy = Busy::start(&app, &id)?;
        history::undo(
            &home,
            &app.state::<RemoteState>().sessions,
            &connection,
            &backup,
            &mut |p| busy.report(p),
        )
        .map_err(err)
    })
    .await
}

#[tauri::command(async)]
pub fn remote_forget_backup(id: String, backup: String) -> CmdResult<Vec<history::Backup>> {
    history::remove(&paths::home(), &id, &backup).map_err(err)?;
    Ok(history::list(&paths::home(), &id))
}

#[tauri::command(async)]
pub fn remote_stop(id: String, state: State<'_, RemoteState>) {
    if let Some(stop) = state.busy.lock().unwrap().get(&id) {
        stop.store(true, Ordering::Relaxed);
    }
}

/// One folder of the site's files, for the two-pane browser; `dir` is
/// relative to the connection's local folder.
#[tauri::command]
pub async fn remote_local_list(id: String, dir: String) -> CmdResult<Vec<remote::Entry>> {
    require("remote")?;
    let connection = connection(&id)?;
    let folder = remote::local_root(&connection, &site_folder(&connection.site)?);
    remote::list_local(&folder, &dir).map_err(err)
}

/// The local folder a connection transfers, to start file pickers in.
#[tauri::command]
pub async fn remote_local_folder(id: String) -> CmdResult<String> {
    let connection = connection(&id)?;
    let folder = remote::local_root(&connection, &site_folder(&connection.site)?);
    Ok(folder.display().to_string())
}

/// Downloads Git for Windows into Stackyard's tools folder (Windows only).
#[tauri::command]
pub async fn install_git() -> CmdResult<String> {
    require("git")?;
    blocking(move || {
        let home = stackyard_core::paths::home();
        git::install(&home, &mut |_| {})
            .map(|p| p.display().to_string())
            .map_err(err)
    })
    .await
}

async fn with_git(
    site: String,
    work: impl FnOnce(&std::path::Path) -> stackyard_core::Result<git::Status> + Send + 'static,
) -> CmdResult<git::Status> {
    require("git")?;
    let folder = site_folder(&site)?;
    blocking(move || work(&folder).map_err(err)).await
}

#[tauri::command]
pub async fn git_status(site: String) -> CmdResult<git::Status> {
    with_git(site, git::status).await
}

/// The last commits on every branch, and the branches, for the graph.
#[tauri::command]
pub async fn git_history(site: String, limit: usize) -> CmdResult<git::History> {
    require("git")?;
    let folder = site_folder(&site)?;
    blocking(move || git::history(&folder, limit).map_err(err)).await
}

#[tauri::command]
pub async fn git_switch(site: String, branch: String) -> CmdResult<git::Status> {
    with_git(site, move |dir| git::switch(dir, &branch)).await
}

#[tauri::command]
pub async fn git_create_branch(site: String, branch: String) -> CmdResult<git::Status> {
    with_git(site, move |dir| git::create_branch(dir, &branch)).await
}

#[tauri::command]
pub async fn git_link(site: String, url: String) -> CmdResult<git::Status> {
    with_git(site, move |dir| git::link(dir, &url)).await
}

#[tauri::command]
pub async fn git_fetch(site: String) -> CmdResult<git::Status> {
    with_git(site, git::fetch).await
}

#[tauri::command]
pub async fn git_pull(site: String) -> CmdResult<git::Status> {
    with_git(site, git::pull).await
}

#[tauri::command]
pub async fn git_push(site: String) -> CmdResult<git::Status> {
    with_git(site, git::push).await
}

#[tauri::command]
pub async fn git_commit(
    site: String,
    message: String,
    name: Option<String>,
    email: Option<String>,
) -> CmdResult<git::Status> {
    with_git(site, move |dir| {
        let identity = match (&name, &email) {
            (Some(n), Some(e)) => Some((n.as_str(), e.as_str())),
            _ => None,
        };
        git::commit(dir, &message, identity)
    })
    .await
}

/// Forgets a removed site's connections and their passwords.
pub fn site_removed(domain: &str) {
    if let Ok(mut store) = RemoteStore::load() {
        if store.for_site(domain).next().is_some() {
            store.forget_site(domain);
            let _ = store.save();
        }
    }
}

/// Keeps a site's connections when its domain changes.
pub fn site_renamed(old: &str, new: &str) {
    if let Ok(mut store) = RemoteStore::load() {
        if store.for_site(old).next().is_some() {
            store.rename_site(old, new);
            let _ = store.save();
        }
    }
}

/// The ignore list, for Settings and for one site's Servers tab.
#[derive(Serialize)]
pub struct IgnoreView {
    /// What Stackyard leaves out unless changed.
    defaults: Vec<String>,
    /// The list for every site.
    all: Vec<String>,
    /// `all` was changed from the defaults.
    changed: bool,
    /// The site's own entries (`!name` takes a name off); empty without a site.
    site: Vec<String>,
    /// What the site leaves out in the end; `all` without a site.
    used: Vec<String>,
}

fn ignore_view(settings: &Settings, site: Option<&str>) -> IgnoreView {
    let list = &settings.upload_ignore;
    IgnoreView {
        defaults: ignore::DEFAULTS.iter().map(|s| s.to_string()).collect(),
        all: list.all(),
        changed: list.all.is_some(),
        site: site.map(|d| list.site(d)).unwrap_or_default(),
        used: site.map_or_else(|| list.all(), |d| list.for_site(d)),
    }
}

#[tauri::command]
pub async fn upload_ignore(site: Option<String>) -> CmdResult<IgnoreView> {
    let settings = Settings::load().map_err(err)?;
    Ok(ignore_view(&settings, site.as_deref()))
}

/// Changes the list for every site; `None` puts the defaults back.
#[tauri::command]
pub fn set_upload_ignore(list: Option<Vec<String>>, site: Option<String>) -> CmdResult<IgnoreView> {
    let mut settings = Settings::load().map_err(err)?;
    settings.upload_ignore.set_all(list);
    settings.save().map_err(err)?;
    Ok(ignore_view(&settings, site.as_deref()))
}

/// Changes one site's own entries.
#[tauri::command]
pub fn set_site_upload_ignore(site: String, list: Vec<String>) -> CmdResult<IgnoreView> {
    if !ignore::known_site(&paths::home(), &site) && site_folder(&site).is_err() {
        return Err(format!("no site named {site}"));
    }
    let mut settings = Settings::load().map_err(err)?;
    settings.upload_ignore.set_site(&site, list);
    settings.save().map_err(err)?;
    Ok(ignore_view(&settings, Some(&site)))
}

/// The usable lines of a site's `.gitignore`, to add to its ignore list.
#[tauri::command]
pub async fn site_gitignore(site: String) -> CmdResult<Vec<String>> {
    Ok(ignore::from_gitignore(&site_folder(&site)?))
}

/// A file's text here and on the server, for the line-by-line compare.
#[derive(Serialize)]
pub struct FileCompare {
    /// `None` when the file isn't on that side, or is too big or not text.
    local: Option<String>,
    server: Option<String>,
    local_size: Option<u64>,
    server_size: Option<u64>,
    /// Either side holds bytes that aren't text (an image, an archive).
    binary: bool,
    /// Either side is bigger than this compare reads.
    too_big: bool,
}

const COMPARE_MAX: u64 = 2 * 1024 * 1024;

fn as_text(bytes: Option<Vec<u8>>) -> (Option<String>, bool) {
    match bytes {
        None => (None, false),
        Some(b) if b.iter().take(8192).any(|c| *c == 0) => (None, true),
        Some(b) => match String::from_utf8(b) {
            Ok(t) => (Some(t), false),
            Err(e) => (
                Some(String::from_utf8_lossy(e.as_bytes()).into_owned()),
                false,
            ),
        },
    }
}

#[tauri::command]
pub async fn remote_compare_file(
    app: AppHandle,
    id: String,
    path: String,
) -> CmdResult<FileCompare> {
    require("remote")?;
    let connection = connection(&id)?;
    let local = remote::local_root(&connection, &site_folder(&connection.site)?);
    let work = paths::home().join("tmp");
    blocking(move || {
        let busy = Busy::start(&app, &id)?;
        let pair = app
            .state::<RemoteState>()
            .sessions
            .file_pair(&connection, &local, &path, COMPARE_MAX, &work)
            .map_err(err)?;
        drop(busy);
        let too_big = pair.local_size.is_some_and(|s| s > COMPARE_MAX)
            || pair.server_size.is_some_and(|s| s > COMPARE_MAX);
        let (local_text, a) = as_text(pair.local);
        let (server_text, b) = as_text(pair.server);
        Ok(FileCompare {
            local: local_text,
            server: server_text,
            local_size: pair.local_size,
            server_size: pair.server_size,
            binary: a || b,
            too_big,
        })
    })
    .await
}
