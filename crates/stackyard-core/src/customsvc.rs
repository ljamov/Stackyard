//! Your own services, from a file: each `services.d/<id>.toml` names a
//! program, its arguments and ports, and Stackyard runs it like its own
//! services (start, stop, restart on crash, log). Like the language files,
//! they can be shared and dropped in.
//!
//! ```toml
//! name = "MinIO"
//! role = "Object storage"
//! program = "C:/tools/minio.exe"   # or relative to this file
//! args = ["server", "{data}", "--address", "127.0.0.1:{port}"]
//! ports = [9000]
//! web = "http://127.0.0.1:{port}"
//! env = { MINIO_ROOT_USER = "admin" }
//!
//! # Optional: Stackyard downloads the program the first time.
//! [download]
//! url = "https://dl.min.io/server/minio/release/windows-amd64/minio.exe"
//! sha256 = "…"
//! ```
//!
//! `{data}` is the service's own data folder, `{port}` its first port and
//! `{port2}` the second. A download is always checked against its SHA-256.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::supervisor::ProcessSpec;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub url: String,
    pub sha256: String,
    /// The file to run inside the download when it is an archive.
    #[serde(default)]
    pub program: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub name: String,
    #[serde(default)]
    pub role: String,
    /// A path, absolute or relative to the file. With `download`, a name
    /// inside the downloaded folder.
    #[serde(default)]
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub ports: Vec<u16>,
    #[serde(default)]
    pub web: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "yes")]
    pub restart_on_crash: bool,
    #[serde(default)]
    pub download: Option<Download>,
}

fn yes() -> bool {
    true
}

/// A definition read from `services.d`, or why it could not be.
#[derive(Debug, Clone, Serialize)]
pub struct Custom {
    /// The file's name without `.toml`.
    pub id: String,
    pub file: PathBuf,
    pub definition: Option<Definition>,
    pub error: Option<String>,
}

pub fn dir(home: &Path) -> PathBuf {
    home.join("services.d")
}

fn data_dir(home: &Path, id: &str) -> PathBuf {
    home.join("data").join("custom").join(id)
}

fn tools_dir(home: &Path, id: &str) -> PathBuf {
    home.join("tools").join("custom").join(id)
}

pub fn process_id(id: &str) -> String {
    format!("custom-{id}")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Every file in `services.d`, sorted by id.
pub fn list(home: &Path) -> Vec<Custom> {
    let mut list: Vec<Custom> = std::fs::read_dir(dir(home))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .filter_map(|file| {
            let id = file.file_stem()?.to_str()?.to_string();
            Some(read(&id, file))
        })
        .collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

fn read(id: &str, file: PathBuf) -> Custom {
    let fail = |error: String| Custom {
        id: id.to_string(),
        file: file.clone(),
        definition: None,
        error: Some(error),
    };
    if !valid_id(id) {
        return fail(
            "name the file with lowercase letters, digits and dashes, e.g. minio.toml".into(),
        );
    }
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => return fail(e.to_string()),
    };
    let definition: Definition = match toml::from_str(&text) {
        Ok(d) => d,
        Err(e) => return fail(e.message().to_string()),
    };
    if definition.program.trim().is_empty() && definition.download.is_none() {
        return fail("it names no program".into());
    }
    if let Some(d) = &definition.download {
        if !d.url.starts_with("https://") {
            return fail("a download must be an https:// address".into());
        }
        if d.sha256.len() != 64 || !crate::download::is_checksum(&d.sha256) {
            return fail("a download needs its sha256".into());
        }
    }
    Custom {
        id: id.to_string(),
        file,
        definition: Some(definition),
        error: None,
    }
}

pub fn find(home: &Path, id: &str) -> Result<(Custom, Definition)> {
    let custom = list(home)
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| Error::Shell(format!("no service file {id}.toml")))?;
    let definition = custom.definition.clone().ok_or_else(|| {
        Error::Shell(format!(
            "{id}.toml: {}",
            custom.error.clone().unwrap_or_default()
        ))
    })?;
    Ok((custom, definition))
}

/// The program to run: downloaded, or as the file names it.
pub fn program(home: &Path, custom: &Custom, definition: &Definition) -> PathBuf {
    if let Some(download) = &definition.download {
        let name = download
            .program
            .clone()
            .filter(|p| !p.is_empty())
            .or_else(|| (!definition.program.is_empty()).then(|| definition.program.clone()))
            .unwrap_or_else(|| file_name(&download.url));
        return tools_dir(home, &custom.id).join(name);
    }
    let path = PathBuf::from(&definition.program);
    if path.is_absolute() {
        path
    } else {
        custom
            .file
            .parent()
            .map_or(path.clone(), |dir| dir.join(&path))
    }
}

fn file_name(url: &str) -> String {
    url.rsplit('/')
        .next()
        .unwrap_or("program")
        .split(['?', '#'])
        .next()
        .unwrap_or("program")
        .to_string()
}

/// Downloads the program of a definition with a `download`, if it isn't
/// there yet.
pub fn ensure_program(
    home: &Path,
    custom: &Custom,
    definition: &Definition,
    progress: &mut dyn FnMut(crate::install::Step),
) -> Result<PathBuf> {
    let program = program(home, custom, definition);
    if program.is_file() {
        return Ok(program);
    }
    let Some(download) = &definition.download else {
        return Err(Error::Shell(format!(
            "{} is not there; fix program in {}",
            program.display(),
            custom.file.display()
        )));
    };
    let file_name = file_name(&download.url);
    if file_name.contains(['\\', ':']) || file_name.starts_with('.') || file_name.is_empty() {
        return Err(Error::Shell(
            "the download's file name is not usable".into(),
        ));
    }
    let release = crate::install::Release {
        version: download.sha256[..12].to_string(),
        url: download.url.clone(),
        file_name,
        checksum: download.sha256.to_ascii_lowercase(),
    };
    let dest = tools_dir(home, &custom.id);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: parent.to_owned(),
            source,
        })?;
    }
    let inside = program
        .strip_prefix(&dest)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    crate::install::install(
        &crate::download::Http::new(),
        &home.join("downloads"),
        &release,
        &dest,
        &inside,
        progress,
    )?;
    Ok(program)
}

fn fill(text: &str, data: &Path, ports: &[u16]) -> String {
    let mut out = text.replace("{data}", &data.display().to_string());
    if let Some(p) = ports.first() {
        out = out.replace("{port}", &p.to_string());
    }
    if let Some(p) = ports.get(1) {
        out = out.replace("{port2}", &p.to_string());
    }
    out
}

/// The address to open while it runs, if the file gives one.
pub fn web(definition: &Definition) -> Option<String> {
    definition
        .web
        .as_deref()
        .map(|w| fill(w, Path::new(""), &definition.ports))
        .filter(|w| w.starts_with("http://") || w.starts_with("https://"))
}

pub fn spec(home: &Path, custom: &Custom, definition: &Definition) -> Result<ProcessSpec> {
    let data = data_dir(home, &custom.id);
    std::fs::create_dir_all(&data).map_err(|source| Error::Io {
        path: data.clone(),
        source,
    })?;
    let ports = &definition.ports;
    Ok(ProcessSpec {
        id: process_id(&custom.id),
        name: definition.name.clone(),
        program: program(home, custom, definition),
        args: definition
            .args
            .iter()
            .map(|a| fill(a, &data, ports))
            .collect(),
        env: definition
            .env
            .iter()
            .map(|(k, v)| (k.clone(), fill(v, &data, ports)))
            .collect(),
        cwd: Some(data),
        ports: ports.clone(),
        restart_on_crash: definition.restart_on_crash,
        stop_with: None,
        wake_on: None,
    })
}

/// An example file, written when the folder is first opened and empty.
pub const EXAMPLE: &str = r#"# A service of your own. Copy this file to <name>.toml (lowercase, e.g.
# minio.toml), fill it in, and it shows under Services › Your own services.
name = "Example"
role = "What it does"
# The program: an absolute path, or one relative to this file.
program = "C:/tools/example.exe"
# {data} is the service's own data folder, {port} its first port.
args = ["--port", "{port}", "--data", "{data}"]
ports = [9100]
web = "http://127.0.0.1:{port}"
env = { }

# Or let Stackyard download the program (always checked against sha256):
# [download]
# url = "https://example.com/example.zip"
# sha256 = "64 hex characters"
# program = "example.exe"   # the file inside the zip
"#;

/// Makes the folder, with the example file when it has no files yet.
pub fn prepare(home: &Path) -> Result<PathBuf> {
    let dir = dir(home);
    std::fs::create_dir_all(&dir).map_err(|source| Error::Io {
        path: dir.clone(),
        source,
    })?;
    let empty = std::fs::read_dir(&dir).map_or(true, |mut e| e.next().is_none());
    if empty {
        let _ = std::fs::write(dir.join("example.toml.txt"), EXAMPLE);
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_definitions_and_builds_commands() {
        let home = crate::testutil::tempdir();
        prepare(&home).unwrap();
        assert!(list(&home).is_empty(), "the example is not a service");
        std::fs::write(
            dir(&home).join("minio.toml"),
            r#"
name = "MinIO"
role = "Object storage"
program = "bin/minio.exe"
args = ["server", "{data}", "--address", "127.0.0.1:{port}", "--console-address", "127.0.0.1:{port2}"]
ports = [9000, 9001]
web = "http://127.0.0.1:{port2}"
env = { MINIO_ROOT_USER = "admin" }
"#,
        )
        .unwrap();
        std::fs::write(
            dir(&home).join("Bad Name.toml"),
            "name = 'x'\nprogram = 'x'",
        )
        .unwrap();
        std::fs::write(dir(&home).join("typo.toml"), "name = 'x'\nprogramm = 'x'").unwrap();
        std::fs::write(
            dir(&home).join("fetch.toml"),
            "name = 'x'\n[download]\nurl = 'http://x/y.zip'\nsha256 = 'abc'",
        )
        .unwrap();
        let all = list(&home);
        let ids: Vec<&str> = all.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["Bad Name", "fetch", "minio", "typo"]);
        assert!(all[0].error.is_some());
        assert!(all[1].error.as_deref().unwrap().contains("https"));
        assert!(all[3].error.is_some());
        let (custom, def) = find(&home, "minio").unwrap();
        assert_eq!(web(&def).as_deref(), Some("http://127.0.0.1:9001"));
        let spec = spec(&home, &custom, &def).unwrap();
        assert_eq!(spec.id, "custom-minio");
        assert!(spec.program.ends_with("services.d/bin/minio.exe"));
        assert_eq!(spec.args[3], "127.0.0.1:9000");
        assert!(spec.args[1].ends_with("custom/minio") || spec.args[1].ends_with("custom\\minio"));
        assert_eq!(spec.env, vec![("MINIO_ROOT_USER".into(), "admin".into())]);
        assert_eq!(spec.ports, vec![9000, 9001]);
        assert!(find(&home, "typo").is_err());
    }

    #[test]
    fn downloaded_programs_live_in_tools() {
        let home = crate::testutil::tempdir();
        let custom = Custom {
            id: "tool".into(),
            file: dir(&home).join("tool.toml"),
            definition: None,
            error: None,
        };
        let def = Definition {
            name: "Tool".into(),
            role: String::new(),
            program: String::new(),
            args: Vec::new(),
            ports: Vec::new(),
            web: None,
            env: BTreeMap::new(),
            restart_on_crash: true,
            download: Some(Download {
                url: "https://example.com/dl/tool.exe?x=1".into(),
                sha256: "a".repeat(64),
                program: None,
            }),
        };
        assert!(program(&home, &custom, &def).ends_with("tools/custom/tool/tool.exe"));
    }
}
