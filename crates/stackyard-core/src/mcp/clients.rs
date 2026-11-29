//! One-click AI setup: adds Stackyard's MCP server to the settings file of
//! Claude Desktop, Claude Code, Cursor, Windsurf and VS Code, or takes it
//! out again. Every other entry in those files is kept as it was, and the
//! file is copied to `<name>.stackyard-backup` before the first change.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::{Error, Result};

/// The name Stackyard's entry has in each file.
const ENTRY: &str = "stackyard";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiApp {
    pub id: &'static str,
    pub name: &'static str,
    /// The key that holds servers: `mcpServers`, or `servers` (VS Code).
    key: &'static str,
}

pub const APPS: &[AiApp] = &[
    AiApp {
        id: "claude-desktop",
        name: "Claude Desktop",
        key: "mcpServers",
    },
    AiApp {
        id: "claude-code",
        name: "Claude Code",
        key: "mcpServers",
    },
    AiApp {
        id: "cursor",
        name: "Cursor",
        key: "mcpServers",
    },
    AiApp {
        id: "windsurf",
        name: "Windsurf",
        key: "mcpServers",
    },
    AiApp {
        id: "vscode",
        name: "VS Code",
        key: "servers",
    },
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiAppStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub file: PathBuf,
    /// The app seems to be on this computer (its settings folder exists).
    pub found: bool,
    /// Stackyard is in its MCP settings.
    pub added: bool,
    /// The entry points at a Stackyard program that is not this one.
    pub outdated: bool,
}

/// Where each app keeps its MCP servers, for this user.
fn file(app: &AiApp, home: &Path, config: &Path) -> PathBuf {
    match app.id {
        "claude-desktop" => config.join("Claude").join("claude_desktop_config.json"),
        "claude-code" => home.join(".claude.json"),
        "cursor" => home.join(".cursor").join("mcp.json"),
        "windsurf" => home
            .join(".codeium")
            .join("windsurf")
            .join("mcp_config.json"),
        _ => config.join("Code").join("User").join("mcp.json"),
    }
}

struct Dirs {
    home: PathBuf,
    config: PathBuf,
}

fn user_dirs() -> Result<Dirs> {
    let missing = || Error::Mcp("could not find your home folder".into());
    Ok(Dirs {
        home: dirs::home_dir().ok_or_else(missing)?,
        config: dirs::config_dir().ok_or_else(missing)?,
    })
}

fn find(id: &str) -> Result<&'static AiApp> {
    APPS.iter()
        .find(|a| a.id == id)
        .ok_or_else(|| Error::Mcp(format!("{id} is not an AI app Stackyard knows")))
}

pub fn status(program: &Path) -> Result<Vec<AiAppStatus>> {
    let dirs = user_dirs()?;
    Ok(APPS
        .iter()
        .map(|app| status_at(app, &file(app, &dirs.home, &dirs.config), program))
        .collect())
}

fn status_at(app: &AiApp, file: &Path, program: &Path) -> AiAppStatus {
    let found = file.is_file() || file.parent().is_some_and(Path::is_dir);
    let entry = read(file)
        .ok()
        .and_then(|v| v.get(app.key)?.get(ENTRY).cloned());
    let outdated = entry.as_ref().is_some_and(|e| {
        e.get("command").and_then(Value::as_str) != Some(&program.display().to_string())
    });
    AiAppStatus {
        id: app.id,
        name: app.name,
        file: file.to_owned(),
        found,
        added: entry.is_some(),
        outdated,
    }
}

pub fn add(id: &str, program: &Path) -> Result<AiAppStatus> {
    let app = find(id)?;
    let dirs = user_dirs()?;
    let path = file(app, &dirs.home, &dirs.config);
    change(app, &path, Some(program))?;
    Ok(status_at(app, &path, program))
}

pub fn remove(id: &str, program: &Path) -> Result<AiAppStatus> {
    let app = find(id)?;
    let dirs = user_dirs()?;
    let path = file(app, &dirs.home, &dirs.config);
    change(app, &path, None)?;
    Ok(status_at(app, &path, program))
}

fn read(path: &Path) -> Result<Value> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => serde_json::from_str(&text).map_err(|e| {
            Error::Mcp(format!(
                "{} is not plain JSON ({e}); add Stackyard by hand with the lines shown below",
                path.display()
            ))
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(source) => Err(Error::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Adds (with `program`) or removes Stackyard's entry, keeping the rest.
fn change(app: &AiApp, path: &Path, program: Option<&Path>) -> Result<()> {
    let mut root = read(path)?;
    let Some(object) = root.as_object_mut() else {
        return Err(Error::Mcp(format!(
            "{} doesn't hold a JSON object",
            path.display()
        )));
    };
    let servers = object
        .entry(app.key)
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers) = servers.as_object_mut() else {
        return Err(Error::Mcp(format!(
            "{} in {} is not a list of servers",
            app.key,
            path.display()
        )));
    };
    match program {
        Some(program) => {
            let mut entry = json!({ "command": program.display().to_string(), "args": ["mcp"] });
            if app.id == "vscode" {
                entry["type"] = json!("stdio");
            }
            servers.insert(ENTRY.into(), entry);
        }
        None => {
            if servers.remove(ENTRY).is_none() {
                return Ok(());
            }
        }
    }
    let io = |source| Error::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    if path.is_file() {
        let backup = path.with_extension("json.stackyard-backup");
        if !backup.exists() {
            std::fs::copy(path, &backup).map_err(io)?;
        }
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| Error::Mcp(e.to_string()))?;
    std::fs::write(path, text + "\n").map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removes_keeping_other_entries() {
        let dir = crate::testutil::tempdir();
        let path = dir.join("Claude").join("claude_desktop_config.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#,
        )
        .unwrap();
        let app = find("claude-desktop").unwrap();
        let program = Path::new("C:/Stackyard/bin/stackyard.exe");
        change(app, &path, Some(program)).unwrap();
        let s = status_at(app, &path, program);
        assert!(s.found && s.added && !s.outdated);
        let v = read(&path).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["stackyard"]["args"][0], "mcp");
        assert!(path.with_extension("json.stackyard-backup").is_file());
        assert!(status_at(app, &path, Path::new("D:/elsewhere.exe")).outdated);

        change(app, &path, None).unwrap();
        let v = read(&path).unwrap();
        assert!(v["mcpServers"].get("stackyard").is_none());
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
    }

    #[test]
    fn vscode_uses_servers_with_a_type_and_bad_json_is_left_alone() {
        let dir = crate::testutil::tempdir();
        let path = dir.join("mcp.json");
        let app = find("vscode").unwrap();
        change(app, &path, Some(Path::new("stackyard"))).unwrap();
        let v = read(&path).unwrap();
        assert_eq!(v["servers"]["stackyard"]["type"], "stdio");

        std::fs::write(&path, "{ // a comment\n }").unwrap();
        assert!(change(app, &path, Some(Path::new("stackyard"))).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{ // a comment\n }"
        );
        assert!(find("notepad").is_err());
    }
}
