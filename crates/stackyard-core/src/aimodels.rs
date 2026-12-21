//! The models of the Ollama service: list, download and remove them over
//! its local HTTP API (see `services::ollama`).

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{catalog, services, Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified_at: String,
}

/// Download progress: `pulling manifest`, `downloading` with bytes, `success`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub total: Option<u64>,
    #[serde(default)]
    pub completed: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
}

fn base(home: &Path) -> String {
    let port = catalog::service("ollama")
        .map(|def| services::port(home, def))
        .unwrap_or(11434);
    format!("http://127.0.0.1:{port}")
}

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(timeout)
        .http_status_as_error(false)
        .build()
        .into()
}

fn failed(url: &str, message: impl std::fmt::Display) -> Error {
    Error::Download {
        url: url.to_string(),
        message: format!("{message} (is Ollama running?)"),
    }
}

/// The models downloaded so far.
pub fn list(home: &Path) -> Result<Vec<Model>> {
    #[derive(Deserialize)]
    struct Tags {
        #[serde(default)]
        models: Vec<Model>,
    }
    let url = format!("{}/api/tags", base(home));
    let mut response = agent(Some(Duration::from_secs(10)))
        .get(&url)
        .call()
        .map_err(|e| failed(&url, e))?;
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| failed(&url, e))?;
    let tags: Tags = serde_json::from_str(&text).map_err(|e| failed(&url, e))?;
    Ok(tags.models)
}

/// A model name as Ollama writes them: `llama3.2`, `qwen2.5-coder:7b`,
/// `hf.co/user/repo:tag`.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/'))
}

/// Downloads `name`, reporting each progress line.
pub fn pull(home: &Path, name: &str, progress: &mut dyn FnMut(&Pull)) -> Result<()> {
    if !valid_name(name) {
        return Err(Error::Task(format!("{name:?} is not a model name")));
    }
    let url = format!("{}/api/pull", base(home));
    let response = agent(None)
        .post(&url)
        .header("Content-Type", "application/json")
        .send(serde_json::json!({ "model": name, "stream": true }).to_string())
        .map_err(|e| failed(&url, e))?;
    let reader = BufReader::new(response.into_body().into_reader());
    let mut last = Pull::default();
    for line in reader.lines() {
        let line = line.map_err(|e| failed(&url, e))?;
        let Ok(step) = serde_json::from_str::<Pull>(&line) else {
            continue;
        };
        if let Some(error) = &step.error {
            return Err(Error::Task(format!(
                "Ollama could not download {name}: {error}"
            )));
        }
        progress(&step);
        last = step;
    }
    if last.status == "success" {
        Ok(())
    } else {
        Err(Error::Task(format!("the download of {name} stopped early")))
    }
}

pub fn remove(home: &Path, name: &str) -> Result<()> {
    if !valid_name(name) {
        return Err(Error::Task(format!("{name:?} is not a model name")));
    }
    let url = format!("{}/api/delete", base(home));
    let response = agent(Some(Duration::from_secs(30)))
        .delete(&url)
        .force_send_body()
        .header("Content-Type", "application/json")
        .send(serde_json::json!({ "model": name }).to_string())
        .map_err(|e| failed(&url, e))?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(failed(&url, format!("answered {}", response.status())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_model_names() {
        assert!(valid_name("llama3.2"));
        assert!(valid_name("qwen2.5-coder:7b"));
        assert!(valid_name(
            "hf.co/bartowski/Llama-3.2-1B-Instruct-GGUF:Q4_K_M"
        ));
        assert!(!valid_name(""));
        assert!(!valid_name("a b"));
        assert!(!valid_name("x;rm"));
    }

    #[test]
    fn reads_pull_progress() {
        let p: Pull = serde_json::from_str(
            r#"{"status":"pulling 6a0746a1ec1a","digest":"sha256:6a07","total":4661211424,"completed":241970}"#,
        )
        .unwrap();
        assert_eq!(p.total, Some(4661211424));
        assert_eq!(p.completed, Some(241970));
    }
}
