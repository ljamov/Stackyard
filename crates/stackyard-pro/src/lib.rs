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
    /// What Pro needs from the app around it.
    pub struct Host {
        /// Starts MySQL or MariaDB unless one is running.
        pub ensure_database: fn(&stackyard_core::engine::Engine) -> Result<(), String>,
        /// Starts the web server unless it is running.
        pub ensure_web: fn(&stackyard_core::engine::Engine) -> Result<(), String>,
        /// Every list of sites in the window reloads and the web server follows.
        pub sites_changed: fn(&tauri::AppHandle),
        /// Opens a file or address with the system's own program.
        pub open_with_system: fn(&std::ffi::OsStr) -> Result<(), String>,
        /// Forgets the Servers & Git tab's open session to a connection.
        pub close_remote_session: fn(&tauri::AppHandle, &str),
        pub log_info: fn(&str),
        pub log_error: fn(&str),
    }

    /// Commands the window calls; every Pro command name starts with `pro_`.
    /// Returns false for a command it doesn't know.
    pub fn handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
        |_invoke| false
    }

    /// Runs once when the app starts (state, background work).
    pub fn setup(_app: &mut tauri::App, _host: Host) {}

    /// The app is quitting or installing an update.
    pub fn set_quitting(_quitting: bool) {}
}

/// Pro's part of the `stackyard` command.
pub mod cli {
    use std::path::PathBuf;

    /// What Pro needs from the `stackyard` command around it.
    pub struct CliHost {
        /// Starts MySQL or MariaDB through the running Stackyard.
        pub ensure_database: fn(&str) -> stackyard_core::Result<()>,
        /// Tells the running Stackyard that something changed.
        pub notify: fn(stackyard_core::control::Request),
        pub current_dir: fn() -> stackyard_core::Result<PathBuf>,
    }

    /// Runs a Pro subcommand (`args` after the program name, e.g.
    /// `["wp", "clone", "shop"]`), or returns None when it isn't one.
    pub fn run(_args: &[String], _host: CliHost) -> Option<stackyard_core::Result<()>> {
        None
    }

    /// Lines for `stackyard wp --help`.
    pub fn help() -> &'static str {
        ""
    }
}

/// Pro's tools for AI assistants over MCP.
pub mod mcp {
    /// Adds Pro's tools to the MCP server.
    pub fn register() {}
}
