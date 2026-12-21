//! The Ollama service's models (see `stackyard_core::aimodels`).

use serde::Serialize;
use stackyard_core::aimodels::{self, Model, Pull};
use stackyard_core::paths;
use tauri::{AppHandle, Emitter};

use crate::{err, CmdResult};

/// Lists the models downloaded in Ollama.
#[tauri::command]
pub async fn ai_models() -> CmdResult<Vec<Model>> {
    tauri::async_runtime::spawn_blocking(|| aimodels::list(&paths::home()).map_err(err))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Clone, Serialize)]
struct Progress {
    name: String,
    #[serde(flatten)]
    pull: Pull,
}

/// Downloads a model, with `ai-model-progress` events; returns the list after.
#[tauri::command]
pub async fn ai_model_pull(app: AppHandle, name: String) -> CmdResult<Vec<Model>> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
        aimodels::pull(&home, &name, &mut |pull| {
            // At most 5 updates a second; the stream sends far more.
            if last.elapsed().as_millis() >= 200 || pull.status == "success" {
                last = std::time::Instant::now();
                let _ = app.emit(
                    "ai-model-progress",
                    Progress {
                        name: name.clone(),
                        pull: pull.clone(),
                    },
                );
            }
        })
        .map_err(err)?;
        aimodels::list(&home).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Removes a downloaded Ollama model.
#[tauri::command]
pub async fn ai_model_remove(name: String) -> CmdResult<Vec<Model>> {
    tauri::async_runtime::spawn_blocking(move || {
        let home = paths::home();
        aimodels::remove(&home, &name).map_err(err)?;
        aimodels::list(&home).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}
