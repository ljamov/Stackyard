//! What comes in through a site's public link: every visit, as the web
//! server logged it, to watch live and send again.
//!
//! The site's web server block logs only visits that came through a link
//! (they carry `Cf-Connecting-Ip`, see [`crate::share`]), as JSON lines in
//! `logs/share/<domain>.log`; visits from this computer are left out.
//! Bodies are not logged, so a visit is sent again with its method, path
//! and headers only, which covers pages and most API reads.
//!
//! The web server keeps the file open, so clearing the list notes the time
//! instead of emptying the file.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::webhooks::{self, Reply};
use crate::{Error, Result};

/// How much of the end of the file is read.
const TAIL: u64 = 2 * 1024 * 1024;
/// Headers the web server hides, or that belong to the tunnel.
const NOT_SENT: &[&str] = &[
    "cf-connecting-ip",
    "cf-ray",
    "cf-visitor",
    "cf-ipcountry",
    "cdn-loop",
    "x-forwarded-for",
    "x-forwarded-proto",
    "authorization",
    "cookie",
];

pub fn log_file(home: &Path, domain: &str) -> PathBuf {
    home.join("logs")
        .join("share")
        .join(format!("{domain}.log"))
}

fn cleared_file(home: &Path, domain: &str) -> PathBuf {
    home.join("logs")
        .join("share")
        .join(format!("{domain}.cleared"))
}

/// The lines for the site's web server block: log visits through the link.
pub fn caddy_lines(log: &Path) -> String {
    let path = log.to_string_lossy().replace('\\', "/").replace('"', "");
    format!(
        "\t@stackyard_local not header Cf-Connecting-Ip *\n\tlog_skip @stackyard_local\n\tlog {{\n\t\toutput file \"{path}\" {{\n\t\t\troll_size 5MiB\n\t\t\troll_keep 1\n\t\t}}\n\t\tformat json\n\t}}\n"
    )
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Visit {
    /// The log's time stamp, which names the visit.
    pub id: String,
    /// Milliseconds since 1970.
    pub time: u64,
    pub method: String,
    pub uri: String,
    pub status: u16,
    pub duration_ms: f64,
    pub size: u64,
    /// The visitor's address as the tunnel gave it.
    pub ip: String,
    pub headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Line {
    ts: f64,
    #[serde(default)]
    status: u16,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    size: u64,
    request: LineRequest,
}

#[derive(Deserialize)]
struct LineRequest {
    #[serde(default)]
    method: String,
    #[serde(default)]
    uri: String,
    #[serde(default)]
    headers: BTreeMap<String, Vec<String>>,
}

fn parse(line: &str) -> Option<Visit> {
    let l: Line = serde_json::from_str(line).ok()?;
    let headers: BTreeMap<String, String> = l
        .request
        .headers
        .into_iter()
        .map(|(k, v)| (k, v.join(", ")))
        .collect();
    let ip = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("cf-connecting-ip"))
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    Some(Visit {
        id: format!("{:.6}", l.ts),
        time: (l.ts * 1000.0) as u64,
        method: l.request.method,
        uri: l.request.uri,
        status: l.status,
        duration_ms: (l.duration * 100_000.0).round() / 100.0,
        size: l.size,
        ip,
        headers,
    })
}

fn cleared_at(home: &Path, domain: &str) -> u64 {
    std::fs::read_to_string(cleared_file(home, domain))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

/// The newest visits first, at most `limit`.
pub fn visits(home: &Path, domain: &str, limit: usize) -> Vec<Visit> {
    let path = log_file(home, domain);
    let Ok(mut file) = std::fs::File::open(&path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(TAIL);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    // A read from the middle starts inside a line.
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    let after = cleared_at(home, domain);
    lines
        .iter()
        .rev()
        .filter_map(|l| parse(l))
        .filter(|v| v.time > after)
        .take(limit)
        .collect()
}

/// Empties the list (the file stays; see the module notes).
pub fn clear(home: &Path, domain: &str) -> Result<()> {
    let path = cleared_file(home, domain);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|source| Error::Io {
            path: dir.to_owned(),
            source,
        })?;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    std::fs::write(&path, now.to_string()).map_err(|source| Error::Io { path, source })
}

/// Sends the visit `id` again to the site at `url` (e.g. `https://shop.stack`),
/// with its method, path and headers.
pub fn replay(home: &Path, domain: &str, url: &str, id: &str) -> Result<Reply> {
    let visit = visits(home, domain, 5000)
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(|| Error::Shell("that visit is no longer in the list".into()))?;
    if !matches!(visit.method.as_str(), "GET" | "HEAD" | "OPTIONS") {
        return Err(Error::Shell(format!(
            "a {} visit had a body, which isn't kept, so it can't be sent again; the Webhooks screen catches whole requests",
            visit.method
        )));
    }
    let headers: Vec<(String, String)> = visit
        .headers
        .into_iter()
        .filter(|(k, _)| !NOT_SENT.contains(&k.to_ascii_lowercase().as_str()))
        .collect();
    Ok(webhooks::send(
        url,
        &visit.method,
        &visit.uri,
        &headers,
        &[],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r#"{"level":"info","ts":1764540000.123456,"logger":"http.log.access","msg":"handled request","request":{"remote_ip":"127.0.0.1","client_ip":"127.0.0.1","proto":"HTTP/1.1","method":"GET","host":"shop.stack","uri":"/cart?x=1","headers":{"Cf-Connecting-Ip":["203.0.113.9"],"User-Agent":["Mozilla/5.0"],"Cookie":["REDACTED"]}},"bytes_read":0,"user_id":"","duration":0.0123,"size":5120,"status":200,"resp_headers":{}}"#;

    #[test]
    fn reads_the_web_servers_lines_newest_first() {
        let home = crate::testutil::tempdir();
        let path = log_file(&home, "shop.stack");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let second = LINE
            .replace("1764540000.123456", "1764540001.5")
            .replace("\"GET\"", "\"POST\"")
            .replace("/cart?x=1", "/api/order");
        std::fs::write(&path, format!("{LINE}\nnot json\n{second}\n")).unwrap();
        let list = visits(&home, "shop.stack", 10);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].method, "POST");
        let v = &list[1];
        assert_eq!(v.uri, "/cart?x=1");
        assert_eq!(v.status, 200);
        assert_eq!(v.ip, "203.0.113.9");
        assert_eq!(v.duration_ms, 12.3);
        assert_eq!(v.time, 1_764_540_000_123);
        assert_eq!(visits(&home, "shop.stack", 1).len(), 1);
        // A body was not kept, so a POST can't go again.
        assert!(replay(&home, "shop.stack", "http://127.0.0.1:9", &list[0].id).is_err());

        clear(&home, "shop.stack").unwrap();
        assert!(visits(&home, "shop.stack", 10).is_empty());
        assert!(visits(&home, "other.stack", 10).is_empty());
    }

    #[test]
    fn logs_only_visits_through_the_link() {
        let lines = caddy_lines(Path::new(
            "C:\\Users\\me\\Stackyard\\logs\\share\\shop.stack.log",
        ));
        assert!(lines.contains("not header Cf-Connecting-Ip *"), "{lines}");
        assert!(lines.contains("log_skip @stackyard_local"), "{lines}");
        assert!(
            lines.contains("output file \"C:/Users/me/Stackyard/logs/share/shop.stack.log\""),
            "{lines}"
        );
        assert!(lines.contains("format json"));
    }
}
