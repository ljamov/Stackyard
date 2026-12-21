//! The webhook inspector's commands (see `stackyard_core::webhooks`). The
//! catcher runs only while switched on, and stops when Stackyard quits.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use stackyard_core::engine::Engine;
use stackyard_core::paths;
use stackyard_core::settings::Settings;
use stackyard_core::share;
use stackyard_core::supervisor::ProcessState;
use stackyard_core::webhooks::{self, Catcher, Hook, HookSettings, Reply};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{err, CmdResult};

static CATCHER: Mutex<Option<Catcher>> = Mutex::new(None);

/// Bodies in the list are cut to this; the full one comes from `webhook_request`.
const LIST_BODY: usize = 2048;

#[derive(Serialize)]
pub struct WebhookView {
    pub on: bool,
    /// `http://127.0.0.1:8787`, while on.
    pub url: Option<String>,
    /// The tunnel's `https://…` address, while it is up.
    pub public_url: Option<String>,
    pub forward: String,
    /// Newest first, bodies cut to 2 KB.
    pub requests: Vec<Hook>,
}

fn require() -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module("webhooks"))
        .map_err(err)
}

fn port() -> Option<u16> {
    CATCHER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|c| c.port)
}

fn public_url(engine: &Engine) -> Option<String> {
    matches!(
        engine.supervisor().state(webhooks::TUNNEL_ID),
        ProcessState::Running { .. }
    )
    .then(|| {
        share::find_url(
            &engine
                .supervisor()
                .tail_log(webhooks::TUNNEL_ID, 200)
                .unwrap_or_default(),
        )
    })
    .flatten()
}

fn view(engine: &Engine) -> WebhookView {
    let home = paths::home();
    let port = port();
    WebhookView {
        on: port.is_some(),
        url: port.map(|p| format!("http://127.0.0.1:{p}")),
        public_url: public_url(engine),
        forward: webhooks::settings(&home).forward,
        requests: webhooks::requests(&home)
            .into_iter()
            .map(|mut h| {
                if h.body.len() > LIST_BODY {
                    let mut cut = LIST_BODY;
                    while !h.body.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    h.body.truncate(cut);
                }
                h
            })
            .collect(),
    }
}

#[tauri::command(async)]
pub fn webhook_status(engine: State<'_, Arc<Engine>>) -> CmdResult<WebhookView> {
    Ok(view(&engine))
}

#[tauri::command(async)]
pub fn webhook_switch(
    app: AppHandle,
    engine: State<'_, Arc<Engine>>,
    on: bool,
) -> CmdResult<WebhookView> {
    let mut catcher = CATCHER.lock().unwrap_or_else(|e| e.into_inner());
    if on && catcher.is_none() {
        require()?;
        let notify = app.clone();
        *catcher = Some(
            Catcher::start(&paths::home(), move || {
                let _ = notify.emit("webhooks-changed", ());
            })
            .map_err(err)?,
        );
    } else if !on {
        if let Some(c) = catcher.take() {
            c.stop();
        }
        let _ = engine.supervisor().stop(webhooks::TUNNEL_ID);
    }
    drop(catcher);
    Ok(view(&engine))
}

/// Stops the catcher when Stackyard quits.
pub fn shutdown() {
    if let Some(c) = CATCHER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        c.stop();
    }
}

#[tauri::command]
pub fn webhook_set_forward(
    engine: State<'_, Arc<Engine>>,
    forward: String,
) -> CmdResult<WebhookView> {
    webhooks::save_settings(&paths::home(), &HookSettings { forward }).map_err(err)?;
    Ok(view(&engine))
}

#[tauri::command(async)]
pub fn webhook_request(id: u64) -> CmdResult<Hook> {
    webhooks::requests(&paths::home())
        .into_iter()
        .find(|h| h.id == id)
        .ok_or_else(|| format!("no request #{id}"))
}

#[tauri::command]
pub async fn webhook_replay(id: u64) -> CmdResult<Reply> {
    require()?;
    tauri::async_runtime::spawn_blocking(move || {
        webhooks::replay(&paths::home(), id, None).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn webhook_clear(engine: State<'_, Arc<Engine>>) -> CmdResult<WebhookView> {
    webhooks::clear(&paths::home());
    Ok(view(&engine))
}

/// Gives the catcher a public `https://` address through a quick tunnel
/// (cloudflared is downloaded first if needed), or takes it away.
#[tauri::command]
pub async fn webhook_public(app: AppHandle, on: bool) -> CmdResult<WebhookView> {
    require()?;
    let engine = app.state::<Arc<Engine>>().inner().clone();
    if !on {
        let _ = engine.supervisor().stop(webhooks::TUNNEL_ID);
        return Ok(view(&engine));
    }
    let port = port().ok_or("Switch the catcher on first.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        if share::program(&home).is_none() {
            share::install(&home, &mut |_| {}).map_err(err)?;
        }
        let program = share::program(&home).ok_or("cloudflared is not downloaded")?;
        let _ = std::fs::create_dir_all(webhooks::dir(&home));
        let supervisor = engine.supervisor();
        if !matches!(
            supervisor.state(webhooks::TUNNEL_ID),
            ProcessState::Running { .. }
        ) {
            let _ = std::fs::remove_file(supervisor.log_path(webhooks::TUNNEL_ID));
            supervisor
                .start(webhooks::tunnel_spec(&home, &program, port))
                .map_err(err)?;
        }
        let started = Instant::now();
        while public_url(&engine).is_none() {
            if started.elapsed() > Duration::from_secs(40)
                || !matches!(
                    supervisor.state(webhooks::TUNNEL_ID),
                    ProcessState::Running { .. }
                )
            {
                let _ = supervisor.stop(webhooks::TUNNEL_ID);
                return Err(
                    "Cloudflare did not give an address; check your internet connection and try again"
                        .to_string(),
                );
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(view(&engine))
    })
    .await
    .map_err(|e| e.to_string())?
}
