//! Your own services from `services.d` (see `stackyard_core::customsvc`).

use std::sync::Arc;

use serde::Serialize;
use stackyard_core::customsvc;
use stackyard_core::engine::Engine;
use stackyard_core::paths;
use stackyard_core::settings::Settings;
use stackyard_core::supervisor::ProcessState;
use tauri::{AppHandle, Manager, State};

use crate::{err, CmdResult};

#[derive(Serialize)]
pub struct CustomView {
    id: String,
    file: String,
    name: String,
    role: String,
    ports: Vec<u16>,
    web: Option<String>,
    /// Why the file can't be used, if it can't.
    error: Option<String>,
    state: ProcessState,
}

fn require() -> CmdResult<()> {
    Settings::load()
        .and_then(|s| s.require_module("customservices"))
        .map_err(err)
}

fn views(engine: &Engine) -> Vec<CustomView> {
    customsvc::list(&paths::home())
        .into_iter()
        .map(|c| {
            let state = engine.supervisor().state(&customsvc::process_id(&c.id));
            let d = c.definition.as_ref();
            CustomView {
                name: d.map_or_else(|| c.id.clone(), |d| d.name.clone()),
                role: d.map(|d| d.role.clone()).unwrap_or_default(),
                ports: d.map(|d| d.ports.clone()).unwrap_or_default(),
                web: d.and_then(customsvc::web),
                file: c.file.display().to_string(),
                error: c.error,
                id: c.id,
                state,
            }
        })
        .collect()
}

#[tauri::command(async)]
pub fn custom_services(engine: State<'_, Arc<Engine>>) -> CmdResult<Vec<CustomView>> {
    require()?;
    Ok(views(&engine))
}

#[tauri::command]
pub async fn custom_service_action(
    app: AppHandle,
    id: String,
    action: String,
) -> CmdResult<Vec<CustomView>> {
    require()?;
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        let pid = customsvc::process_id(&id);
        let supervisor = engine.supervisor();
        if matches!(action.as_str(), "stop" | "restart")
            && supervisor.state(&pid) != ProcessState::Stopped
        {
            supervisor.stop(&pid).map_err(err)?;
        }
        if matches!(action.as_str(), "start" | "restart") {
            let (custom, definition) = customsvc::find(&home, &id).map_err(err)?;
            customsvc::ensure_program(&home, &custom, &definition, &mut |_| {}).map_err(err)?;
            let spec = customsvc::spec(&home, &custom, &definition).map_err(err)?;
            supervisor.start(spec).map_err(err)?;
        }
        Ok(views(&engine))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn custom_service_log(
    engine: State<'_, Arc<Engine>>,
    id: String,
) -> CmdResult<Vec<String>> {
    engine
        .supervisor()
        .tail_log(&customsvc::process_id(&id), 300)
        .map_err(err)
}

/// Opens `services.d` in the file manager, with an example file the first time.
#[tauri::command(async)]
pub fn open_custom_services_folder() -> CmdResult<String> {
    let dir = customsvc::prepare(&paths::home()).map_err(err)?;
    crate::sitetools::open_with_system(dir.as_os_str())?;
    Ok(dir.display().to_string())
}
