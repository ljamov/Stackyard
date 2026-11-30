//! The place Stackyard Pro plugs into.
//!
//! This public copy is empty: built from source, Stackyard has every free
//! feature and no Pro ones. The official installer swaps this crate for the
//! real one, which keeps the same public items, and unlocks it with a
//! licence key (see `stackyard_core::licence`).

/// Whether this build carries the Pro features (locked or not).
pub const INCLUDED: bool = false;

/// Pro's part of the desktop app.
#[cfg(feature = "app")]
pub mod app {
    /// Commands the window calls; every Pro command name starts with `pro_`.
    /// Returns false for a command it doesn't know.
    pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
        |_invoke| false
    }

    /// Runs once when the app starts (state, background work).
    pub fn setup(_app: &mut tauri::App) {}
}

/// Pro's part of the `stackyard` command.
pub mod cli {
    /// Runs a Pro subcommand, or returns None when `args` isn't one.
    pub fn run(_args: &[String]) -> Option<i32> {
        None
    }

    /// Lines for `stackyard help`.
    pub fn help() -> &'static str {
        ""
    }
}

/// Pro's tools for AI assistants over MCP.
pub mod mcp {
    /// Adds Pro's tools to the MCP server.
    pub fn register() {}
}
