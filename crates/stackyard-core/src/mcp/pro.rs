//! Where Stackyard Pro adds its MCP tools (the WordPress staging tools).
//! The tools are only listed with the Pro module and an active licence.

use std::path::Path;
use std::sync::OnceLock;

use serde_json::Value;

pub use super::tools::{
    database_client, fail, flag, required, settings, sites_changed, text, Args, Ctx,
};

/// The tools Stackyard Pro answers.
pub const PRO_TOOLS: &[&str] = &[
    "list_wordpress_environments",
    "create_wordpress_staging",
    "merge_wordpress_staging",
    "destroy_wordpress_staging",
];

pub trait ProTools: Send + Sync {
    /// Answers one of [`PRO_TOOLS`].
    fn call(&self, ctx: &Ctx, tool: &str, args: &Args) -> Result<Value, String>;
    /// Adds Pro's parts (stagings, snapshots, live backups) to `wordpress_overview`.
    fn overview_extra(&self, _home: &Path, _domain: &str, _answer: &mut Value) {}
}

static PRO: OnceLock<Box<dyn ProTools>> = OnceLock::new();

/// Called once by Stackyard Pro when the app or `stackyard mcp` starts.
pub fn register(tools: Box<dyn ProTools>) {
    let _ = PRO.set(tools);
}

/// Whether the Pro module registered its tools.
pub(super) fn registered() -> bool {
    PRO.get().is_some()
}

pub(super) fn call(ctx: &Ctx, tool: &str, args: &Args) -> Result<Value, String> {
    match PRO.get() {
        Some(pro) => pro.call(ctx, tool, args),
        None => Err(format!(
            "{tool} is part of Stackyard Pro, which this build of Stackyard doesn't include"
        )),
    }
}

pub(super) fn overview_extra(home: &Path, domain: &str, answer: &mut Value) {
    if let Some(pro) = PRO.get() {
        pro.overview_extra(home, domain, answer);
    }
}
