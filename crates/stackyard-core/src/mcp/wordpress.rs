//! The WordPress tools: environments, stagings, WP-CLI and merges. Pushing
//! to a live site is never offered here; the user does that in the app.

use serde_json::{json, Value};

use super::tools::{fail, flag, required, settings, Args, Ctx, MAX_LOG_LINES};
use crate::services::ServiceManager;
use crate::sites::Site;
use crate::wordpress::cli::{self, Load};
use crate::wordpress::WpSite;
use crate::wordpress::{self as wp, DebugSettings, Kind};

/// Characters of WP-CLI's output returned; the rest is cut off.
const MAX_OUTPUT: usize = 20_000;

/// Every site as Stackyard serves it, sites in parked folders included.
fn sites(ctx: &Ctx) -> Result<Vec<Site>, String> {
    Ok(ServiceManager::new(ctx.home)
        .user_sites()
        .map_err(fail)?
        .into_iter()
        .map(|s| s.site)
        .collect())
}

fn find(ctx: &Ctx, name: &str) -> Result<Site, String> {
    sites(ctx)?
        .into_iter()
        .find(|s| s.domain() == name || s.name == name)
        .ok_or_else(|| format!("no site called {name}; list_wordpress_environments lists them"))
}

fn wordpress(ctx: &Ctx, name: &str) -> Result<WpSite, String> {
    settings(ctx)?.require_module("wordpress").map_err(fail)?;
    WpSite::open(&find(ctx, name)?).map_err(fail)
}

pub(super) fn run_cli(ctx: &Ctx, args: &Args) -> Result<Value, String> {
    let wp = wordpress(ctx, required(args, "site")?)?;
    let list: Vec<String> = match args.get("args") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().map(str::to_string))
            .collect::<Option<_>>()
            .ok_or("args must be a list of strings")?,
        _ => return Err("args must be a list of strings".into()),
    };
    if list.is_empty() {
        return Err("args is empty; e.g. [\"plugin\", \"list\"]".into());
    }
    // Commands that wait for typing would hang the call.
    if matches!(list[0].as_str(), "shell" | "server")
        || (list[0] == "db" && list.get(1).is_some_and(|c| c == "cli"))
    {
        return Err(format!(
            "wp {} waits for typing and can't run here",
            list[..list.len().min(2)].join(" ")
        ));
    }
    let (ok, output) =
        cli::run_raw(ctx.home, &wp.root, Load::Everything, &list, false).map_err(fail)?;
    let cut = |s: String| {
        if s.chars().count() > MAX_OUTPUT {
            s.chars().take(MAX_OUTPUT).collect::<String>() + "…"
        } else {
            s
        }
    };
    Ok(json!({
        "site": wp.site.domain(),
        "succeeded": ok,
        "stdout": cut(output.stdout),
        "stderr": cut(output.stderr),
    }))
}

pub(super) fn overview(ctx: &Ctx, args: &Args) -> Result<Value, String> {
    let site = wordpress(ctx, required(args, "site")?)?;
    let domain = site.site.domain();
    let mut answer = json!(wp::overview(ctx.home, &site));
    answer["site"] = json!(domain);
    for (key, kind) in [("plugins", Kind::Plugin), ("themes", Kind::Theme)] {
        answer[key] = match wp::extensions(ctx.home, &site, kind, false) {
            Ok(list) => json!(list),
            Err(e) => json!({ "error": e.to_string() }),
        };
    }
    // Stackyard Pro adds the stagings, snapshots and live backups.
    super::pro::overview_extra(ctx.home, &domain, &mut answer);
    Ok(answer)
}

pub(super) fn read_log(ctx: &Ctx, args: &Args) -> Result<Value, String> {
    let site = wordpress(ctx, required(args, "site")?)?;
    let lines = match args.get("lines") {
        None | Some(Value::Null) => 100,
        Some(v) => v.as_u64().ok_or("lines must be a whole number")?,
    }
    .clamp(1, MAX_LOG_LINES as u64) as usize;
    let tail = wp::read_log(&site, 256 * 1024).map_err(fail)?;
    let all: Vec<&str> = tail.text.lines().collect();
    let shown = &all[all.len().saturating_sub(lines)..];
    let debug = DebugSettings::of(&site.config);
    let note = if !debug.debug || !debug.log {
        Some("WP_DEBUG_LOG is off, so new errors are not written here; set_wordpress_debug turns it on.")
    } else if shown.is_empty() {
        Some("The log is empty: nothing went wrong since it was last cleared.")
    } else {
        None
    };
    Ok(json!({
        "site": site.site.domain(),
        "file": tail.path,
        "size": tail.size,
        "lines": shown,
        "note": note,
    }))
}

pub(super) fn set_debug(ctx: &Ctx, args: &Args) -> Result<Value, String> {
    let site = wordpress(ctx, required(args, "site")?)?;
    let mut debug = DebugSettings::of(&site.config);
    for (key, value) in [
        ("debug", &mut debug.debug),
        ("log", &mut debug.log),
        ("display", &mut debug.display),
        ("scripts", &mut debug.scripts),
        ("queries", &mut debug.queries),
    ] {
        if let Some(on) = flag(args, key)? {
            *value = on;
        }
    }
    wp::set_debug(&site, debug).map_err(fail)?;
    let site = wordpress(ctx, &site.site.domain())?;
    Ok(json!({
        "site": site.site.domain(),
        "debug": DebugSettings::of(&site.config),
        "note": "Only this computer's wp-config.php changed; it is never pushed to a live site.",
    }))
}
