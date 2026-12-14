//! Updates to Stackyard itself. Releases carry a signature made with a key
//! only the maintainer holds; the public half is in `tauri.conf.json`, and
//! an update whose signature doesn't match it is never installed. A build
//! without a public key never checks.
//!
//! Nothing installs on its own: a check (at start, every half hour, and
//! when the window comes forward, while the "updates" module is on) only
//! finds a newer version. Stackyard
//! then says so with a system notification, a tray menu item and a notice
//! in the window, and the person installs it from there or from Settings.
//!
//! Two channels: stable reads the newest release's `latest.json`; beta
//! reads the one on the moving `beta` release, which the release workflow
//! updates for every version, beta or stable. Roll back installs the
//! version that ran before the last update, from that release's own
//! `latest.json`, so it is checked against the same key.
//!
//! Stackyard Pro: with an active licence, updates come from the Pro feed
//! on the licence server instead, which checks the licence file sent with
//! each request and passes on the newest published Pro release (always the
//! stable one; Pro has no beta channel yet). A build without Pro (the free
//! app) whose licence becomes active takes the same version from that feed
//! as an update too: that is how a key turns the free app into Pro. Pro
//! builds are signed with the same key, so the check above still holds.
//! When the licence ends, the app goes back to the free feed.
//!
//! What a release brings comes from `CHANGELOG.md`: the release workflow
//! puts the new version's section in `latest.json`, and the section for
//! this build's own version is built in, shown once after an update.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use stackyard_core::engine::Engine;
use stackyard_core::settings::Settings;
use stackyard_core::{licence, paths};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

const EVERY: Duration = Duration::from_secs(30 * 60);
/// A window coming forward checks again at most this often.
const ON_FOCUS: Duration = Duration::from_secs(10 * 60);
const CHANGELOG: &str = include_str!("../../CHANGELOG.md");
const RELEASES: &str = "https://github.com/ljamov/Stackyard/releases";

#[derive(Default)]
pub struct Updates(Mutex<State>);

impl Updates {
    /// `just_updated`: this start follows an update made from the app.
    pub fn new(just_updated: bool) -> Self {
        Updates(Mutex::new(State {
            just_updated,
            ..State::default()
        }))
    }
}

#[derive(Default)]
struct State {
    found: Option<Update>,
    /// The update found installs Stackyard Pro over this free build.
    found_pro: bool,
    checking: bool,
    installing: bool,
    checked_at: Option<u64>,
    /// When the last check began, successful or not.
    started_at: Option<std::time::Instant>,
    problem: Option<String>,
    /// The version the person was last told about, so each one is
    /// announced once per run.
    announced: Option<String>,
    just_updated: bool,
}

#[derive(Clone, Serialize)]
pub struct Available {
    pub version: String,
    pub notes: Option<String>,
    /// It is Stackyard Pro, replacing this free build (the licence key
    /// was just added).
    pub pro: bool,
}

#[derive(Clone, Serialize)]
pub struct UpdateView {
    pub current: String,
    /// This build knows the key updates are signed with.
    pub configured: bool,
    pub checking: bool,
    pub installing: bool,
    pub available: Option<Available>,
    /// Milliseconds since 1970.
    pub checked_at: Option<u64>,
    pub problem: Option<String>,
    /// What this version brought, from the changelog.
    pub whats_new: Option<String>,
    /// Stackyard has just restarted into this version after an update.
    pub just_updated: bool,
    /// Updates come from the beta channel.
    pub beta: bool,
    /// The version that ran before the last update, which Roll back
    /// goes back to.
    pub previous: Option<String>,
}

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

/// Whether this build can check: it was given the public key.
pub fn configured<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

pub fn view<R: Runtime>(app: &AppHandle<R>) -> UpdateView {
    let state = app.state::<Updates>();
    let state = state.0.lock().unwrap();
    let current = app.package_info().version.to_string();
    UpdateView {
        whats_new: notes_for(CHANGELOG, &current),
        just_updated: state.just_updated,
        current,
        configured: configured(app),
        checking: state.checking,
        installing: state.installing,
        available: state.found.as_ref().map(|u| Available {
            version: u.version.clone(),
            notes: u.body.clone().filter(|b| !b.trim().is_empty()),
            pro: state.found_pro,
        }),
        checked_at: state.checked_at,
        problem: state.problem.clone(),
        beta: beta(),
        previous: previous_version().filter(|v| *v != app.package_info().version.to_string()),
    }
}

fn beta() -> bool {
    Settings::load().is_ok_and(|s| s.beta_updates)
}

/// Where updates come from: the Pro feed while a licence is active here
/// (with the licence file to show for it), else the free releases.
enum Feed {
    Free,
    Pro(String),
}

fn feed() -> Feed {
    match licence::update_token(&paths::home()) {
        Some(token) => Feed::Pro(token),
        None => Feed::Free,
    }
}

/// The Pro feed for `channel`: `latest`, or a release tag for Roll back.
fn pro_feed_url(channel: &str) -> String {
    format!("{}/v1/updates/pro/{channel}/latest.json", licence::server())
}

/// The updater for `feed`: on the free feed, the chosen channel (beta
/// reads the `beta` release's `latest.json` instead of the newest
/// release's); on the Pro feed, the newest Pro release.
fn updater<R: Runtime>(
    app: &AppHandle<R>,
    feed: &Feed,
) -> tauri_plugin_updater::Result<tauri_plugin_updater::Updater> {
    match feed {
        Feed::Free if !beta() => app.updater(),
        Feed::Free => {
            let url = format!("{RELEASES}/download/beta/latest.json");
            app.updater_builder()
                .endpoints(vec![url.parse().expect("a valid address")])?
                .build()
        }
        Feed::Pro(token) => {
            let builder = app
                .updater_builder()
                .endpoints(vec![pro_feed_url("latest")
                    .parse()
                    .expect("a valid address")])?
                .header("Authorization", format!("Licence {token}"))?;
            if stackyard_pro::INCLUDED {
                builder.build()
            } else {
                // This build has no Pro: the same version from the Pro
                // feed is the switch to Pro.
                builder
                    .version_comparator(|current, remote| remote.version >= current)
                    .build()
            }
        }
    }
}

/// Whether `feed` would replace this free build with Stackyard Pro.
fn switches_to_pro(feed: &Feed) -> bool {
    matches!(feed, Feed::Pro(_)) && !stackyard_pro::INCLUDED
}

/// Looks in the right feed. A free build with an active licence looks for
/// Pro first and, when the Pro feed has nothing (or can't be reached),
/// for a newer free version. Returns what it found and whether it is Pro.
async fn find<R: Runtime>(
    app: &AppHandle<R>,
) -> tauri_plugin_updater::Result<(Option<Update>, bool)> {
    let feed = feed();
    let first = match updater(app, &feed) {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    if !switches_to_pro(&feed) {
        return first.map(|found| (found, false));
    }
    if let Ok(Some(found)) = first {
        return Ok((Some(found), true));
    }
    if let Err(e) = &first {
        crate::applog::info(&format!(
            "Stackyard Pro is not available to install yet: {e}"
        ));
    }
    let found = updater(app, &Feed::Free)?.check().await?;
    Ok((found, false))
}

/// Switches between the stable and beta channels and checks again.
pub async fn set_beta<R: Runtime>(app: &AppHandle<R>, on: bool) -> Result<UpdateView, String> {
    let mut settings = Settings::load().map_err(|e| e.to_string())?;
    settings.beta_updates = on;
    settings.save().map_err(|e| e.to_string())?;
    app.state::<Updates>().0.lock().unwrap().found = None;
    Ok(check(app).await)
}

/// A version number as releases are tagged: digits, dots, and an
/// optional `-beta.1` style ending.
fn plain_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() < 40
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && v.starts_with(|c: char| c.is_ascii_digit())
}

/// Installs the version that ran before the last update. It comes from
/// that release's own signed `latest.json`, so the key check still holds.
pub async fn roll_back<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let current = app.package_info().version.to_string();
    let Some(version) = previous_version().filter(|v| *v != current && plain_version(v)) else {
        return Err("There is no earlier version to go back to.".into());
    };
    let tag = format!("v{version}");
    let wanted = version.clone();
    // A Pro build goes back to a Pro release while the licence is active.
    let feed = match feed() {
        Feed::Pro(token) if stackyard_pro::INCLUDED => Feed::Pro(token),
        _ => Feed::Free,
    };
    // Exactly the version wanted, not only a newer one.
    let found = updater_for_release(app, &feed, &tag, wanted)
        .map_err(|e| explain(&e))?
        .check()
        .await
        .map_err(|e| explain(&e))?
        .ok_or_else(|| format!("Stackyard {version} is no longer published for this system."))?;
    {
        let state = app.state::<Updates>();
        let mut state = state.0.lock().unwrap();
        if state.installing {
            return Err("An update is already being installed.".into());
        }
        state.found = Some(found);
        state.found_pro = false;
    }
    install(app).await
}

/// The updater for one release, taking exactly `wanted`.
fn updater_for_release<R: Runtime>(
    app: &AppHandle<R>,
    feed: &Feed,
    tag: &str,
    wanted: String,
) -> tauri_plugin_updater::Result<tauri_plugin_updater::Updater> {
    let url = match feed {
        Feed::Pro(_) => pro_feed_url(tag),
        Feed::Free => format!("{RELEASES}/download/{tag}/latest.json"),
    };
    let mut builder = app
        .updater_builder()
        .endpoints(vec![url.parse().expect("a valid address")])?;
    if let Feed::Pro(token) = feed {
        builder = builder.header("Authorization", format!("Licence {token}"))?;
    }
    builder
        .version_comparator(move |_, remote| remote.version.to_string() == wanted)
        .build()
}

/// Looks for a newer version and remembers what it found.
pub async fn check<R: Runtime>(app: &AppHandle<R>) -> UpdateView {
    if !configured(app) {
        return view(app);
    }
    {
        let state = app.state::<Updates>();
        let mut state = state.0.lock().unwrap();
        if state.checking || state.installing {
            drop(state);
            return view(app);
        }
        state.checking = true;
        state.started_at = Some(std::time::Instant::now());
    }
    let result = find(app).await;
    {
        let state = app.state::<Updates>();
        let mut state = state.0.lock().unwrap();
        state.checking = false;
        state.checked_at = Some(now_ms());
        match result {
            Ok((found, pro)) => {
                state.found = found;
                state.found_pro = pro;
                state.problem = None;
            }
            Err(e) => state.problem = Some(explain(&e)),
        }
    }
    let view = view(app);
    // The window shows when it last checked, and the update when there is one.
    let _ = app.emit("update-available", view.clone());
    if let Some(available) = &view.available {
        let first_time = {
            let state = app.state::<Updates>();
            let mut state = state.0.lock().unwrap();
            let first = state.announced.as_deref() != Some(available.version.as_str());
            state.announced = Some(available.version.clone());
            first
        };
        if first_time {
            announce(app, &available.version, available.pro);
        }
    }
    view
}

/// Tells the person about a new version: in the tray menu, and with a
/// system notification unless they are looking at Stackyard already (the
/// window shows its own notice).
fn announce<R: Runtime>(app: &AppHandle<R>, version: &str, pro: bool) {
    crate::tray::set_update(app, Some(version));
    let looking = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    if looking {
        return;
    }
    let (title, body) = if pro {
        (
            "Stackyard Pro is ready to install".to_string(),
            "Your licence is active. Open Stackyard to install Pro.",
        )
    } else {
        (
            format!("Stackyard {version} is available"),
            "Open Stackyard to see what's new and update.",
        )
    };
    let shown = app.notification().builder().title(title).body(body).show();
    if let Err(e) = shown {
        crate::applog::error(&format!("could not show the update notification: {e}"));
    }
}

/// The person has seen what this version brought.
pub fn seen_whats_new<R: Runtime>(app: &AppHandle<R>) -> UpdateView {
    app.state::<Updates>().0.lock().unwrap().just_updated = false;
    view(app)
}

/// Downloads the update, stops every service, installs it and starts the
/// new version. On Windows the installer closes Stackyard itself.
pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let update = {
        let state = app.state::<Updates>();
        let mut state = state.0.lock().unwrap();
        if state.installing {
            return Err("The update is already being installed.".into());
        }
        let Some(update) = state.found.clone() else {
            return Err("There is no update to install. Check for updates first.".into());
        };
        state.installing = true;
        update
    };
    let mut done = 0u64;
    let emitter = app.clone();
    let bytes = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                let _ = emitter.emit("update-progress", Progress { done, total });
            },
            || {},
        )
        .await;
    let result = bytes.map_err(|e| explain(&e)).and_then(|bytes| {
        let engine = app.state::<Arc<Engine>>();
        stackyard_pro::app::set_quitting(true);
        remember_running(&engine.running());
        let current = app.package_info().version.to_string();
        let _ = std::fs::write(updated_file(), &current);
        let _ = std::fs::write(previous_file(), &current);
        engine.shutdown();
        update.install(bytes).map_err(|e| {
            stackyard_pro::app::set_quitting(false);
            let _ = std::fs::remove_file(resume_file());
            let _ = std::fs::remove_file(updated_file());
            explain(&e)
        })
    });
    match result {
        Ok(()) => app.restart(),
        Err(message) => {
            let state = app.state::<Updates>();
            let mut state = state.0.lock().unwrap();
            state.installing = false;
            state.problem = Some(message.clone());
            Err(message)
        }
    }
}

fn resume_file() -> std::path::PathBuf {
    stackyard_core::paths::home()
        .join("run")
        .join("resume-after-update.json")
}

/// The version that ran before the last update; kept, unlike
/// `updated-from.txt`, so Roll back can be offered later.
fn previous_file() -> std::path::PathBuf {
    stackyard_core::paths::home()
        .join("run")
        .join("previous-version.txt")
}

fn previous_version() -> Option<String> {
    std::fs::read_to_string(previous_file())
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn updated_file() -> std::path::PathBuf {
    stackyard_core::paths::home()
        .join("run")
        .join("updated-from.txt")
}

/// Whether this start follows an update installed from the app, once: the
/// record is removed as it is read.
pub fn take_just_updated() -> bool {
    let file = updated_file();
    let found = file.exists();
    let _ = std::fs::remove_file(file);
    found
}

/// The section of the changelog headed `## <version>`, without the heading.
fn notes_for(changelog: &str, version: &str) -> Option<String> {
    let mut lines = changelog.lines();
    lines.find(|line| {
        line.strip_prefix("## ")
            .and_then(|rest| rest.trim().strip_prefix(version))
            .is_some_and(|after| after.is_empty() || after.starts_with([' ', '(', '-']))
    })?;
    let section: Vec<&str> = lines.take_while(|line| !line.starts_with("## ")).collect();
    let text = section.join("\n").trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn remember_running(ids: &[String]) {
    let file = resume_file();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string(ids) {
        let _ = std::fs::write(file, json);
    }
}

/// The services that ran before an update restarted Stackyard, once: the
/// record is removed as it is read.
pub fn take_resume() -> Vec<String> {
    let file = resume_file();
    let ids = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_file(file);
    ids
}

/// Checks right after start, then every half hour, while the "updates"
/// module is on.
pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    if !configured(app) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio_sleep(Duration::from_secs(3)).await;
        loop {
            let on = Settings::load().is_ok_and(|s| s.module_enabled("updates"));
            if on {
                check(&app).await;
            }
            tokio_sleep(EVERY).await;
        }
    });
}

/// The window came forward: check again unless a check began in the last
/// ten minutes, so someone who left Stackyard open sees a new release
/// without restarting it.
pub fn on_focus<R: Runtime>(app: &AppHandle<R>) {
    if !configured(app) {
        return;
    }
    let due = {
        let state = app.state::<Updates>();
        let state = state.0.lock().unwrap();
        !state.checking
            && !state.installing
            && state.started_at.is_some_and(|at| at.elapsed() >= ON_FOCUS)
    };
    if !due || !Settings::load().is_ok_and(|s| s.module_enabled("updates")) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        check(&app).await;
    });
}

async fn tokio_sleep(duration: Duration) {
    // A blocking sleep on a worker thread keeps tokio's timer feature out.
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(duration)).await;
}

fn explain(e: &tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error;
    match e {
        Error::Reqwest(_) | Error::Network(_) => {
            "Couldn't reach the update server. Check your connection and try again.".into()
        }
        Error::Minisign(_) | Error::SignatureUtf8(_) | Error::Base64(_) => {
            "The update's signature doesn't match Stackyard's key, so it was not installed.".into()
        }
        Error::ReleaseNotFound | Error::TargetNotFound(_) | Error::TargetsNotFound(..) => {
            "No update is published for this system yet.".into()
        }
        other => other.to_string(),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "# What's new\n\nIntro.\n\n## 0.3.10\n\n- Ten.\n\n## 0.3.1 (2026-10-16)\n\n- One.\n- Two.\n\n## 0.3.0\n\n## 0.2.0\n- Old.\n";

    #[test]
    fn takes_only_plain_versions() {
        assert!(plain_version("0.25.0"));
        assert!(plain_version("0.26.0-beta.1"));
        assert!(!plain_version("../x"));
        assert!(!plain_version("v0.25.0"));
        assert!(!plain_version(""));
    }

    #[test]
    fn finds_a_version_section() {
        assert_eq!(notes_for(LOG, "0.3.1").as_deref(), Some("- One.\n- Two."));
        assert_eq!(notes_for(LOG, "0.3.10").as_deref(), Some("- Ten."));
        assert_eq!(notes_for(LOG, "0.2.0").as_deref(), Some("- Old."));
        assert_eq!(notes_for(LOG, "0.3.0"), None);
        assert_eq!(notes_for(LOG, "0.4.0"), None);
    }
}
