//! One-click AI setup on the MCP server screen: adds Stackyard to Claude,
//! ChatGPT and Codex, Cursor, VS Code and other AI apps, or takes it out.

use std::path::PathBuf;

use stackyard_core::mcp::{self, clients};
use stackyard_core::paths;

use crate::{cli_program, err, CmdResult};

/// The program AI apps start, as the setup snippets show it.
fn program() -> CmdResult<PathBuf> {
    let cli =
        cli_program().ok_or("the stackyard command-line program was not found next to the app")?;
    Ok(mcp::client_setup(&paths::home(), &cli).program)
}

#[tauri::command(async)]
pub fn ai_apps() -> CmdResult<Vec<clients::AiAppStatus>> {
    let program = program().unwrap_or_else(|_| PathBuf::from("stackyard"));
    clients::status(&program).map_err(err)
}

#[tauri::command(async)]
pub fn add_to_ai_app(id: String) -> CmdResult<clients::AiAppStatus> {
    clients::add(&id, &program()?).map_err(err)
}

#[tauri::command(async)]
pub fn remove_from_ai_app(id: String) -> CmdResult<clients::AiAppStatus> {
    let program = program().unwrap_or_else(|_| PathBuf::from("stackyard"));
    clients::remove(&id, &program).map_err(err)
}

/// Adds Stackyard to every AI app found on this computer.
#[tauri::command(async)]
pub fn add_to_all_ai_apps() -> CmdResult<Vec<clients::AiAppStatus>> {
    clients::add_to_all_found(&program()?).map_err(err)
}
