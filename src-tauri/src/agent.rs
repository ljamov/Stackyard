//! Runs the app's own commands for AI tools and the `stackyard app`
//! command, so whatever the user can do in the window an agent can do too.
//!
//! The list of commands is made when the app is built (build.rs, with
//! agent-actions.toml). A command runs exactly as when the window calls it,
//! through the same handler, on a web view of the app: the main window's
//! when it is open, otherwise a hidden one made for the purpose and closed
//! again after a few idle minutes, so nothing runs while no agent works.
//!
//! Risky commands wait for the user's approval card; a few (approving its
//! own requests, permissions, the licence, typing into terminals) are never
//! offered.

use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Map, Value};
use stackyard_core::control::{Response, INVOKE_TIMEOUT};
use stackyard_core::mcp;
use stackyard_core::settings::Settings;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::webview::InvokeRequest;
use tauri::{AppHandle, Emitter, Manager, Webview, WebviewUrl, WebviewWindowBuilder};

const CATALOG: &str = include_str!(concat!(env!("OUT_DIR"), "/agent_actions.json"));

/// The hidden window commands run in while the main one is closed.
const HIDDEN: &str = "agent";
/// It closes after this long without a command.
const IDLE: Duration = Duration::from_secs(180);

#[derive(Deserialize)]
struct Action {
    name: String,
    kind: String,
    about: String,
    #[serde(default)]
    snake: bool,
    params: Vec<Param>,
    #[serde(default)]
    when: Option<String>,
    #[serde(default)]
    then: Option<String>,
}

#[derive(Deserialize)]
struct Param {
    name: String,
}

fn actions() -> &'static [Action] {
    static LIST: OnceLock<Vec<Action>> = OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(CATALOG).unwrap_or_default())
}

/// Every action, with its arguments and how risky it is.
pub fn list() -> Response {
    match serde_json::from_str(CATALOG) {
        Ok(value) => Response::Value { value },
        Err(e) => Response::Failed {
            message: format!("the list of actions is broken: {e}"),
        },
    }
}

/// Runs `command` for `client`: asks the user first when it is risky.
pub fn invoke(app: &AppHandle, command: String, args: Value, client: String) -> Response {
    let Some(action) = actions().iter().find(|a| a.name == command) else {
        return failed(format!(
            "{command} is not an action AI tools may run; find_app_actions lists them"
        ));
    };
    let args = match args {
        Value::Null => Map::new(),
        Value::Object(map) => map,
        _ => return failed("args must be an object of argument names and values".into()),
    };
    if let Some(unknown) = args.keys().find(|k| {
        !action
            .params
            .iter()
            .any(|p| p.name == **k || camel(&p.name) == **k)
    }) {
        let known: Vec<&str> = action.params.iter().map(|p| p.name.as_str()).collect();
        return failed(format!(
            "{command} has no argument {unknown}; its arguments are: {}",
            if known.is_empty() {
                "none".into()
            } else {
                known.join(", ")
            }
        ));
    }

    let kind = kind_for(action, &args);
    let asks = match kind {
        "live" => true,
        "risky" => Settings::load()
            .map(|s| mcp::approval::asks_first(&s))
            .unwrap_or(true),
        _ => false,
    };
    if asks {
        let title = title_of(action);
        let answer =
            crate::approvals::ask(app, command.clone(), title, summary(&args), client.clone());
        if !matches!(answer, Response::Done) {
            return answer;
        }
    }

    // Arguments go in camelCase, as the window sends them.
    let body: Map<String, Value> = args
        .into_iter()
        .map(|(k, v)| (if action.snake { k } else { camel(&k) }, v))
        .collect();
    match run(app, &command, Value::Object(body)) {
        Ok(value) => {
            if kind != "read" && kind != "private" {
                // Lists in the window reload to show what the agent did.
                let _ = app.emit("agent-changed", &command);
                crate::tray::changed(app);
            }
            Response::Value { value }
        }
        Err(message) => failed(message),
    }
}

fn failed(message: String) -> Response {
    Response::Failed { message }
}

/// The action's kind, raised when its `when` argument is set.
fn kind_for<'a>(action: &'a Action, args: &Map<String, Value>) -> &'a str {
    if let (Some(when), Some(then)) = (&action.when, &action.then) {
        let set = args
            .get(when)
            .or_else(|| args.get(&camel(when)))
            .is_some_and(|v| match v {
                Value::Bool(b) => *b,
                Value::Null => false,
                Value::String(s) => !s.is_empty(),
                _ => true,
            });
        if set {
            return then;
        }
    }
    &action.kind
}

/// `Remove a site` style text for the approval card.
fn title_of(action: &Action) -> String {
    let about = action.about.trim();
    if about.is_empty() {
        return action.name.replace('_', " ");
    }
    let first = about
        .split(". ")
        .next()
        .unwrap_or(about)
        .trim_end_matches('.');
    if first.len() > 90 {
        format!("{}…", cut(first, 90))
    } else {
        first.to_string()
    }
}

/// The arguments for the approval card, passwords hidden.
fn summary(args: &Map<String, Value>) -> String {
    let secret = |k: &str| {
        let k = k.to_lowercase();
        ["password", "secret", "token", "key", "pass"]
            .iter()
            .any(|w| k.contains(w))
    };
    let parts: Vec<String> = args
        .iter()
        .map(|(k, v)| {
            let value = if secret(k) {
                "********".to_string()
            } else {
                match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                }
            };
            format!("{k}: {value}")
        })
        .collect();
    let text = parts.join(" · ");
    if text.len() > 400 {
        format!("{}…", cut(&text, 400))
    } else {
        text
    }
}

/// The start of `text`, at most `max` bytes, not splitting a character.
fn cut(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut up = false;
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn last_use() -> &'static Mutex<Option<Instant>> {
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    LAST.get_or_init(|| Mutex::new(None))
}

/// Runs a command through the app's handler and waits for its answer.
pub(crate) fn run(app: &AppHandle, command: &str, body: Value) -> Result<Value, String> {
    let webview = webview(app)?;
    *last_use().lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let request = InvokeRequest {
        cmd: command.to_string(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: local_url(),
        body: InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: app.invoke_key().to_string(),
    };
    let (send, answer) = channel();
    let handed = app.run_on_main_thread(move || {
        webview.on_message(
            request,
            Box::new(move |_webview, _cmd, response, _callback, _error| {
                let _ = send.send(response);
            }),
        );
    });
    if handed.is_err() {
        return Err("the app is closing".into());
    }
    let response = answer
        .recv_timeout(INVOKE_TIMEOUT)
        .map_err(|_| format!("{command} gave no answer"))?;
    *last_use().lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    match response {
        tauri::ipc::InvokeResponse::Ok(InvokeResponseBody::Json(text)) => {
            Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
        }
        tauri::ipc::InvokeResponse::Ok(InvokeResponseBody::Raw(bytes)) => {
            Ok(json!({ "bytes": bytes.len() }))
        }
        tauri::ipc::InvokeResponse::Err(e) => Err(match e.0 {
            Value::String(s) => s,
            other => other.to_string(),
        }),
    }
}

/// The address the window's own pages have, so the handler treats the
/// request as the app's own.
fn local_url() -> tauri::Url {
    let url = if cfg!(windows) {
        "http://tauri.localhost/"
    } else {
        "tauri://localhost/"
    };
    url.parse().expect("a valid address")
}

/// The main window's web view, or the hidden one (made when needed).
fn webview(app: &AppHandle) -> Result<Webview, String> {
    if let Some(window) = app.get_webview_window("main") {
        return Ok(window.as_ref().clone());
    }
    if let Some(window) = app.get_webview_window(HIDDEN) {
        return Ok(window.as_ref().clone());
    }
    let (send, made) = channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let window = WebviewWindowBuilder::new(
            &handle,
            HIDDEN,
            WebviewUrl::External("about:blank".parse().unwrap()),
        )
        .title("Stackyard")
        .visible(false)
        .skip_taskbar(true)
        .inner_size(200.0, 100.0)
        .build()
        .map(|w| w.as_ref().clone())
        .map_err(|e| format!("could not make a window to work in: {e}"));
        let _ = send.send(window);
    })
    .map_err(|_| "the app is closing".to_string())?;
    let webview = made
        .recv_timeout(Duration::from_secs(30))
        .map_err(|_| "the app did not make a window to work in".to_string())??;
    close_when_idle(app.clone());
    Ok(webview)
}

/// Closes the hidden window once no command has run for a while.
fn close_when_idle(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        let idle = last_use()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none_or(|at| at.elapsed() > IDLE);
        if idle {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(window) = handle.get_webview_window(HIDDEN) {
                    let _ = window.destroy();
                }
            });
            return;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_known_kind_and_a_description() {
        assert!(actions().len() > 200);
        for a in actions() {
            assert!(
                ["read", "private", "change", "risky", "live"].contains(&a.kind.as_str()),
                "{}",
                a.name
            );
            assert!(
                !a.about.trim().is_empty(),
                "{} needs a description in agent-actions.toml",
                a.name
            );
        }
    }

    #[test]
    fn never_offers_what_agents_must_not_do() {
        for name in [
            "answer_approval",
            "set_mcp_tool",
            "set_mcp_ask_first",
            "licence_activate",
            "licence_deactivate",
            "console_write",
            "take_tray_action",
        ] {
            assert!(
                actions().iter().all(|a| a.name != name),
                "{name} is offered"
            );
        }
    }

    #[test]
    fn deleting_and_live_work_ask_first() {
        let kind = |n: &str| {
            actions()
                .iter()
                .find(|a| a.name == n)
                .map(|a| a.kind.clone())
        };
        for n in [
            "remove_site",
            "db_drop",
            "db_restore",
            "wp_search_replace",
            "uninstall_runtime",
        ] {
            assert_eq!(kind(n).as_deref(), Some("risky"), "{n}");
        }
        for n in ["git_push", "remote_run", "share_start"] {
            assert_eq!(kind(n).as_deref(), Some("live"), "{n}");
        }
        for n in ["list_sites", "list_services", "wp_overview", "doctor_check"] {
            assert_eq!(kind(n).as_deref(), Some("read"), "{n}");
        }
    }

    #[test]
    fn a_switch_raises_the_kind() {
        let public = actions()
            .iter()
            .find(|a| a.name == "webhook_public")
            .unwrap();
        let mut args = Map::new();
        assert_eq!(kind_for(public, &args), public.kind);
        args.insert("on".into(), Value::Bool(true));
        assert_eq!(kind_for(public, &args), "live");
    }

    #[test]
    fn approval_cards_hide_passwords() {
        let mut args = Map::new();
        args.insert("domain".into(), json!("shop.stack"));
        args.insert("password".into(), json!("hunter2"));
        let text = summary(&args);
        assert!(text.contains("shop.stack"));
        assert!(!text.contains("hunter2"));
    }

    #[test]
    fn arguments_go_in_camel_case() {
        assert_eq!(camel("check_updates"), "checkUpdates");
        assert_eq!(camel("domain"), "domain");
    }
}
