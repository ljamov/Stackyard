//! The app's own actions, for AI tools (the MCP server's find_app_actions,
//! get_app_info and run_app_action) and for `stackyard app`: everything the
//! user can do in the window, run by the app as if the window asked.
//! When the app isn't open it is started in the tray, without its window.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::control::{self, Client, Owner, Request, Response, INVOKE_TIMEOUT};
use crate::{Error, Result};

/// The file the app writes its own program path to, so the `stackyard`
/// command can start it.
pub fn program_file(home: &Path) -> PathBuf {
    home.join("run").join("app-program")
}

/// Notes where the app's program is, unless the file says so already.
pub fn remember_program(home: &Path, program: &Path) {
    let file = program_file(home);
    let text = program.display().to_string();
    if std::fs::read_to_string(&file).is_ok_and(|t| t == text) {
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&file, text);
}

/// The app's program: next to this one, or where the app last said.
fn app_program(home: &Path) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("STACKYARD_APP").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let exe = std::env::current_exe().ok();
    let suffix = std::env::consts::EXE_SUFFIX;
    let siblings = exe.iter().flat_map(|exe| {
        ["Stackyard", "stackyard-app"]
            .into_iter()
            .map(move |name| exe.with_file_name(format!("{name}{suffix}")))
    });
    let noted = std::fs::read_to_string(program_file(home))
        .ok()
        .map(|t| PathBuf::from(t.trim()));
    siblings.chain(noted).find(|p| p.is_file())
}

/// The running app, started in the tray when it isn't open.
pub fn app(home: &Path) -> Result<Client> {
    if let Some(app) = control::find(home).filter(|c| c.owner == Owner::App) {
        return Ok(app);
    }
    let program = app_program(home).ok_or_else(|| {
        Error::Control(
            "the Stackyard app is not open and its program was not found; open Stackyard once"
                .into(),
        )
    })?;
    let mut command = std::process::Command::new(&program);
    command.arg("--hidden");
    control::detach(&mut command);
    command
        .spawn()
        .map_err(|e| Error::Control(format!("could not start {}: {e}", program.display())))?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(40) {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(app) = control::find(home).filter(|c| c.owner == Owner::App) {
            return Ok(app);
        }
    }
    Err(Error::Control(
        "the Stackyard app was started but did not answer in time".into(),
    ))
}

/// Every action: name, area, kind, about, params.
pub fn list(home: &Path) -> Result<Value> {
    match app(home)?.send(Request::Actions)? {
        Response::Value { value } => Ok(value),
        _ => Err(Error::Control("the app gave an unexpected answer".into())),
    }
}

/// Runs an action; risky ones wait for the user's approval in the app.
pub fn invoke(home: &Path, command: &str, args: Value, client: &str) -> Result<Value> {
    let request = Request::Invoke {
        command: command.into(),
        args,
        client: client.into(),
    };
    match app(home)?.send_waiting(request, INVOKE_TIMEOUT)? {
        Response::Value { value } => Ok(value),
        Response::Done => Ok(Value::Null),
        _ => Err(Error::Control("the app gave an unexpected answer".into())),
    }
}

/// What each kind means, for AI tools.
pub const KINDS: &str = "read: changes nothing. private: reads the user's data. \
change: changes something. risky: deletes or overwrites; the user approves it in Stackyard first. \
live: touches a live server or the internet; the user always approves it first.";

/// The actions that match `query` best (all words in the name, area or
/// description count), at most `limit`. An empty query lists every
/// action's name by area.
pub fn search(actions: &Value, query: &str, limit: usize) -> Value {
    let all = actions.as_array().cloned().unwrap_or_default();
    let exact = query.trim().to_lowercase();
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        let mut areas = serde_json::Map::new();
        for a in &all {
            let area = a["area"].as_str().unwrap_or("general").to_string();
            let entry = areas.entry(area).or_insert_with(|| json!([]));
            if let Some(list) = entry.as_array_mut() {
                list.push(a["name"].clone());
            }
        }
        return json!({
            "areas": areas,
            "hint": "Call find_app_actions with words such as \"wordpress plugin\" or an action's name to see its arguments.",
        });
    }
    let mut scored: Vec<(usize, &Value)> = all
        .iter()
        .filter_map(|a| {
            let name = a["name"].as_str().unwrap_or("").to_lowercase();
            if name == exact {
                return Some((1000, a));
            }
            let about = a["about"].as_str().unwrap_or("").to_lowercase();
            let area = a["area"].as_str().unwrap_or("").to_lowercase();
            let score: usize = words
                .iter()
                .map(|w| {
                    let w = w.trim_end_matches('s');
                    3 * usize::from(name.contains(w))
                        + 2 * usize::from(area.contains(w))
                        + usize::from(about.contains(w))
                })
                .sum();
            (score > 0).then_some((score, a))
        })
        .collect();
    if scored.iter().any(|(s, _)| *s == 1000) {
        scored.retain(|(s, _)| *s == 1000);
    }
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1["name"].as_str().cmp(&b.1["name"].as_str()))
    });
    let found: Vec<Value> = scored
        .into_iter()
        .take(limit)
        .map(|(_, a)| {
            let mut a = a.clone();
            if let Some(map) = a.as_object_mut() {
                map.remove("snake");
            }
            a
        })
        .collect();
    json!({ "actions": found, "kinds": KINDS })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!([
            {"name": "wp_users", "area": "wordpress", "kind": "private", "about": "Lists WordPress users.", "params": [], "snake": false},
            {"name": "wp_install_extension", "area": "wordpress", "kind": "change", "about": "Installs a plugin or theme.", "params": [], "snake": false},
            {"name": "db_list", "area": "general", "kind": "read", "about": "Lists databases.", "params": [], "snake": false},
        ])
    }

    #[test]
    fn finds_actions_by_words() {
        let found = search(&sample(), "install wordpress plugin", 5);
        assert_eq!(found["actions"][0]["name"], "wp_install_extension");
        assert!(found["actions"][0].get("snake").is_none());
        let exact = search(&sample(), "db_list", 5);
        assert_eq!(exact["actions"][0]["name"], "db_list");
        assert_eq!(exact["actions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn no_words_lists_names_by_area() {
        let all = search(&sample(), "", 5);
        assert_eq!(all["areas"]["wordpress"].as_array().unwrap().len(), 2);
        assert_eq!(all["areas"]["general"][0], "db_list");
    }

    #[test]
    fn notes_the_app_program_once() {
        let home = crate::testutil::tempdir();
        let program = home.join("Stackyard.exe");
        remember_program(&home, &program);
        assert_eq!(
            std::fs::read_to_string(program_file(&home)).unwrap(),
            program.display().to_string()
        );
    }
}
