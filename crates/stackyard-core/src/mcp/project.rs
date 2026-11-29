//! MCP tools about a site's own project: its health, its files and its
//! tests. Files are read only inside the site's folder, and passwords,
//! keys and salts in them are masked before an AI tool sees them.

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::tools::{required, text, Args, Ctx};
use crate::sites::Site;
use crate::supervisor::ProcessState;

/// Biggest file read_project_file returns.
const MAX_FILE: u64 = 256 * 1024;
const MAX_ENTRIES: usize = 500;
const TEST_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Characters of test output returned (the end, where results are).
const MAX_OUTPUT: usize = 20_000;
const MASK: &str = "********";

pub(super) fn site_health(ctx: &Ctx, states: &dyn Fn(&str) -> ProcessState) -> Value {
    let checks = crate::doctor::check(ctx.home, states);
    let problems = checks
        .iter()
        .filter(|c| c.level != crate::doctor::Level::Ok)
        .count();
    json!({
        "problems": problems,
        "checks": checks,
        "note": "The user can apply the offered fixes on Home › Fix problems in Stackyard.",
    })
}

/// A path the AI tool gave, relative to the site's folder, without `..`.
fn inside(site: &Site, rel: &str) -> Result<PathBuf, String> {
    let rel = Path::new(rel.trim_start_matches(['/', '\\']));
    if rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err("give a path inside the site's folder, without ..".into());
    }
    let path = site.path.join(rel);
    // A link inside the folder could still point outside it.
    if let (Ok(real), Ok(root)) = (path.canonicalize(), site.path.canonicalize()) {
        if !real.starts_with(&root) {
            return Err("that path leads outside the site's folder".into());
        }
    }
    Ok(path)
}

pub(super) fn list_files(site: &Site, args: &Args) -> Result<Value, String> {
    let folder = text(args, "folder")?.unwrap_or("");
    let dir = inside(site, folder)?;
    let mut entries: Vec<Value> = Vec::new();
    let mut more = false;
    let read = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut all: Vec<_> = read.flatten().collect();
    all.sort_by_key(|e| e.file_name());
    for entry in all {
        if entries.len() >= MAX_ENTRIES {
            more = true;
            break;
        }
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        entries.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "folder": is_dir,
            "size": if is_dir { None } else { meta.map(|m| m.len()) },
        }));
    }
    Ok(json!({
        "site": site.domain(),
        "folder": folder,
        "entries": entries,
        "more": more,
    }))
}

pub(super) fn read_file(site: &Site, args: &Args) -> Result<Value, String> {
    let rel = required(args, "path")?;
    let path = inside(site, rel)?;
    let meta = std::fs::metadata(&path).map_err(|e| format!("{rel}: {e}"))?;
    if meta.is_dir() {
        return Err(format!("{rel} is a folder; use list_project_files"));
    }
    if meta.len() > MAX_FILE {
        return Err(format!(
            "{rel} is {} KB; files up to {} KB are read",
            meta.len() / 1024,
            MAX_FILE / 1024
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{rel} is not a text file"))?;
    let (text, masked) = mask_secrets(&text);
    Ok(json!({
        "site": site.domain(),
        "path": rel,
        "text": text,
        "masked": masked,
        "note": if masked > 0 { "Passwords, keys and salts are shown as ********." } else { "" },
    }))
}

/// The test command a project uses, from its files.
fn test_command(folder: &Path) -> Option<(String, Vec<String>)> {
    let has = |name: &str| folder.join(name).exists();
    let script = |file: &str, key: &str| {
        std::fs::read_to_string(folder.join(file))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .is_some_and(|v| v.get("scripts").and_then(|s| s.get(key)).is_some())
    };
    let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    if has("artisan") {
        Some(("php".into(), s(&["artisan", "test"])))
    } else if script("composer.json", "test") {
        Some(("composer".into(), s(&["test"])))
    } else if has("vendor/bin/phpunit") {
        Some(("php".into(), s(&["vendor/bin/phpunit"])))
    } else if has("vendor/bin/pest") {
        Some(("php".into(), s(&["vendor/bin/pest"])))
    } else if script("package.json", "test") {
        Some(("npm".into(), s(&["test", "--", "--watch=false"])))
    } else if has("pytest.ini") || has("conftest.py") || has("pyproject.toml") {
        Some(("python".into(), s(&["-m", "pytest", "-q"])))
    } else if has("go.mod") {
        Some(("go".into(), s(&["test", "./..."])))
    } else if has("manage.py") {
        Some(("python".into(), s(&["manage.py", "test"])))
    } else {
        None
    }
}

pub(super) fn run_tests(ctx: &Ctx, site: &Site) -> Result<Value, String> {
    let (program, args) = test_command(&site.path).ok_or(
        "no tests found: no artisan, composer or npm test script, phpunit, pytest or go.mod",
    )?;
    // Stackyard's own commands first on PATH, so `php` and `node` are the
    // versions this project pins.
    let shims = crate::shell::shims::bin_dir(ctx.home);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![shims];
    paths.extend(std::env::split_paths(&path));
    let joined = std::env::join_paths(paths).map_err(|e| e.to_string())?;
    let mut command = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(&program).args(&args);
        c
    } else {
        let mut c = Command::new(&program);
        c.args(&args);
        c
    };
    command
        .current_dir(&site.path)
        .env("PATH", joined)
        .env("CI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::platform::hide_console(&mut command);
    let started = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not start {program}: {e}"))?;
    let out = child.stdout.take();
    let err = child.stderr.take();
    let reader = |pipe: Option<std::process::ChildStdout>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut p) = pipe {
                let _ = std::io::Read::read_to_string(&mut p, &mut text);
            }
            text
        })
    };
    let out = reader(out);
    let err = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut p) = err {
            let _ = std::io::Read::read_to_string(&mut p, &mut text);
        }
        text
    });
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(status);
        }
        if started.elapsed() > TEST_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let mut output = out.join().unwrap_or_default();
    output.push_str(&err.join().unwrap_or_default());
    let cut = output.len() > MAX_OUTPUT;
    if cut {
        let mut start = output.len() - MAX_OUTPUT;
        while !output.is_char_boundary(start) {
            start += 1;
        }
        output = output[start..].to_string();
    }
    Ok(json!({
        "site": site.domain(),
        "command": format!("{program} {}", args.join(" ")),
        "passed": status.as_ref().is_some_and(|s| s.success()),
        "exit_code": status.and_then(|s| s.code()),
        "timed_out": status.is_none(),
        "seconds": started.elapsed().as_secs(),
        "output": mask_secrets(&output).0,
        "output_cut": cut,
    }))
}

/// Whether a setting's name says it holds a secret.
fn secret_name(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    [
        "PASSWORD", "PASSWD", "PASS", "SECRET", "TOKEN", "SALT", "PRIVATE", "API_KEY", "APIKEY",
        "_KEY", "AUTH",
    ]
    .iter()
    .any(|w| n.contains(w))
        || n == "KEY"
}

/// Masks values of secret-looking settings: `NAME=value` (.env),
/// `define( 'NAME', 'value' )` (wp-config.php) and `"name": "value"` or
/// `name: value` (JSON, YAML). Returns the text and how many were masked.
pub fn mask_secrets(text: &str) -> (String, usize) {
    let mut masked = 0;
    let lines: Vec<String> = text
        .split_inclusive('\n')
        .map(|line| match mask_line(line) {
            Some(new) => {
                masked += 1;
                new
            }
            None => line.to_string(),
        })
        .collect();
    (lines.concat(), masked)
}

fn mask_line(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
    let body = trimmed.trim_end_matches(['\r', '\n']);
    // define( 'NAME', 'value' );
    if let Some(rest) = body.strip_prefix("define") {
        let quotes: Vec<usize> = rest
            .char_indices()
            .filter(|(_, c)| *c == '\'' || *c == '"')
            .map(|(i, _)| i)
            .collect();
        if quotes.len() >= 4 {
            let name = &rest[quotes[0] + 1..quotes[1]];
            if secret_name(name) && quotes[3] > quotes[2] + 1 {
                return Some(format!(
                    "{indent}define{}{MASK}{}{ending}",
                    &rest[..=quotes[2]],
                    &rest[quotes[3]..]
                ));
            }
        }
        return None;
    }
    // NAME=value, "name": "value", name: value
    let split = body.find(['=', ':'])?;
    let name = body[..split]
        .trim()
        .trim_start_matches("export ")
        .trim_matches(['"', '\'']);
    if name.is_empty() || name.contains(char::is_whitespace) || !secret_name(name) {
        return None;
    }
    let value = body[split + 1..].trim();
    let bare = value.trim_end_matches(',').trim_matches(['"', '\'']);
    if bare.is_empty() || bare.starts_with(['{', '[']) || bare == "null" {
        return None;
    }
    let comma = if value.ends_with(',') { "," } else { "" };
    let quoted = value.starts_with('"') || value.starts_with('\'');
    let q = if quoted { &value[..1] } else { "" };
    Some(format!(
        "{indent}{}{} {q}{MASK}{q}{comma}{ending}",
        &body[..split],
        &body[split..=split]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_secrets_in_env_wp_config_and_json() {
        let env = "APP_NAME=Shop\nDB_PASSWORD=hunter2\nexport STRIPE_SECRET=sk_live_x\nDB_HOST=127.0.0.1\n";
        let (out, n) = mask_secrets(env);
        assert_eq!(n, 2);
        assert!(out.contains("APP_NAME=Shop") && out.contains("DB_HOST=127.0.0.1"));
        assert!(!out.contains("hunter2") && !out.contains("sk_live_x"));

        let wp = "define( 'DB_PASSWORD', 'p@ss' );\ndefine('AUTH_KEY', 'abc');\ndefine( 'DB_NAME', 'wp' );\n";
        let (out, n) = mask_secrets(wp);
        assert_eq!(n, 2, "{out}");
        assert!(out.contains("define( 'DB_PASSWORD', '********' );"));
        assert!(out.contains("'DB_NAME', 'wp'"));

        let json = "{\n  \"api_key\": \"xyz\",\n  \"name\": \"demo\"\n}\n";
        let (out, n) = mask_secrets(json);
        assert_eq!(n, 1);
        assert!(out.contains("\"api_key\": \"********\","));
    }

    #[test]
    fn paths_stay_inside_the_site() {
        let dir = crate::testutil::tempdir();
        let site = Site {
            name: "demo".into(),
            tld: ".stack".into(),
            path: dir.clone(),
            runtime: crate::sites::SiteRuntime::Static,
            https: true,
            dev_server: false,
            settings: Default::default(),
        };
        assert!(inside(&site, "../etc/passwd").is_err());
        assert!(inside(&site, "/wp-config.php").is_ok());
        std::fs::write(
            dir.join("composer.json"),
            r#"{"scripts":{"test":"phpunit"}}"#,
        )
        .unwrap();
        assert_eq!(test_command(&dir).unwrap().0, "composer");
    }
}
