//! Remote access for Pro (see `stackyard_core::cloudlink`): the phone page
//! and AI apps reach this PC through Stackyard Cloud. Settings › Phone and AI
//! apps switches it on, shows the QR code for a phone and the code for an AI
//! app, and lists what was let in.

use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use stackyard_core::cloudlink::{self, Handler, Link, LinkState};
use stackyard_core::{licence, paths};
use tauri::AppHandle;

use crate::{err, CmdResult};

fn link() -> &'static Mutex<Option<Link>> {
    static LINK: OnceLock<Mutex<Option<Link>>> = OnceLock::new();
    LINK.get_or_init(Default::default)
}

/// AI agents in the window's terminals, as the window last reported them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentState {
    pub title: String,
    pub site: Option<String>,
    /// `working` or `waiting`.
    pub state: String,
}

fn agents() -> &'static Mutex<Vec<AgentState>> {
    static AGENTS: OnceLock<Mutex<Vec<AgentState>>> = OnceLock::new();
    AGENTS.get_or_init(Default::default)
}

/// The window tells which AI agents run in its terminals, for the phone page.
#[tauri::command(async)]
pub fn agent_states(list: Vec<AgentState>) {
    *agents().lock().unwrap_or_else(|e| e.into_inner()) = list;
}

/// Starts or stops the connection to match the switch and the licence.
pub fn follow(app: &AppHandle) {
    let home = paths::home();
    let want = cloudlink::enabled(&home) && licence::has(&home, "remote");
    let mut slot = link().lock().unwrap_or_else(|e| e.into_inner());
    if want && slot.is_none() {
        let program = crate::cli_program().unwrap_or_else(|| "stackyard".into());
        let name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "PC".into());
        *slot = Some(cloudlink::start(
            &home,
            &program,
            &name,
            env!("CARGO_PKG_VERSION"),
            handler(app.clone()),
        ));
    } else if !want {
        *slot = None;
    }
}

/// The phone page's actions: what it may read, and a few safe buttons.
fn handler(app: AppHandle) -> Handler {
    std::sync::Arc::new(move |action, args| phone_action(&app, action, args))
}

fn arg<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args[name]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() < 200)
        .ok_or_else(|| format!("{name} is missing"))
}

fn phone_action(app: &AppHandle, action: &str, args: &Value) -> Result<Value, String> {
    let run = |command: &str, body: Value| crate::agent::run(app, command, body);
    match action {
        "status" => {
            let services = run("list_services", json!({}))
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .into_iter()
                .filter(|s| !s["installed"].is_null())
                .map(|s| json!({ "id": s["id"], "name": s["name"], "state": s["state"] }))
                .collect::<Vec<_>>();
            let watch = if licence::has(&paths::home(), "wordpress-live") {
                run("pro_watch_list", json!({}))
                    .ok()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|w| {
                        let s = &w["state"];
                        json!({
                            "domain": w["domain"],
                            "on": w["on"],
                            "up": if s.is_null() { Value::Null } else { json!(!s["down"].as_bool().unwrap_or(false) && s["ok"].as_bool().unwrap_or(false)) },
                            "ms": s["ms"],
                            "cert_days": s["cert_days"],
                        })
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let approvals = crate::approvals::waiting_approvals()
                .into_iter()
                .map(|a| json!({ "id": a.id, "title": a.title, "detail": a.summary, "client": a.client }))
                .collect::<Vec<_>>();
            let agents = agents().lock().unwrap_or_else(|e| e.into_inner()).clone();
            Ok(
                json!({ "services": services, "watch": watch, "approvals": approvals, "agents": agents }),
            )
        }
        "service_start" => {
            run("start_service", json!({ "id": arg(args, "id")? })).map(|_| Value::Null)
        }
        "service_stop" => {
            run("stop_service", json!({ "id": arg(args, "id")? })).map(|_| Value::Null)
        }
        "start_all" => run("start_all_services", json!({})).map(|_| Value::Null),
        "stop_all" => run("stop_all_services", json!({})).map(|_| Value::Null),
        "approval" => crate::approvals::answer_approval(
            arg(args, "id")?.to_string(),
            args["allow"].as_bool().unwrap_or(false),
            None,
        )
        .map(|_| Value::Null),
        "watch_check" => {
            run("pro_watch_check", json!({ "domain": arg(args, "domain")? })).map(|_| Value::Null)
        }
        "backup_now" => run(
            "pro_wp_live_backup_now",
            json!({ "domain": arg(args, "domain")? }),
        )
        .map(|_| Value::Null),
        other => Err(format!("the phone page can't do {other:?}")),
    }
}

#[derive(Serialize)]
pub struct RemoteView {
    /// Pro with remote access in the licence.
    allowed: bool,
    #[serde(flatten)]
    state: LinkState,
}

fn view() -> RemoteView {
    let home = paths::home();
    let state = link()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(Link::state)
        .unwrap_or_default();
    RemoteView {
        allowed: licence::has(&home, "remote"),
        state,
    }
}

/// Whether remote access is on and connected to Stackyard Cloud.
#[tauri::command(async)]
pub fn remote_status() -> RemoteView {
    view()
}

/// Switches remote access on or off.
#[tauri::command(async)]
pub fn remote_set(app: AppHandle, on: bool) -> CmdResult<RemoteView> {
    let home = paths::home();
    licence::require(&home, "remote", "Remote access").map_err(err)?;
    cloudlink::set_enabled(&home, on).map_err(err)?;
    follow(&app);
    Ok(view())
}

/// A one-time code for a phone (with its QR code) or an AI app.
#[tauri::command]
pub async fn remote_code(kind: String) -> CmdResult<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut code = cloudlink::new_code(&paths::home(), &kind).map_err(err)?;
        if kind == "phone" {
            if let Some(url) = code["phone_url"].as_str() {
                code["qr"] = json!(crate::phone::qr_svg(url));
            }
        }
        Ok(code)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Phones and AI apps let in, and whether the cloud sees this PC.
#[tauri::command]
pub async fn remote_tokens() -> CmdResult<Value> {
    tauri::async_runtime::spawn_blocking(|| cloudlink::tokens(&paths::home()).map_err(err))
        .await
        .map_err(|e| e.to_string())?
}

/// Shuts a phone or AI app out.
#[tauri::command]
pub async fn remote_revoke(id: String) -> CmdResult<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        cloudlink::revoke(&home, &id).map_err(err)?;
        cloudlink::tokens(&home).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}
