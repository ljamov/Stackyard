//! "Update everything" on the Runtimes screen (see
//! `stackyard_core::updateall`).

use std::sync::Arc;

use serde::Serialize;
use stackyard_core::catalog::RuntimeKind;
use stackyard_core::engine::Engine;
use stackyard_core::install::Step;
use stackyard_core::paths;
use stackyard_core::runtimes::RuntimeManager;
use stackyard_core::settings::Settings;
use stackyard_core::updateall::{self, Check, Pending};
use tauri::{AppHandle, Emitter, Manager};

use crate::{err, CmdResult};

/// Looks up the newest patch release of every installed runtime and service.
#[tauri::command]
pub async fn update_all_check() -> CmdResult<Check> {
    tauri::async_runtime::spawn_blocking(|| updateall::check(&paths::home()))
        .await
        .map_err(|e| e.to_string())
}

#[derive(Clone, Serialize)]
struct Progress {
    key: String,
    /// `working`, `done` or `failed`.
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
pub struct RunResult {
    updated: Vec<String>,
    failed: Vec<(String, String)>,
}

/// Installs the newest patch release of each item, one at a time, with
/// `update-all-progress` events. A running service, or a PHP version's
/// processes, are stopped first and started again after.
#[tauri::command]
pub async fn update_all_run(app: AppHandle, items: Vec<Pending>) -> CmdResult<RunResult> {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut out = RunResult {
            updated: Vec::new(),
            failed: Vec::new(),
        };
        for item in items {
            let key = item.key();
            let send = |state, step, error| {
                let _ = worker.emit(
                    "update-all-progress",
                    Progress {
                        key: key.clone(),
                        state,
                        step,
                        error,
                    },
                );
            };
            send("working", None, None);
            match one(&engine, &item, &mut |step| {
                send("working", Some(step), None)
            }) {
                Ok(()) => {
                    send("done", None, None);
                    out.updated.push(key.clone());
                }
                Err(e) => {
                    send("failed", None, Some(e.clone()));
                    out.failed.push((key.clone(), e));
                }
            }
        }
        out
    })
    .await
    .map_err(|e| e.to_string())?;
    crate::tray::changed(&app);
    Ok(result)
}

fn one(engine: &Engine, item: &Pending, progress: &mut dyn FnMut(Step)) -> CmdResult<()> {
    if item.kind == "service" {
        let was_running = engine.running().contains(&item.id);
        if was_running {
            engine.stop(&item.id).map_err(err)?;
        }
        let installed = engine.manager().install(&item.id, progress).map(|_| ());
        if was_running {
            engine.start(&item.id).map_err(err)?;
        }
        return installed.map_err(err);
    }
    let kind =
        RuntimeKind::from_id(&item.id).ok_or_else(|| format!("unknown runtime {}", item.id))?;
    Settings::load()
        .map_err(err)?
        .require_module(kind.id())
        .map_err(err)?;
    let php = kind == RuntimeKind::Php && engine.stop_php(&item.version).map_err(err)?;
    let installed = RuntimeManager::open()
        .install(kind, &item.version, progress)
        .map(|_| ());
    if php && engine.state("caddy").is_up() {
        engine.restart_web().map_err(err)?;
    }
    installed.map_err(err)
}
