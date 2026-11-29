//! Approval for risky actions: before an AI tool (or a script running the
//! `stackyard` command without a terminal) changes data in a database,
//! merges or deletes a staging copy, runs WP-CLI or tests, the Stackyard
//! app shows a card and the user allows or refuses it. An agent can't
//! approve itself: the answer only comes from the app's window.

use std::path::Path;

use crate::control::{self, Owner, Request, Response};
use crate::settings::Settings;

use super::tools::ToolInfo;

/// Tools that wait for the user's approval while asking first is on.
pub fn needs_approval(tool: &ToolInfo) -> bool {
    tool.destructive
        || matches!(
            tool.name,
            "merge_wordpress_staging" | "destroy_wordpress_staging" | "run_wp_cli" | "run_tests"
        )
}

/// Whether risky actions wait for approval; on unless the user turned it off.
pub fn asks_first(settings: &Settings) -> bool {
    settings.mcp.ask_first.unwrap_or(true)
}

/// Asks the running app; `Err` says why it may not go ahead.
pub fn ask(
    home: &Path,
    tool: &str,
    title: &str,
    summary: &str,
    client: &str,
) -> Result<(), String> {
    let Some(app) = control::find(home).filter(|c| c.owner == Owner::App) else {
        return Err(format!(
            "{title} needs the user's approval in the Stackyard app, which is not open. Ask the user to open Stackyard and try again."
        ));
    };
    match app.send(Request::Approve {
        tool: tool.into(),
        title: title.into(),
        summary: summary.into(),
        client: client.into(),
    }) {
        Ok(Response::Done) => Ok(()),
        Ok(_) => Err("the Stackyard app gave an unexpected answer".into()),
        Err(e) => Err(format!("Not allowed: {e}")),
    }
}
