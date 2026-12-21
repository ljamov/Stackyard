//! Commands for the WordPress tab of a site's tools. Each runs on a worker
//! thread: WP-CLI and database dumps can take a while.

use std::path::PathBuf;

use serde::Serialize;
use stackyard_core::paths;
use stackyard_core::settings::Settings;
use stackyard_core::wordpress::{
    self, repair, woo, CoreUpdate, DebugSettings, DiskUse, Extension, ExtensionAction, Kind,
    LogTail, Overview, Replaced, User, WpSite,
};

use crate::{err, sitetools::find_site, CmdResult};
use stackyard_core::wordpress::update::{self, UpdateItem, UpdateProgress, UpdateRun};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

/// Set by Stop while updates run.
static UPDATES_STOP: AtomicBool = AtomicBool::new(false);
static UPDATES_BUSY: AtomicBool = AtomicBool::new(false);

/// How far along a site's updates are, for `wp-update-progress`.
#[derive(Clone, Serialize)]
struct UpdateEvent {
    domain: String,
    #[serde(flatten)]
    progress: UpdateProgress,
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

/// The site, checked to be WordPress, with the module on.
fn open(domain: &str) -> CmdResult<WpSite> {
    Settings::load()
        .and_then(|s| s.require_module("wordpress"))
        .map_err(err)?;
    let (site, _) = find_site(domain)?;
    WpSite::open(&site).map_err(err)
}

/// Runs `work` with the site on a worker thread.
async fn with_site<T: Send + 'static>(
    domain: String,
    work: impl FnOnce(&std::path::Path, &WpSite) -> stackyard_core::Result<T> + Send + 'static,
) -> CmdResult<T> {
    blocking(move || {
        let wp = open(&domain)?;
        work(&paths::home(), &wp).map_err(err)
    })
    .await
}

#[tauri::command]
pub async fn wp_overview(domain: String) -> CmdResult<Overview> {
    with_site(domain, |home, wp| Ok(wordpress::overview(home, wp))).await
}

#[tauri::command]
pub async fn wp_disk_use(domain: String) -> CmdResult<DiskUse> {
    with_site(domain, |home, wp| Ok(wordpress::disk_use(home, wp))).await
}

#[tauri::command]
pub async fn wp_core_update(domain: String) -> CmdResult<CoreUpdate> {
    with_site(domain, wordpress::core_update).await
}

#[tauri::command]
pub async fn wp_update_core(domain: String) -> CmdResult<()> {
    with_site(domain, wordpress::update_core).await
}

/// Every update the site has: WordPress, plugins and themes, or only
/// those of one `kind`.
#[tauri::command]
pub async fn wp_updates(
    domain: String,
    check: bool,
    kind: Option<Kind>,
) -> CmdResult<Vec<UpdateItem>> {
    with_site(domain, move |home, wp| match kind {
        Some(kind) => update::extension_updates(home, wp, kind, check),
        None => update::available_updates(home, wp, check),
    })
    .await
}

/// Makes the updates one after another, telling `wp-update-progress` how
/// far along each is. A download that breaks off goes on where it stopped,
/// here or the next time these updates run.
#[tauri::command]
pub async fn wp_run_updates(
    app: AppHandle,
    domain: String,
    items: Vec<UpdateItem>,
) -> CmdResult<UpdateRun> {
    if UPDATES_BUSY.swap(true, Ordering::SeqCst) {
        return Err("updates are already running; wait for them or stop them first".into());
    }
    UPDATES_STOP.store(false, Ordering::SeqCst);
    let name = domain.clone();
    let result = with_site(domain, move |home, wp| {
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut stage = None;
        Ok(update::run_updates(home, wp, &items, &mut |progress| {
            // Ten a second at most, and every new step.
            let key = (progress.index, progress.stage);
            if stage != Some(key) || last.elapsed().as_millis() >= 100 {
                stage = Some(key);
                last = std::time::Instant::now();
                let _ = app.emit(
                    "wp-update-progress",
                    UpdateEvent {
                        domain: name.clone(),
                        progress,
                    },
                );
            }
            !UPDATES_STOP.load(Ordering::SeqCst)
        }))
    })
    .await;
    UPDATES_BUSY.store(false, Ordering::SeqCst);
    result
}

/// Stops running updates: a download at once, an install once it is done.
#[tauri::command(async)]
pub fn wp_updates_stop() {
    UPDATES_STOP.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn wp_extensions(
    domain: String,
    kind: Kind,
    check_updates: bool,
) -> CmdResult<Vec<Extension>> {
    with_site(domain, move |home, wp| {
        wordpress::extensions(home, wp, kind, check_updates)
    })
    .await
}

#[tauri::command]
pub async fn wp_change_extension(
    domain: String,
    kind: Kind,
    name: String,
    action: ExtensionAction,
) -> CmdResult<Vec<Extension>> {
    with_site(domain, move |home, wp| {
        wordpress::change_extension(home, wp, kind, &name, action)?;
        wordpress::extensions(home, wp, kind, false)
    })
    .await
}

#[tauri::command]
pub async fn wp_install_extension(
    domain: String,
    kind: Kind,
    slug: String,
    activate: bool,
) -> CmdResult<Vec<Extension>> {
    with_site(domain, move |home, wp| {
        wordpress::install_extension(home, wp, kind, &slug, activate)?;
        wordpress::extensions(home, wp, kind, false)
    })
    .await
}

#[tauri::command]
pub async fn wp_users(domain: String) -> CmdResult<Vec<User>> {
    with_site(domain, wordpress::users).await
}

#[tauri::command]
pub async fn wp_add_admin(
    domain: String,
    login: String,
    email: String,
    password: String,
) -> CmdResult<Vec<User>> {
    with_site(domain, move |home, wp| {
        wordpress::add_admin(home, wp, &login, &email, &password)?;
        wordpress::users(home, wp)
    })
    .await
}

#[tauri::command]
pub async fn wp_set_password(domain: String, user: u64, password: String) -> CmdResult<()> {
    with_site(domain, move |home, wp| {
        wordpress::set_password(home, wp, user, &password)
    })
    .await
}

/// Makes a one-time login link and opens it in the browser.
#[tauri::command]
pub async fn wp_login_as(domain: String, user: u64) -> CmdResult<()> {
    let url = with_site(domain, move |home, wp| {
        wordpress::login_link(home, wp, user)
    })
    .await?;
    crate::open_page(url)
}

#[tauri::command]
pub async fn wp_set_debug(domain: String, settings: DebugSettings) -> CmdResult<Overview> {
    with_site(domain.clone(), move |_, wp| {
        wordpress::set_debug(wp, settings)
    })
    .await?;
    wp_overview(domain).await
}

#[tauri::command]
pub async fn wp_log(domain: String) -> CmdResult<LogTail> {
    with_site(domain, |_, wp| wordpress::read_log(wp, 256 * 1024)).await
}

#[tauri::command]
pub async fn wp_clear_log(domain: String) -> CmdResult<()> {
    with_site(domain, |_, wp| wordpress::clear_log(wp)).await
}

#[tauri::command]
pub async fn wp_search_replace(
    domain: String,
    from: String,
    to: String,
    addresses: bool,
    dry_run: bool,
) -> CmdResult<Replaced> {
    with_site(domain, move |home, wp| {
        wordpress::search_replace(home, wp, &from, &to, addresses, dry_run)
    })
    .await
}

#[tauri::command]
pub async fn wp_export_database(domain: String, path: PathBuf) -> CmdResult<()> {
    with_site(domain, move |home, wp| {
        wordpress::export_database(home, wp, &path)
    })
    .await
}

/// Loads a SQL file; returns the backup taken first.
#[tauri::command]
pub async fn wp_import_database(domain: String, path: PathBuf) -> CmdResult<String> {
    with_site(domain, move |home, wp| {
        wordpress::import_database(home, wp, &path)
    })
    .await
}

#[derive(Serialize)]
pub struct PrefixChanged {
    overview: Overview,
    backup: String,
}

/// Renames the tables to a new prefix; returns the backup taken first.
#[tauri::command]
pub async fn wp_change_prefix(domain: String, prefix: String) -> CmdResult<PrefixChanged> {
    let backup = with_site(domain.clone(), move |home, wp| {
        wordpress::change_prefix(home, wp, &prefix)
    })
    .await?;
    Ok(PrefixChanged {
        overview: wp_overview(domain).await?,
        backup,
    })
}

#[tauri::command]
pub async fn wp_optimize_database(domain: String) -> CmdResult<usize> {
    with_site(domain, wordpress::optimize_database).await
}

#[tauri::command]
pub async fn wp_clear_transients(domain: String) -> CmdResult<u64> {
    with_site(domain, wordpress::clear_transients).await
}

/// Looks for problems in the site's database and wp-config.php.
#[tauri::command]
pub async fn wp_check_database(domain: String) -> CmdResult<repair::Report> {
    blocking(move || {
        let (site, _) = find_site(&domain)?;
        repair::check(&paths::home(), &site).map_err(err)
    })
    .await
}

/// Fixes what [`wp_check_database`] found, after backing up.
#[tauri::command]
pub async fn wp_repair_database(domain: String) -> CmdResult<repair::Report> {
    blocking(move || {
        let (site, _) = find_site(&domain)?;
        repair::repair(&paths::home(), &site).map_err(err)
    })
    .await
}

/// The site's database in phpMyAdmin.
#[tauri::command]
pub async fn wp_open_phpmyadmin(app: tauri::AppHandle, domain: String) -> CmdResult<()> {
    let database = with_site(domain, |_, wp| wp.database()).await?;
    crate::open_phpmyadmin(app, Some(database)).await
}

#[derive(Serialize)]
pub struct WooView {
    status: woo::Status,
    gateways: Vec<woo::Gateway>,
}

#[tauri::command]
pub async fn wp_woo(domain: String) -> CmdResult<WooView> {
    with_site(domain, |home, wp| {
        Ok(WooView {
            status: woo::status(home, wp)?,
            gateways: woo::gateways(home, wp)?,
        })
    })
    .await
}

#[tauri::command]
pub async fn wp_woo_run_actions(domain: String) -> CmdResult<String> {
    with_site(domain, woo::run_due_actions).await
}

#[tauri::command]
pub async fn wp_woo_test_mode(domain: String, gateway: String, on: bool) -> CmdResult<WooView> {
    with_site(domain.clone(), move |home, wp| {
        woo::set_test_mode(home, wp, &gateway, on)
    })
    .await?;
    wp_woo(domain).await
}

/// Makes test customers (`kind` `customers`) or orders; returns what was made.
#[tauri::command]
pub async fn wp_woo_create(domain: String, kind: String, count: u32) -> CmdResult<Vec<String>> {
    with_site(domain, move |home, wp| match kind.as_str() {
        "customers" => woo::create_customers(home, wp, count),
        _ => woo::create_orders(home, wp, count),
    })
    .await
}
