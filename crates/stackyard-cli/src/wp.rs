//! `stackyard wp`: run WP-CLI in a site. Stackyard Pro adds `clone`,
//! `staging`, `push`, `pull` and `snapshots`.

use stackyard_core::settings::Settings;
use stackyard_core::sites::{Site, SiteStore};
use stackyard_core::wordpress::cli::{self, Load};
use stackyard_core::wordpress::WpSite;
use stackyard_core::{paths, Error, Result};

use crate::{current_dir, ensure_database, notify};

/// Subcommands only Stackyard Pro has.
const PRO_COMMANDS: &[&str] = &["clone", "staging", "push", "pull", "snapshots"];

pub fn run(args: Vec<String>) -> Result<()> {
    Settings::load()?.require_module("wordpress")?;
    if let Some(first) = args.first().filter(|a| PRO_COMMANDS.contains(&a.as_str())) {
        let mut full = vec!["wp".to_string()];
        full.extend(args.iter().cloned());
        let host = stackyard_pro::cli::CliHost {
            ensure_database,
            notify,
            current_dir,
        };
        return stackyard_pro::cli::run(&full, host)
            .unwrap_or_else(|| Err(Error::ProNeeded(format!("`stackyard wp {first}`"))));
    }
    wp_cli(args)
}

/// The site named, or the one whose folder this is.
fn site_or_here(name: Option<String>) -> Result<Site> {
    let store = SiteStore::load()?;
    if let Some(name) = name {
        return store
            .list()
            .iter()
            .find(|s| s.domain() == name || s.name == name)
            .cloned()
            .ok_or_else(|| {
                Error::Shell(format!(
                    "no site called {name}; `stackyard sites` lists them"
                ))
            });
    }
    let here = current_dir()?;
    store
        .list()
        .iter()
        .filter(|s| here.starts_with(&s.path))
        .max_by_key(|s| s.path.as_os_str().len())
        .cloned()
        .ok_or_else(|| {
            Error::Shell("this folder is not in a site; name one, e.g. `shop.stack`".into())
        })
}

fn wp_cli(mut args: Vec<String>) -> Result<()> {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        println!("Usage: stackyard wp <WP-CLI command> [--site=shop.stack]\n\nRuns WP-CLI in this folder's site, e.g. `stackyard wp plugin list`.");
        let pro = stackyard_pro::cli::help();
        if !pro.is_empty() {
            println!("\n{pro}");
        }
        return Ok(());
    }
    // --site picks the site; WP-CLI gets everything else.
    let mut site = None;
    let mut i = 0;
    while i < args.len() {
        if let Some(v) = args[i].strip_prefix("--site=") {
            site = Some(v.to_string());
            args.remove(i);
        } else if args[i] == "--site" && i + 1 < args.len() {
            site = Some(args.remove(i + 1));
            args.remove(i);
        } else {
            i += 1;
        }
    }
    let site = site_or_here(site)?;
    let wp = WpSite::open(&site)?;
    let (ok, _) = cli::run_raw(&paths::home(), &wp.root, Load::Everything, &args, true)?;
    if ok {
        Ok(())
    } else {
        Err(Error::WordPress("WP-CLI stopped with an error".into()))
    }
}
