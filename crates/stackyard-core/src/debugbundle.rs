//! One zip to attach to a bug report: Stackyard's version and the
//! computer's system, the problem check, what each service is doing, the
//! settings, and the end of every log. Passwords, tokens and keys are
//! blanked out and the user's home folder is written as `~`, so the file
//! can be shared as it is. Nothing is sent anywhere; the user attaches it.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::doctor::{Check, Level};
use crate::platform::Platform;
use crate::{logs, Error, Result};

/// How many of the last lines of each log go in.
const LOG_LINES: usize = 400;

/// What the caller adds: the app's version, how each service is doing
/// (`("caddy", "running")`), the problem check, and the app's own log.
pub struct Extra<'a> {
    pub version: &'a str,
    pub services: Vec<(String, String)>,
    pub checks: &'a [Check],
    pub app_log: Option<PathBuf>,
}

/// Words that mark a value as secret, in `key=value`, `key: value` and
/// `"key": "value"` forms.
const SECRET_KEYS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "pass",
    "secret",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "authorization",
    "auth",
    "private_key",
    "access_key",
    "client_secret",
    "cookie",
];

/// `line` with secrets blanked out and the home folder written as `~`.
pub fn scrub(line: &str, home_dirs: &[String]) -> String {
    let mut out = line.to_string();
    for home in home_dirs {
        if home.len() > 3 {
            out = replace_ignore_case(&out, home, "~");
        }
    }
    out = hide_url_passwords(&out);
    hide_key_values(&out)
}

fn replace_ignore_case(text: &str, find: &str, with: &str) -> String {
    let lower = text.to_lowercase();
    let needle = find.to_lowercase();
    // Lowercasing can change byte lengths outside ASCII; then match exactly.
    if lower.len() != text.len() || needle.len() != find.len() {
        return text.replace(find, with);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + i]);
        out.push_str(with);
        at += i + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// `scheme://user:password@host` becomes `scheme://user:***@host`.
fn hide_url_passwords(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || c == '/' || c == '"' || c == '\'')
            .unwrap_or(tail.len());
        let authority = &tail[..end];
        match (authority.rfind('@'), authority.find(':')) {
            (Some(at), Some(colon)) if colon < at => {
                out.push_str(&authority[..colon + 1]);
                out.push_str("***");
                out.push_str(&authority[at..]);
            }
            _ => out.push_str(authority),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// The value after a secret-sounding key becomes `***`.
fn hide_key_values(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    for key in SECRET_KEYS {
        let mut from = 0;
        while let Some(i) = lower[from..].find(key) {
            let start = from + i;
            from = start + key.len();
            // A whole word: `pass` must not match inside `passive`.
            let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let mut j = start + key.len();
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let word = &lower[start..j];
            let after_ok = word == *key
                || word.ends_with("password")
                || word.ends_with("token")
                || word.ends_with("secret");
            if !before_ok || !after_ok {
                continue;
            }
            // Skip `"`, spaces, then one `=` or `:`, then spaces and a quote.
            while j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'' || bytes[j] == b' ') {
                j += 1;
            }
            if j >= bytes.len() || !(bytes[j] == b'=' || bytes[j] == b':') {
                continue;
            }
            j += 1;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let quote = bytes.get(j).copied().filter(|b| *b == b'"' || *b == b'\'');
            if quote.is_some() {
                j += 1;
            }
            let value_start = j;
            while j < bytes.len() {
                let b = bytes[j];
                let stop = match quote {
                    Some(q) => b == q,
                    // `Authorization: Bearer abc` hides both words.
                    None if word == "authorization" => b == b',' || b == b';',
                    None => b.is_ascii_whitespace() || b == b',' || b == b';' || b == b'&',
                };
                if stop {
                    break;
                }
                j += 1;
            }
            if j > value_start {
                hidden.push((value_start, j));
            }
        }
    }
    if hidden.is_empty() {
        return text.to_string();
    }
    hidden.sort();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (a, b) in hidden {
        if a < at {
            continue;
        }
        out.push_str(&text[at..a]);
        out.push_str("***");
        at = b;
    }
    out.push_str(&text[at..]);
    out
}

/// The home folder as it may appear in logs, both slash ways.
fn home_dirs() -> Vec<String> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let text = home.to_string_lossy().into_owned();
    let mut out = vec![
        text.clone(),
        text.replace('\\', "/"),
        text.replace('\\', "\\\\"),
    ];
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out.dedup();
    out
}

fn about(extra: &Extra) -> String {
    let level = |l: Level| match l {
        Level::Ok => "ok  ",
        Level::Warn => "warn",
        Level::Fail => "FAIL",
    };
    let mut s = format!(
        "Stackyard {}\nSystem: {} ({})\nMade: {} ms since 1970\n\nServices\n",
        extra.version,
        std::env::consts::OS,
        Platform::current(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    for (id, state) in &extra.services {
        s.push_str(&format!("  {id}: {state}\n"));
    }
    s.push_str("\nProblem check\n");
    for c in extra.checks {
        s.push_str(&format!("  [{}] {}: {}", level(c.level), c.area, c.title));
        if !c.detail.is_empty() {
            s.push_str(&format!(" ({})", c.detail.replace('\n', " ")));
        }
        s.push('\n');
    }
    s
}

/// The last `n` lines of a text file.
fn tail(path: &Path, n: usize) -> Vec<String> {
    crate::supervisor::tail_file(path, n).unwrap_or_default()
}

/// Where bundles go: the Downloads folder, else the data home.
pub fn default_dir(home: &Path) -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| home.to_owned())
}

/// Writes the bundle into `dir` as `stackyard-debug-<time>.zip`.
pub fn write(home: &Path, dir: &Path, extra: &Extra) -> Result<PathBuf> {
    let homes = home_dirs();
    let clean = |lines: &[String]| -> String {
        let mut s = String::new();
        for l in lines {
            s.push_str(&scrub(l, &homes));
            s.push('\n');
        }
        s
    };
    std::fs::create_dir_all(dir).map_err(|source| Error::Io {
        path: dir.to_owned(),
        source,
    })?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("stackyard-debug-{stamp}.zip"));
    let io = |source: std::io::Error| Error::Io {
        path: path.clone(),
        source,
    };
    let file = std::fs::File::create(&path).map_err(io)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut add = |name: &str, text: &str| -> Result<()> {
        zip.start_file(name, options)
            .map_err(|e| io(std::io::Error::other(e.to_string())))?;
        zip.write_all(text.as_bytes()).map_err(io)
    };
    add("about.txt", &clean(&[about(extra)]))?;
    let settings = home.join("settings.toml");
    if let Ok(text) = std::fs::read_to_string(&settings) {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        add("settings.toml", &clean(&lines))?;
    }
    for log in logs::list(home) {
        if let Ok(chunk) = logs::read(home, &log.id, None, LOG_LINES) {
            add(&format!("logs/{}.log", log.id), &clean(&chunk.lines))?;
        }
    }
    if let Some(app_log) = &extra.app_log {
        add("logs/stackyard-app.log", &clean(&tail(app_log, LOG_LINES)))?;
    }
    zip.finish()
        .map_err(|e| io(std::io::Error::other(e.to_string())))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets() {
        let homes = vec!["C:\\Users\\Ana".to_string()];
        let s = |l: &str| scrub(l, &homes);
        assert_eq!(s("password=hunter2 next"), "password=*** next");
        assert_eq!(s("DB_PASSWORD: \"x y\" ok"), "DB_PASSWORD: \"***\" ok");
        assert_eq!(
            s(r#"{"api_key": "abc", "a": 1}"#),
            r#"{"api_key": "***", "a": 1}"#
        );
        assert_eq!(s("Authorization: Bearer abc.def"), "Authorization: ***");
        assert_eq!(
            s("mysql://root:pw@127.0.0.1/shop"),
            "mysql://root:***@127.0.0.1/shop"
        );
        assert_eq!(s("ssh://example.com:22/x"), "ssh://example.com:22/x");
        assert_eq!(s("opened c:\\users\\ana\\Sites\\a"), "opened ~\\Sites\\a");
        assert_eq!(s("passive mode on"), "passive mode on");
        assert_eq!(s("token expired"), "token expired");
    }

    #[test]
    fn writes_a_zip() {
        let home = crate::testutil::tempdir();
        std::fs::write(home.join("settings.toml"), "token = \"abc\"\n").unwrap();
        let out = home.join("out");
        let path = write(
            &home,
            &out,
            &Extra {
                version: "1.2.3",
                services: vec![("caddy".into(), "running".into())],
                checks: &[],
                app_log: None,
            },
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("settings.toml").unwrap(), &mut text)
            .unwrap();
        assert_eq!(text, "token = \"***\"\n");
        let mut about = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("about.txt").unwrap(), &mut about).unwrap();
        assert!(about.contains("Stackyard 1.2.3") && about.contains("caddy: running"));
    }
}
