//! One-click AI setup: adds Stackyard's MCP server to the settings file of
//! Claude Desktop, Claude Code, Codex and the ChatGPT desktop app (one
//! file), Cursor, Windsurf, VS Code, Cline, Gemini CLI, GitHub Copilot CLI,
//! opencode, Qwen Code, Kiro, LM Studio and Antigravity, or takes it out
//! again. Every other entry in those files is kept as it was, and the file
//! is copied to `<name>.stackyard-backup` before the first change.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::{Error, Result};

/// The name Stackyard's entry has in each file.
const ENTRY: &str = "stackyard";

/// How an app writes its MCP servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// `{"mcpServers": {"name": {"command": "...", "args": [...]}}}`
    McpServers,
    /// VS Code: `servers`, with `"type": "stdio"`.
    VsCode,
    /// Copilot CLI: `mcpServers` with `"type": "local"` and `"tools": ["*"]`.
    Copilot,
    /// opencode: `mcp`, with `"type": "local"` and the command as a list.
    OpenCode,
    /// Codex and the ChatGPT desktop app: `[mcp_servers.name]` in TOML.
    CodexToml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AiApp {
    pub id: &'static str,
    pub name: &'static str,
    format: Format,
}

const fn app(id: &'static str, name: &'static str, format: Format) -> AiApp {
    AiApp { id, name, format }
}

pub const APPS: &[AiApp] = &[
    app("claude-desktop", "Claude Desktop", Format::McpServers),
    app("claude-code", "Claude Code", Format::McpServers),
    app("codex", "ChatGPT desktop app and Codex", Format::CodexToml),
    app("cursor", "Cursor", Format::McpServers),
    app("windsurf", "Windsurf", Format::McpServers),
    app("vscode", "VS Code (Copilot)", Format::VsCode),
    app("cline", "Cline", Format::McpServers),
    app("gemini", "Gemini CLI", Format::McpServers),
    app("copilot-cli", "GitHub Copilot CLI", Format::Copilot),
    app("opencode", "opencode", Format::OpenCode),
    app("qwen", "Qwen Code", Format::McpServers),
    app("kiro", "Kiro", Format::McpServers),
    app("lmstudio", "LM Studio", Format::McpServers),
    app("antigravity", "Antigravity", Format::McpServers),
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
        "claude-desktop" => claude_desktop(home, config),
        "claude-code" => home.join(".claude.json"),
        "codex" => std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex"))
            .join("config.toml"),
        "cursor" => home.join(".cursor").join("mcp.json"),
        "windsurf" => home
            .join(".codeium")
            .join("windsurf")
            .join("mcp_config.json"),
        "cline" => config
            .join("Code")
            .join("User")
            .join("globalStorage")
            .join("saoudrizwan.claude-dev")
            .join("settings")
            .join("cline_mcp_settings.json"),
        "gemini" => home.join(".gemini").join("settings.json"),
        "copilot-cli" => home.join(".copilot").join("mcp-config.json"),
        "opencode" => home.join(".config").join("opencode").join("opencode.json"),
        "qwen" => home.join(".qwen").join("settings.json"),
        "kiro" => home.join(".kiro").join("settings").join("mcp.json"),
        "lmstudio" => home.join(".lmstudio").join("mcp.json"),
        "antigravity" => home
            .join(".gemini")
            .join("antigravity")
            .join("mcp_config.json"),
        _ => config.join("Code").join("User").join("mcp.json"),
    }
}

/// Claude Desktop's file; the Microsoft Store copy keeps it in its own
/// package folder.
fn claude_desktop(home: &Path, config: &Path) -> PathBuf {
    let usual = config.join("Claude").join("claude_desktop_config.json");
    if usual.parent().is_some_and(Path::is_dir) {
        return usual;
    }
    let packages = home.join("AppData").join("Local").join("Packages");
    let store = std::fs::read_dir(&packages).ok().and_then(|entries| {
        entries.flatten().map(|e| e.path()).find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("Claude_") || n.starts_with("AnthropicPBC.Claude"))
        })
    });
    match store {
        Some(package) => package
            .join("LocalCache")
            .join("Roaming")
            .join("Claude")
            .join("claude_desktop_config.json"),
        None => usual,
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

/// The program Stackyard's entry starts, if the file has the entry.
fn entry_program(app: &AiApp, file: &Path) -> Option<String> {
    if app.format == Format::CodexToml {
        let text = std::fs::read_to_string(file).ok()?;
        let doc: toml::Table = text.parse().ok()?;
        let entry = doc.get("mcp_servers")?.get(ENTRY)?;
        return Some(entry.get("command")?.as_str().unwrap_or("").to_string());
    }
    let entry = read(file).ok()?.get(key(app))?.get(ENTRY)?.clone();
    let command = match app.format {
        Format::OpenCode => entry.get("command")?.get(0).cloned(),
        _ => entry.get("command").cloned(),
    };
    Some(
        command
            .and_then(|c| c.as_str().map(str::to_string))
            .unwrap_or_default(),
    )
}

fn status_at(app: &AiApp, file: &Path, program: &Path) -> AiAppStatus {
    let found = file.is_file() || file.parent().is_some_and(Path::is_dir);
    let entry = entry_program(app, file);
    AiAppStatus {
        id: app.id,
        name: app.name,
        file: file.to_owned(),
        found,
        added: entry.is_some(),
        outdated: entry.is_some_and(|e| e != program.display().to_string()),
    }
}

pub fn add(id: &str, program: &Path) -> Result<AiAppStatus> {
    let app = find(id)?;
    let dirs = user_dirs()?;
    let path = file(app, &dirs.home, &dirs.config);
    change(app, &path, Some(program))?;
    Ok(status_at(app, &path, program))
}

/// Adds Stackyard to every app found on this computer; returns them all.
pub fn add_to_all_found(program: &Path) -> Result<Vec<AiAppStatus>> {
    let mut problems = Vec::new();
    for status in status(program)? {
        if status.found && (!status.added || status.outdated) {
            if let Err(e) = add(status.id, program) {
                problems.push(format!("{}: {e}", status.name));
            }
        }
    }
    if !problems.is_empty() {
        return Err(Error::Mcp(problems.join("; ")));
    }
    status(program)
}

pub fn remove(id: &str, program: &Path) -> Result<AiAppStatus> {
    let app = find(id)?;
    let dirs = user_dirs()?;
    let path = file(app, &dirs.home, &dirs.config);
    change(app, &path, None)?;
    Ok(status_at(app, &path, program))
}

fn key(app: &AiApp) -> &'static str {
    match app.format {
        Format::VsCode => "servers",
        Format::OpenCode => "mcp",
        _ => "mcpServers",
    }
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

/// Stackyard's entry in the app's own format.
fn entry(app: &AiApp, program: &Path) -> Value {
    let command = program.display().to_string();
    match app.format {
        Format::VsCode => json!({ "type": "stdio", "command": command, "args": ["mcp"] }),
        Format::Copilot => {
            json!({ "type": "local", "command": command, "args": ["mcp"], "tools": ["*"] })
        }
        Format::OpenCode => {
            json!({ "type": "local", "command": [command, "mcp"], "enabled": true })
        }
        _ => json!({ "command": command, "args": ["mcp"] }),
    }
}

/// Adds (with `program`) or removes Stackyard's entry, keeping the rest.
fn change(app: &AiApp, path: &Path, program: Option<&Path>) -> Result<()> {
    let text = match app.format {
        Format::CodexToml => match change_toml(path, program)? {
            Some(text) => text,
            None => return Ok(()),
        },
        _ => match change_json(app, path, program)? {
            Some(text) => text,
            None => return Ok(()),
        },
    };
    let io = |source| Error::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    if path.is_file() {
        let mut name = path.as_os_str().to_owned();
        name.push(".stackyard-backup");
        let backup = PathBuf::from(name);
        if !backup.exists() {
            std::fs::copy(path, &backup).map_err(io)?;
        }
    }
    std::fs::write(path, text).map_err(io)
}

/// The JSON file's new text, or None when nothing changes.
fn change_json(app: &AiApp, path: &Path, program: Option<&Path>) -> Result<Option<String>> {
    let mut root = read(path)?;
    let Some(object) = root.as_object_mut() else {
        return Err(Error::Mcp(format!(
            "{} doesn't hold a JSON object",
            path.display()
        )));
    };
    let servers = object
        .entry(key(app))
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers) = servers.as_object_mut() else {
        return Err(Error::Mcp(format!(
            "{} in {} is not a list of servers",
            key(app),
            path.display()
        )));
    };
    match program {
        Some(program) => {
            servers.insert(ENTRY.into(), entry(app, program));
        }
        None => {
            if servers.remove(ENTRY).is_none() {
                return Ok(None);
            }
        }
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| Error::Mcp(e.to_string()))?;
    Ok(Some(text + "\n"))
}

/// Codex's config.toml with the entry added or taken out; comments and
/// the order of everything else stay as they were.
fn change_toml(path: &Path, program: Option<&Path>) -> Result<Option<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Io {
                path: path.to_owned(),
                source,
            })
        }
    };
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| {
        Error::Mcp(format!(
            "{} is not valid TOML ({e}); add Stackyard by hand",
            path.display()
        ))
    })?;
    match program {
        Some(program) => {
            if !doc.contains_key("mcp_servers") {
                let mut servers = toml_edit::Table::new();
                servers.set_implicit(true);
                doc.insert("mcp_servers", toml_edit::Item::Table(servers));
            }
            let servers = doc["mcp_servers"].as_table_mut().ok_or_else(|| {
                Error::Mcp(format!("mcp_servers in {} is not a table", path.display()))
            })?;
            let mut entry = toml_edit::Table::new();
            entry["command"] = toml_edit::value(program.display().to_string());
            let mut args = toml_edit::Array::new();
            args.push("mcp");
            entry["args"] = toml_edit::value(args);
            // Starting the app the first time can take a moment.
            entry["startup_timeout_sec"] = toml_edit::value(30);
            entry["tool_timeout_sec"] = toml_edit::value(3600);
            servers.insert(ENTRY, toml_edit::Item::Table(entry));
        }
        None => {
            let removed = doc
                .get_mut("mcp_servers")
                .and_then(|s| s.as_table_mut())
                .and_then(|s| s.remove(ENTRY));
            if removed.is_none() {
                return Ok(None);
            }
        }
    }
    Ok(Some(doc.to_string()))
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
        assert!(dir
            .join("Claude")
            .join("claude_desktop_config.json.stackyard-backup")
            .is_file());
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

    #[test]
    fn codex_gets_a_toml_table_and_keeps_comments() {
        let dir = crate::testutil::tempdir();
        let path = dir.join("config.toml");
        std::fs::write(
            &path,
            "# mine\nmodel = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n",
        )
        .unwrap();
        let app = find("codex").unwrap();
        let program = Path::new("C:/Stackyard/stackyard.exe");
        change(app, &path, Some(program)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# mine"));
        let doc: toml::Table = text.parse().unwrap();
        assert_eq!(
            doc["mcp_servers"]["stackyard"]["command"].as_str(),
            Some("C:/Stackyard/stackyard.exe")
        );
        assert_eq!(
            doc["mcp_servers"]["stackyard"]["args"][0].as_str(),
            Some("mcp")
        );
        assert_eq!(doc["mcp_servers"]["other"]["command"].as_str(), Some("x"));
        let s = status_at(app, &path, program);
        assert!(s.added && !s.outdated);
        assert!(status_at(app, &path, Path::new("D:/other.exe")).outdated);

        change(app, &path, None).unwrap();
        let doc: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        assert!(doc["mcp_servers"].get("stackyard").is_none());
        assert_eq!(doc["model"].as_str(), Some("gpt-5"));

        // A new file gets just the table.
        let fresh = dir.join("new").join("config.toml");
        change(app, &fresh, Some(program)).unwrap();
        assert!(std::fs::read_to_string(&fresh)
            .unwrap()
            .contains("[mcp_servers.stackyard]"));
    }

    #[test]
    fn copilot_and_opencode_get_their_own_shapes() {
        let dir = crate::testutil::tempdir();
        let program = Path::new("stackyard");
        let copilot = dir.join("mcp-config.json");
        change(find("copilot-cli").unwrap(), &copilot, Some(program)).unwrap();
        let v = read(&copilot).unwrap();
        assert_eq!(v["mcpServers"]["stackyard"]["type"], "local");
        assert_eq!(v["mcpServers"]["stackyard"]["tools"][0], "*");

        let opencode = dir.join("opencode.json");
        std::fs::write(
            &opencode,
            r#"{"$schema":"https://opencode.ai/config.json","theme":"x"}"#,
        )
        .unwrap();
        let app = find("opencode").unwrap();
        change(app, &opencode, Some(program)).unwrap();
        let v = read(&opencode).unwrap();
        assert_eq!(
            v["mcp"]["stackyard"]["command"],
            json!(["stackyard", "mcp"])
        );
        assert_eq!(v["theme"], "x");
        assert!(status_at(app, &opencode, program).added);
        assert!(!status_at(app, &opencode, program).outdated);
    }
}
