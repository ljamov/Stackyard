//! A site's cache in Redis, switched on and off with one click.
//!
//! - WordPress: the Redis Object Cache plugin from wordpress.org, with its
//!   settings in `wp-config.php` and its `object-cache.php` drop-in. The
//!   plugin carries Predis, a Redis client written in PHP, so PHP needs no
//!   extra extension.
//! - Laravel: `.env` set to keep the cache in Redis (`CACHE_STORE`, or
//!   `CACHE_DRIVER` before Laravel 11), through Predis unless PHP has the
//!   `redis` extension; Predis is added with Composer when the project
//!   doesn't have it yet. The value the cache had before is kept in a
//!   comment line, so switching off puts it back.
//! - Anything else: the lines to copy into the project's own settings.
//!
//! Every site gets a key prefix of its own, so sites sharing the one Redis
//! never read each other's entries.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::shell::{self, Context, Tool};
use crate::sites::Site;
use crate::wordpress::{self, config, Kind, Load, WpSite};
use crate::{Error, Result};

/// The plugin's slug on wordpress.org.
const WP_PLUGIN: &str = "redis-cache";
/// Where `.env` keeps what the cache was before Stackyard switched it.
const BEFORE: &str = "# stackyard-cache-before=";
const HOST: &str = "127.0.0.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheKind {
    WordPress,
    Laravel,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CacheStatus {
    pub kind: CacheKind,
    /// The site keeps its cache in Redis now.
    pub on: bool,
    /// What the site uses for its key prefix.
    pub prefix: String,
    /// Settings to copy into the project, for sites Stackyard can't switch.
    pub lines: Vec<String>,
}

fn fail(message: impl Into<String>) -> Error {
    Error::Project(message.into())
}

/// `shop_stack:` for `shop.stack`.
pub fn prefix(site: &Site) -> String {
    let mut p: String = site
        .domain()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    p.push(':');
    p
}

pub fn kind(site: &Site) -> CacheKind {
    if wordpress::root_of(&site.path).is_some() {
        CacheKind::WordPress
    } else if site.path.join("artisan").is_file() {
        CacheKind::Laravel
    } else {
        CacheKind::Other
    }
}

pub fn status(site: &Site, port: u16) -> CacheStatus {
    let kind = kind(site);
    let prefix = prefix(site);
    let on = match kind {
        CacheKind::WordPress => WpSite::open(site).is_ok_and(|wp| wp_on(&wp)),
        CacheKind::Laravel => read_env(&site.path)
            .map(|text| env_on(&text))
            .unwrap_or(false),
        CacheKind::Other => false,
    };
    CacheStatus {
        kind,
        on,
        lines: copy_lines(port, &prefix),
        prefix,
    }
}

/// What any app needs to reach Redis, as `.env` lines.
fn copy_lines(port: u16, prefix: &str) -> Vec<String> {
    vec![
        format!("REDIS_URL=redis://{HOST}:{port}"),
        format!("REDIS_HOST={HOST}"),
        format!("REDIS_PORT={port}"),
        format!("REDIS_PREFIX={prefix}"),
    ]
}

/// Switches the site's cache to Redis on `port`, or back.
pub fn set(home: &Path, site: &Site, port: u16, on: bool) -> Result<CacheStatus> {
    match kind(site) {
        CacheKind::WordPress => {
            let wp = WpSite::open(site)?;
            if on {
                wp_on_now(home, &wp, port, &prefix(site))?;
            } else {
                wp_off_now(home, &wp)?;
            }
        }
        CacheKind::Laravel => {
            if on {
                laravel_on(home, site, port)?;
            } else {
                laravel_off(&site.path)?;
            }
        }
        CacheKind::Other => {
            return Err(fail(
                "Stackyard can switch the cache for WordPress and Laravel sites; for this site, copy the Redis lines into its settings",
            ))
        }
    }
    Ok(status(site, port))
}

// ---------------------------------------------------------------------------
// WordPress

fn wp_on(wp: &WpSite) -> bool {
    wp.wp_content().join("object-cache.php").is_file() && wp.config.get("WP_REDIS_PORT").is_some()
}

fn wp_on_now(home: &Path, wp: &WpSite, port: u16, prefix: &str) -> Result<()> {
    let text = std::fs::read_to_string(&wp.config_file).map_err(|source| Error::Io {
        path: wp.config_file.clone(),
        source,
    })?;
    let text = wp_config_on(&text, port, prefix);
    wp.write_config(&text)?;
    if wp.plugin_version(WP_PLUGIN).is_none() {
        wordpress::install_extension(home, wp, Kind::Plugin, WP_PLUGIN, true)?;
    } else {
        wordpress::change_extension(
            home,
            wp,
            Kind::Plugin,
            WP_PLUGIN,
            wordpress::ExtensionAction::Activate,
        )?;
    }
    // Opened again so the plugin reads the new settings.
    let wp = WpSite::open(&wp.site)?;
    wp.wp(home, Load::Everything, &["redis", "enable", "--force"])?;
    Ok(())
}

fn wp_off_now(home: &Path, wp: &WpSite) -> Result<()> {
    if wp.plugin_version(WP_PLUGIN).is_some() {
        // The drop-in goes first; WP-CLI can't remove it once the plugin is off.
        let _ = wp.wp(home, Load::Everything, &["redis", "disable"]);
        let _ = wordpress::change_extension(
            home,
            wp,
            Kind::Plugin,
            WP_PLUGIN,
            wordpress::ExtensionAction::Deactivate,
        );
    }
    let drop_in = wp.wp_content().join("object-cache.php");
    if drop_in.is_file() && is_plugin_drop_in(&drop_in) {
        let _ = std::fs::remove_file(&drop_in);
    }
    let text = std::fs::read_to_string(&wp.config_file).map_err(|source| Error::Io {
        path: wp.config_file.clone(),
        source,
    })?;
    wp.write_config(&wp_config_off(&text))
}

/// Only the plugin's own drop-in is removed by hand, never another cache's.
fn is_plugin_drop_in(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|t| t.contains("Redis Object Cache Drop-In"))
        .unwrap_or(false)
}

const WP_DEFINES: [&str; 4] = [
    "WP_REDIS_HOST",
    "WP_REDIS_PORT",
    "WP_REDIS_PREFIX",
    "WP_REDIS_CLIENT",
];

fn wp_config_on(text: &str, port: u16, prefix: &str) -> String {
    let mut text = config::set_define(text, "WP_REDIS_HOST", &config::quote(HOST));
    text = config::set_define(&text, "WP_REDIS_PORT", &port.to_string());
    text = config::set_define(&text, "WP_REDIS_PREFIX", &config::quote(prefix));
    config::set_define(&text, "WP_REDIS_CLIENT", &config::quote("predis"))
}

fn wp_config_off(text: &str) -> String {
    WP_DEFINES
        .iter()
        .fold(text.to_string(), |t, name| config::remove_define(&t, name))
}

// ---------------------------------------------------------------------------
// Laravel

fn env_file(project: &Path) -> PathBuf {
    project.join(".env")
}

fn read_env(project: &Path) -> Result<String> {
    let path = env_file(project);
    std::fs::read_to_string(&path).map_err(|source| Error::Io { path, source })
}

fn write_env(project: &Path, text: &str) -> Result<()> {
    let path = env_file(project);
    std::fs::write(&path, text).map_err(|source| Error::Io { path, source })
}

/// The value of `key` in `.env` text, without quotes.
fn env_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(key)?;
        let value = rest.trim_start().strip_prefix('=')?;
        Some(value.trim().trim_matches(['"', '\'']))
    })
}

/// `CACHE_DRIVER` in projects made before Laravel 11, else `CACHE_STORE`.
fn cache_key(text: &str) -> &'static str {
    if env_value(text, "CACHE_STORE").is_none() && env_value(text, "CACHE_DRIVER").is_some() {
        "CACHE_DRIVER"
    } else {
        "CACHE_STORE"
    }
}

fn env_on(text: &str) -> bool {
    env_value(text, cache_key(text)) == Some("redis")
}

/// Sets `key=value`, where it is or at the end.
fn set_env(text: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = text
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
        out.push(format!("{key}={value}"));
    }
    let mut joined = out.join("\n");
    joined.push('\n');
    joined
}

fn remove_line(text: &str, starts: &str) -> String {
    let mut out: String = text
        .lines()
        .filter(|l| !l.starts_with(starts))
        .collect::<Vec<_>>()
        .join("\n");
    out.push('\n');
    out
}

fn env_cache_on(text: &str, port: u16, predis: bool) -> String {
    let key = cache_key(text);
    let mut text = text.to_string();
    if !env_on(&text) && !text.contains(BEFORE) {
        let before = env_value(&text, key).unwrap_or("file").to_string();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("{BEFORE}{before}\n"));
    }
    text = set_env(&text, key, "redis");
    text = set_env(&text, "REDIS_HOST", HOST);
    text = set_env(&text, "REDIS_PORT", &port.to_string());
    if predis {
        text = set_env(&text, "REDIS_CLIENT", "predis");
    }
    text
}

fn env_cache_off(text: &str) -> String {
    let key = cache_key(text);
    let before = text
        .lines()
        .find_map(|l| l.strip_prefix(BEFORE))
        .map(|v| v.trim().to_string())
        .unwrap_or_else(|| "file".into());
    let text = set_env(text, key, &before);
    remove_line(&text, BEFORE)
}

/// Whether PHP for this project has the `redis` extension.
fn php_has_redis(home: &Path, project: &Path) -> bool {
    run(home, Tool::Php, project, &["-m"])
        .is_ok_and(|out| out.lines().any(|l| l.trim().eq_ignore_ascii_case("redis")))
}

fn has_predis(project: &Path) -> bool {
    project.join("vendor/predis/predis").is_dir()
}

fn laravel_on(home: &Path, site: &Site, port: u16) -> Result<()> {
    let project = &site.path;
    let text = read_env(project)
        .map_err(|_| fail("the project has no .env file yet; copy .env.example to .env first"))?;
    let predis = !php_has_redis(home, project);
    if predis && !has_predis(project) {
        if !shell::composer_phar(home).is_file() {
            shell::install_composer(home, &mut |_| {})?;
        }
        run(
            home,
            Tool::Composer,
            project,
            &[
                "require",
                "predis/predis",
                "--no-interaction",
                "--no-progress",
            ],
        )
        .map_err(|e| fail(format!("could not add Predis with Composer: {e}")))?;
    }
    write_env(project, &env_cache_on(&text, port, predis))
}

fn laravel_off(project: &Path) -> Result<()> {
    let text = read_env(project)?;
    write_env(project, &env_cache_off(&text))
}

/// Runs a tool in the project's own versions and returns what it printed.
fn run(home: &Path, tool: Tool, dir: &Path, args: &[&str]) -> Result<String> {
    let context = Context::load(home)?;
    let launch = context.launch(tool, dir, args.iter().map(OsString::from).collect())?;
    let mut command = Command::new(&launch.program);
    command
        .args(&launch.args)
        .current_dir(dir)
        .env("PATH", launch.path_var())
        .envs(launch.env.iter().map(|(k, v)| (k, v)))
        .env("COMPOSER_NO_INTERACTION", "1")
        .stdin(Stdio::null());
    crate::platform::hide_console(&mut command);
    let output = command.output().map_err(|source| Error::Spawn {
        program: tool.name().into(),
        source,
    })?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(text);
    }
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let last: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = last[last.len().saturating_sub(4)..].join(" / ");
    Err(fail(tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laravel_env_switches_and_restores() {
        let text = "APP_NAME=Shop\nCACHE_STORE=database\nREDIS_HOST=127.0.0.1\n";
        let on = env_cache_on(text, 6380, true);
        assert!(env_on(&on));
        assert!(on.contains("CACHE_STORE=redis\n"));
        assert!(on.contains("REDIS_PORT=6380\n"));
        assert!(on.contains("REDIS_CLIENT=predis\n"));
        assert!(on.contains("# stackyard-cache-before=database\n"), "{on}");
        assert_eq!(on.matches("REDIS_HOST=").count(), 1);
        // Switching on again keeps the first value it had.
        let again = env_cache_on(&on, 6380, true);
        assert_eq!(again.matches("stackyard-cache-before").count(), 1);
        let off = env_cache_off(&again);
        assert!(!env_on(&off));
        assert!(off.contains("CACHE_STORE=database\n"));
        assert!(!off.contains("stackyard-cache-before"));
    }

    #[test]
    fn old_laravel_uses_cache_driver() {
        let text = "CACHE_DRIVER=\"file\"\n";
        let on = env_cache_on(text, 6379, false);
        assert!(on.contains("CACHE_DRIVER=redis\n"));
        assert!(!on.contains("CACHE_STORE"));
        assert!(!on.contains("REDIS_CLIENT"));
        assert!(env_cache_off(&on).contains("CACHE_DRIVER=file\n"));
    }

    #[test]
    fn wordpress_config_gets_and_loses_settings() {
        let text = "<?php\ndefine( 'DB_NAME', 'shop' );\n/* That's all, stop editing! Happy publishing. */\nrequire_once ABSPATH . 'wp-settings.php';\n";
        let on = wp_config_on(text, 6379, "shop_stack:");
        let read = config::WpConfig::read(&on);
        assert_eq!(read.get("WP_REDIS_PORT"), Some("6379"));
        assert_eq!(read.get("WP_REDIS_PREFIX"), Some("shop_stack:"));
        let off = wp_config_off(&on);
        assert!(!off.contains("WP_REDIS"));
        assert!(off.contains("DB_NAME"));
    }

    #[test]
    fn prefixes_differ_per_site() {
        let site = |name: &str| Site {
            name: name.into(),
            tld: ".stack".into(),
            path: PathBuf::from("/x"),
            runtime: crate::sites::SiteRuntime::Static,
            https: true,
            dev_server: false,
            settings: Default::default(),
        };
        assert_eq!(prefix(&site("shop")), "shop_stack:");
        assert_ne!(prefix(&site("shop")), prefix(&site("redesign.shop")));
    }
}
