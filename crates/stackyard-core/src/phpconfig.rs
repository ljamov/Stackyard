//! PHP settings per version: the limits people change most, OPcache,
//! extensions and Xdebug, read from and written to the version's own
//! `php.ini` (see [`crate::web::php_ini_file`]). Lines are changed in
//! place, so anything else a person wrote there stays.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::RuntimeKind;
use crate::platform::Platform;
use crate::runtimes::RuntimeManager;
use crate::{Error, Result};

/// The settings shown as boxes, with what each accepts.
pub const LIMITS: &[&str] = &[
    "memory_limit",
    "upload_max_filesize",
    "post_max_size",
    "max_execution_time",
    "max_input_time",
    "max_input_vars",
    "display_errors",
];

/// The port IDEs listen on for Xdebug 3.
pub const XDEBUG_PORT: u16 = 9003;
const XDEBUG_MODES: &[&str] = &["debug", "develop", "profile", "coverage", "trace"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Limit {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Extension {
    pub name: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Xdebug {
    /// `php_xdebug.dll` is in the version's `ext` folder (Windows), or the
    /// build has it.
    pub installed: bool,
    pub on: bool,
    /// e.g. `debug`, `debug,develop`, `profile`.
    pub mode: String,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhpSettings {
    pub version: String,
    pub ini: PathBuf,
    pub limits: Vec<Limit>,
    pub opcache: bool,
    /// Extensions that come as separate files (Windows); empty when they
    /// are built in.
    pub extensions: Vec<Extension>,
    pub xdebug: Xdebug,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Change {
    Limit { key: String, value: String },
    Extension { name: String, on: bool },
    Opcache { on: bool },
    Xdebug { on: bool, mode: Option<String> },
}

struct Place {
    ini: PathBuf,
    ext: PathBuf,
}

fn place(home: &Path, version: &str) -> Result<Place> {
    let runtimes = RuntimeManager::new(home);
    let installed = runtimes
        .get(RuntimeKind::Php, version)
        .ok_or_else(|| Error::NotInstalled {
            name: "PHP".into(),
            version: version.into(),
        })?;
    let ini = crate::web::php_ini_file(home, version, &installed.path, Platform::current().os)?;
    Ok(Place {
        ini,
        ext: installed.path.join("ext"),
    })
}

pub fn read(home: &Path, version: &str) -> Result<PhpSettings> {
    let place = place(home, version)?;
    let text = read_text(&place.ini)?;
    Ok(settings(version, &place, &text))
}

pub fn apply(home: &Path, version: &str, change: Change) -> Result<PhpSettings> {
    let place = place(home, version)?;
    let text = read_text(&place.ini)?;
    let text = change_text(&text, &place, change)?;
    std::fs::write(&place.ini, &text).map_err(|source| Error::Io {
        path: place.ini.clone(),
        source,
    })?;
    Ok(settings(version, &place, &text))
}

/// Copies an Xdebug DLL the person downloaded (from xdebug.org, matching
/// this PHP version, non-thread-safe x64) into the version's `ext` folder.
pub fn add_xdebug(home: &Path, version: &str, dll: &Path) -> Result<PhpSettings> {
    let place = place(home, version)?;
    let bytes = std::fs::read(dll).map_err(|source| Error::Io {
        path: dll.to_owned(),
        source,
    })?;
    let name = dll
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !bytes.starts_with(b"MZ") || !name.ends_with(".dll") || !name.contains("xdebug") {
        return Err(Error::Php(
            "that file is not an Xdebug DLL; pick the php_xdebug….dll from xdebug.org".into(),
        ));
    }
    if name.contains("-ts-") {
        return Err(Error::Php(
            "that is the thread-safe (TS) build; Stackyard's PHP needs the NTS one".into(),
        ));
    }
    let dest = place.ext.join("php_xdebug.dll");
    std::fs::write(&dest, bytes).map_err(|source| Error::Io { path: dest, source })?;
    read(home, version)
}

fn read_text(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

fn settings(version: &str, place: &Place, text: &str) -> PhpSettings {
    let limits = LIMITS
        .iter()
        .map(|key| Limit {
            key: key.to_string(),
            value: value(text, key).unwrap_or_default(),
        })
        .collect();
    let mut extensions: Vec<Extension> = std::fs::read_dir(&place.ext)
        .map(|dir| {
            dir.flatten()
                .filter_map(|e| {
                    let file = e.file_name().to_string_lossy().to_ascii_lowercase();
                    let name = file.strip_prefix("php_")?.strip_suffix(".dll")?.to_string();
                    (!matches!(name.as_str(), "opcache" | "xdebug")).then_some(name)
                })
                .map(|name| Extension {
                    on: extension_on(text, "extension", &name),
                    name,
                })
                .collect()
        })
        .unwrap_or_default();
    extensions.sort_by(|a, b| a.name.cmp(&b.name));
    PhpSettings {
        version: version.to_string(),
        ini: place.ini.clone(),
        limits,
        opcache: value(text, "opcache.enable").is_none_or(|v| is_on(&v)),
        extensions,
        xdebug: Xdebug {
            installed: place.ext.join("php_xdebug.dll").is_file(),
            on: extension_on(text, "zend_extension", "xdebug"),
            mode: value(text, "xdebug.mode").unwrap_or_else(|| "debug".into()),
            port: value(text, "xdebug.client_port")
                .and_then(|p| p.parse().ok())
                .unwrap_or(XDEBUG_PORT),
        },
    }
}

fn change_text(text: &str, place: &Place, change: Change) -> Result<String> {
    Ok(match change {
        Change::Limit { key, value } => {
            if !LIMITS.contains(&key.as_str()) {
                return Err(Error::Php(format!("{key} can't be changed here")));
            }
            let value = value.trim();
            if !valid_limit(&key, value) {
                return Err(Error::Php(format!(
                    "{value} is not a value {key} accepts (for example 512M, 300 or -1)"
                )));
            }
            set(text, &key, value)
        }
        Change::Extension { name, on } => {
            let ok =
                !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !ok || !place.ext.join(format!("php_{name}.dll")).is_file() {
                return Err(Error::Php(format!("this PHP has no {name} extension")));
            }
            set_extension(text, "extension", &name, on)
        }
        Change::Opcache { on } => set(text, "opcache.enable", if on { "1" } else { "0" }),
        Change::Xdebug { on, mode } => {
            if on && !place.ext.join("php_xdebug.dll").is_file() {
                return Err(Error::Php("Xdebug is not added to this PHP yet".into()));
            }
            let mut text = set_extension(text, "zend_extension", "xdebug", on);
            if on {
                let mode = mode.unwrap_or_else(|| "debug".into());
                let all_known = mode.split(',').all(|m| XDEBUG_MODES.contains(&m.trim()));
                if !all_known {
                    return Err(Error::Php(format!("{mode} is not an Xdebug mode")));
                }
                text = set(&text, "xdebug.mode", &mode.replace(' ', ""));
                if value(&text, "xdebug.start_with_request").is_none() {
                    text = set(&text, "xdebug.start_with_request", "trigger");
                }
                if value(&text, "xdebug.client_port").is_none() {
                    text = set(&text, "xdebug.client_port", &XDEBUG_PORT.to_string());
                }
            }
            text
        }
    })
}

fn valid_limit(key: &str, value: &str) -> bool {
    match key {
        "display_errors" => matches!(
            value.to_ascii_lowercase().as_str(),
            "on" | "off" | "1" | "0" | "stderr"
        ),
        "max_execution_time" | "max_input_time" | "max_input_vars" => {
            value == "-1" || (!value.is_empty() && value.chars().all(|c| c.is_ascii_digit()))
        }
        _ => {
            let digits = value.trim_end_matches(['K', 'M', 'G', 'k', 'm', 'g']);
            value == "-1"
                || (!digits.is_empty()
                    && digits.chars().all(|c| c.is_ascii_digit())
                    && value.len() - digits.len() <= 1)
        }
    }
}

fn is_on(value: &str) -> bool {
    matches!(
        value.trim_matches('"').to_ascii_lowercase().as_str(),
        "1" | "on" | "true" | "yes"
    )
}

/// The key's value from its last uncommented line.
pub(crate) fn value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| {
            let (k, v) = line.trim().split_once('=')?;
            (k.trim() == key && !line.trim_start().starts_with(';'))
                .then(|| v.trim().trim_matches('"').to_string())
        })
        .next_back()
}

/// Sets `key = value` on its existing line (commented out or not), or
/// adds it at the end.
pub(crate) fn set(text: &str, key: &str, value: &str) -> String {
    let matches = |line: &str| {
        let bare = line.trim_start().trim_start_matches(';').trim_start();
        bare.split_once('=').is_some_and(|(k, _)| k.trim() == key)
    };
    let lines: Vec<&str> = text.lines().collect();
    // Prefer the line PHP reads: the last uncommented one.
    let at = lines
        .iter()
        .rposition(|l| matches(l) && !l.trim_start().starts_with(';'))
        .or_else(|| lines.iter().position(|l| matches(l)));
    let new = format!("{key} = {value}");
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    match at {
        Some(i) => out[i] = new,
        None => out.push(new),
    }
    out.join("\n") + "\n"
}

fn extension_line(line: &str, directive: &str, name: &str) -> Option<bool> {
    let trimmed = line.trim();
    let commented = trimmed.starts_with(';');
    let bare = trimmed.trim_start_matches(';').trim();
    let (k, v) = bare.split_once('=')?;
    if k.trim() != directive {
        return None;
    }
    let v = v.trim().trim_matches('"').to_ascii_lowercase();
    let file = v.rsplit(['/', '\\']).next().unwrap_or(&v);
    let base = file.strip_suffix(".dll").unwrap_or(file);
    let base = base.strip_suffix(".so").unwrap_or(base);
    let base = base.strip_prefix("php_").unwrap_or(base);
    (base == name).then_some(!commented)
}

fn extension_on(text: &str, directive: &str, name: &str) -> bool {
    text.lines()
        .filter_map(|l| extension_line(l, directive, name))
        .any(|on| on)
}

fn set_extension(text: &str, directive: &str, name: &str, on: bool) -> String {
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .filter_map(|line| match extension_line(line, directive, name) {
            Some(_) if !found && on => {
                found = true;
                Some(format!("{directive}={name}"))
            }
            // A second line for the same extension would load it twice.
            Some(_) if on => None,
            Some(true) => Some(format!(";{directive}={name}")),
            _ => Some(line.to_string()),
        })
        .collect();
    if on && !found {
        out.push(format!("{directive}={name}"));
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(dir: &Path) -> Place {
        let ext = dir.join("ext");
        std::fs::create_dir_all(&ext).unwrap();
        for name in ["curl", "intl", "xdebug", "opcache"] {
            std::fs::write(ext.join(format!("php_{name}.dll")), b"MZ").unwrap();
        }
        Place {
            ini: dir.join("php.ini"),
            ext,
        }
    }

    const INI: &str = "memory_limit = 512M\n;max_input_vars = 1000\nextension=curl\n;extension=intl\nzend_extension=opcache\n";

    #[test]
    fn reads_limits_extensions_and_xdebug() {
        let dir = crate::testutil::tempdir();
        let s = settings("8.4", &place(&dir), INI);
        assert_eq!(s.limits[0].value, "512M");
        assert_eq!(
            s.limits
                .iter()
                .find(|l| l.key == "max_input_vars")
                .unwrap()
                .value,
            ""
        );
        let names: Vec<_> = s
            .extensions
            .iter()
            .map(|e| (e.name.as_str(), e.on))
            .collect();
        assert_eq!(names, vec![("curl", true), ("intl", false)]);
        assert!(s.xdebug.installed && !s.xdebug.on);
        assert!(s.opcache);
    }

    #[test]
    fn changes_lines_in_place() {
        let dir = crate::testutil::tempdir();
        let p = place(&dir);
        let limit = |key: &str, value: &str| Change::Limit {
            key: key.into(),
            value: value.into(),
        };
        let t = change_text(INI, &p, limit("memory_limit", "1G")).unwrap();
        assert!(t.starts_with("memory_limit = 1G\n"));
        let t = change_text(&t, &p, limit("max_input_vars", "5000")).unwrap();
        assert!(t.contains("\nmax_input_vars = 5000\n"));
        assert!(change_text(&t, &p, limit("memory_limit", "lots")).is_err());
        assert!(change_text(&t, &p, limit("extension", "evil")).is_err());

        let ext = |name: &str, on| Change::Extension {
            name: name.into(),
            on,
        };
        let t = change_text(&t, &p, ext("intl", true)).unwrap();
        assert!(t.contains("\nextension=intl\n"));
        let t = change_text(&t, &p, ext("curl", false)).unwrap();
        assert!(t.contains("\n;extension=curl\n"));
        assert!(change_text(&t, &p, ext("../x", true)).is_err());

        let t = change_text(
            &t,
            &p,
            Change::Xdebug {
                on: true,
                mode: Some("debug,develop".into()),
            },
        )
        .unwrap();
        let s = settings("8.4", &p, &t);
        assert!(s.xdebug.on);
        assert_eq!(s.xdebug.mode, "debug,develop");
        assert!(t.contains("xdebug.start_with_request = trigger"));
        let t = change_text(
            &t,
            &p,
            Change::Xdebug {
                on: false,
                mode: None,
            },
        )
        .unwrap();
        assert!(!settings("8.4", &p, &t).xdebug.on);
        let t = change_text(&t, &p, Change::Opcache { on: false }).unwrap();
        assert!(!settings("8.4", &p, &t).opcache);
    }
}
