//! A webhook inspector: a small catcher on this computer that keeps every
//! request sent to it (payment providers, Git hosts, form services), so
//! you can read what came in, pass it on to a site and send it again.
//!
//! The catcher runs only while it is switched on. It listens on
//! `127.0.0.1` and keeps the last [`KEEP`] requests in
//! `webhooks/requests.json`. With a forward address, each request is sent
//! on to it (`https://shop.stack` + the request's path) and the site's
//! answer goes back to the sender, so the site sees it as the real thing.
//! For senders on the internet, the catcher can get a public address
//! through the same quick tunnel as share links.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// How many requests are kept.
pub const KEEP: usize = 100;
/// Bodies longer than this are cut when kept (and refused above [`MAX_BODY`]).
const KEEP_BODY: usize = 256 * 1024;
const MAX_BODY: usize = 8 * 1024 * 1024;
/// The catcher's port, unless it is taken.
pub const PORT: u16 = 8787;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    /// The answer's body, cut to [`KEEP_BODY`].
    pub body: String,
    /// Why there is no answer, when forwarding failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Hook {
    pub id: u64,
    /// Milliseconds since 1970.
    pub at: u64,
    pub method: String,
    /// The path with its query, e.g. `/stripe?x=1`.
    pub path: String,
    pub headers: Vec<(String, String)>,
    /// The body as text (bytes that are not UTF-8 are replaced).
    pub body: String,
    /// The body's full size in bytes, before any cut.
    pub size: usize,
    /// The forward address's answer, when there was one.
    pub reply: Option<Reply>,
}

/// The catcher's settings, kept in `webhooks/settings.toml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookSettings {
    /// Where requests are passed on, e.g. `https://shop.stack`; empty for
    /// nowhere (the catcher answers `200 OK`).
    #[serde(default)]
    pub forward: String,
}

pub fn dir(home: &Path) -> PathBuf {
    home.join("webhooks")
}

fn requests_file(home: &Path) -> PathBuf {
    dir(home).join("requests.json")
}

fn settings_file(home: &Path) -> PathBuf {
    dir(home).join("settings.toml")
}

pub fn settings(home: &Path) -> HookSettings {
    std::fs::read_to_string(settings_file(home))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

/// Saves the forward address; only `http://` and `https://` addresses.
pub fn save_settings(home: &Path, settings: &HookSettings) -> Result<()> {
    let forward = settings.forward.trim();
    if !forward.is_empty() && !(forward.starts_with("http://") || forward.starts_with("https://")) {
        return Err(Error::Shell(
            "the forward address must start with http:// or https://".into(),
        ));
    }
    let path = settings_file(home);
    std::fs::create_dir_all(dir(home)).map_err(|source| Error::Io {
        path: dir(home),
        source,
    })?;
    let text = toml::to_string(&HookSettings {
        forward: forward.trim_end_matches('/').to_string(),
    })
    .map_err(|e| Error::Shell(e.to_string()))?;
    std::fs::write(&path, text).map_err(|source| Error::Io { path, source })
}

/// The kept requests, newest first.
pub fn requests(home: &Path) -> Vec<Hook> {
    std::fs::read_to_string(requests_file(home))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_requests(home: &Path, hooks: &VecDeque<Hook>) {
    let _ = std::fs::create_dir_all(dir(home));
    if let Ok(text) = serde_json::to_string(hooks) {
        let _ = std::fs::write(requests_file(home), text);
    }
}

pub fn clear(home: &Path) {
    let _ = std::fs::remove_file(requests_file(home));
}

/// A running catcher. Dropping it does not stop it; call [`Catcher::stop`].
pub struct Catcher {
    pub port: u16,
    stop: Arc<AtomicBool>,
}

impl Catcher {
    /// Starts listening on `127.0.0.1`, on [`PORT`] or the next free port.
    /// `changed` is called after each request is kept.
    pub fn start(home: &Path, changed: impl Fn() + Send + Sync + 'static) -> Result<Catcher> {
        let listener = (PORT..PORT + 20)
            .find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
            .ok_or_else(|| Error::Shell("no free port for the webhook catcher".into()))?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::Shell(e.to_string()))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| Error::Shell(e.to_string()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Shared {
            home: home.to_path_buf(),
            hooks: Mutex::new(requests(home).into_iter().collect()),
            changed: Box::new(changed),
        });
        let flag = stop.clone();
        std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let state = state.clone();
                        std::thread::spawn(move || {
                            let _ = serve(stream, &state);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(200)),
                }
            }
        });
        Ok(Catcher { port, stop })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Shared {
    home: PathBuf,
    hooks: Mutex<VecDeque<Hook>>,
    changed: Box<dyn Fn() + Send + Sync>,
}

/// A request as read off the wire.
struct Incoming {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> std::io::Result<Incoming> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    if method.is_empty() {
        return Err(std::io::Error::other("empty request"));
    }
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
        if headers.len() > 200 {
            return Err(std::io::Error::other("too many headers"));
        }
    }
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    let mut body = Vec::new();
    if header("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size)?;
            let size = usize::from_str_radix(size.trim().split(';').next().unwrap_or("0"), 16)
                .map_err(std::io::Error::other)?;
            if size == 0 || body.len() + size > MAX_BODY {
                break;
            }
            let mut chunk = vec![0; size];
            reader.read_exact(&mut chunk)?;
            body.extend_from_slice(&chunk);
            let mut end = String::new();
            reader.read_line(&mut end)?;
        }
    } else if let Some(len) = header("content-length").and_then(|v| v.parse::<usize>().ok()) {
        if len > MAX_BODY {
            return Err(std::io::Error::other("body too large"));
        }
        body = vec![0; len];
        reader.read_exact(&mut body)?;
    }
    Ok(Incoming {
        method,
        path,
        headers,
        body,
    })
}

fn serve(mut stream: TcpStream, state: &Shared) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let incoming = read_request(&stream)?;
    let forward = settings(&state.home).forward;
    let reply = (!forward.is_empty()).then(|| {
        send(
            &forward,
            &incoming.method,
            &incoming.path,
            &incoming.headers,
            &incoming.body,
        )
    });
    let id = {
        let mut hooks = state.hooks.lock().unwrap_or_else(|e| e.into_inner());
        let id = hooks.front().map_or(1, |h| h.id + 1);
        hooks.push_front(Hook {
            id,
            at: crate::share::now_ms(),
            method: incoming.method,
            path: incoming.path,
            headers: incoming.headers,
            body: text(&incoming.body),
            size: incoming.body.len(),
            reply: reply.clone(),
        });
        hooks.truncate(KEEP);
        save_requests(&state.home, &hooks);
        id
    };
    (state.changed)();
    let (status, body) = match &reply {
        Some(Reply {
            status,
            body,
            error: None,
        }) => (*status, body.clone()),
        Some(Reply { error: Some(e), .. }) => {
            (502, format!("Stackyard could not pass this on: {e}"))
        }
        None => (200, format!("Stackyard kept request #{id}.")),
    };
    let reason = if status < 400 { "OK" } else { "Error" };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    let _ = stream.shutdown(Shutdown::Both);
    Ok(())
}

fn text(bytes: &[u8]) -> String {
    let cut = &bytes[..bytes.len().min(KEEP_BODY)];
    String::from_utf8_lossy(cut).into_owned()
}

/// Headers that belong to the hop, not the request, and are not passed on.
fn hop_header(name: &str) -> bool {
    [
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "keep-alive",
        "accept-encoding",
    ]
    .iter()
    .any(|h| name.eq_ignore_ascii_case(h))
}

/// Sends a request on to `base` + `path` and returns the answer.
pub(crate) fn send(
    base: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Reply {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let method = match method.parse::<ureq::http::Method>() {
        Ok(m) => m,
        Err(_) => {
            return Reply {
                status: 0,
                body: String::new(),
                error: Some(format!("{method} is not a method Stackyard can send")),
            }
        }
    };
    let mut request = ureq::http::Request::builder().method(method).uri(&url);
    for (k, v) in headers.iter().filter(|(k, _)| !hop_header(k)) {
        request = request.header(k, v);
    }
    let request = match request.body(body.to_vec()) {
        Ok(r) => r,
        Err(e) => {
            return Reply {
                status: 0,
                body: String::new(),
                error: Some(e.to_string()),
            }
        }
    };
    match agent.run(request) {
        Ok(mut response) => {
            let status = response.status().as_u16();
            let body = response
                .body_mut()
                .with_config()
                .limit(KEEP_BODY as u64)
                .read_to_string()
                .unwrap_or_default();
            Reply {
                status,
                body,
                error: None,
            }
        }
        Err(e) => Reply {
            status: 0,
            body: String::new(),
            error: Some(e.to_string()),
        },
    }
}

/// Sends a kept request again to the forward address (or `to`), records
/// the new answer and returns it.
pub fn replay(home: &Path, id: u64, to: Option<&str>) -> Result<Reply> {
    let forward = to
        .map(str::to_string)
        .unwrap_or_else(|| settings(home).forward);
    if forward.is_empty() {
        return Err(Error::Shell(
            "set a forward address first, e.g. https://shop.stack".into(),
        ));
    }
    let mut hooks: VecDeque<Hook> = requests(home).into_iter().collect();
    let hook = hooks
        .iter_mut()
        .find(|h| h.id == id)
        .ok_or_else(|| Error::Shell(format!("no request #{id}")))?;
    if hook.size > hook.body.len() {
        return Err(Error::Shell(
            "this request's body was too large to keep whole, so it can't be sent again".into(),
        ));
    }
    let reply = send(
        &forward,
        &hook.method,
        &hook.path,
        &hook.headers,
        hook.body.as_bytes(),
    );
    hook.reply = Some(reply.clone());
    save_requests(home, &hooks);
    Ok(reply)
}

/// A tunnel for the catcher's public address: cloudflared to the port.
pub fn tunnel_spec(home: &Path, cloudflared: &Path, port: u16) -> crate::supervisor::ProcessSpec {
    crate::supervisor::ProcessSpec {
        id: TUNNEL_ID.into(),
        name: "Public address for webhooks".into(),
        program: cloudflared.to_owned(),
        args: vec![
            "tunnel".into(),
            "--no-autoupdate".into(),
            "--url".into(),
            format!("http://127.0.0.1:{port}"),
        ],
        env: Vec::new(),
        cwd: Some(dir(home)),
        ports: Vec::new(),
        restart_on_crash: false,
        stop_with: None,
        wake_on: None,
    }
}

pub const TUNNEL_ID: &str = "share-webhooks";

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn post(port: u16, raw: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn keeps_requests_and_answers() {
        let home = crate::testutil::tempdir();
        let seen = Arc::new(AtomicUsize::new(0));
        let count = seen.clone();
        let catcher = Catcher::start(&home, move || {
            count.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        let answer = post(
            catcher.port,
            "POST /stripe?x=1 HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"a\":true}\n",
        );
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        let chunked = post(
            catcher.port,
            "PUT /git HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
        );
        assert!(chunked.contains("request #2"), "{chunked}");
        catcher.stop();
        let kept = requests(&home);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].body, "abcde");
        assert_eq!(kept[0].method, "PUT");
        assert_eq!(kept[1].path, "/stripe?x=1");
        assert_eq!(kept[1].body, "{\"a\":true}\n");
        assert!(kept[1]
            .headers
            .contains(&("Content-Type".into(), "application/json".into())));
        assert_eq!(seen.load(Ordering::Relaxed), 2);
        assert!(replay(&home, 1, None).is_err());
        clear(&home);
        assert!(requests(&home).is_empty());
    }

    #[test]
    fn passes_requests_on_and_sends_them_again() {
        let site = crate::testutil::tempdir();
        let target = Catcher::start(&site, || {}).unwrap();
        let home = crate::testutil::tempdir();
        save_settings(
            &home,
            &HookSettings {
                forward: format!("http://127.0.0.1:{}", target.port),
            },
        )
        .unwrap();
        let catcher = Catcher::start(&home, || {}).unwrap();
        let answer = post(
            catcher.port,
            "POST /hook HTTP/1.1\r\nX-Sig: abc\r\nContent-Length: 2\r\n\r\nhi",
        );
        assert!(answer.contains("Stackyard kept request #1"), "{answer}");
        let kept = requests(&home);
        assert_eq!(kept[0].reply.as_ref().map(|r| r.status), Some(200));
        let at_site = requests(&site);
        assert_eq!(at_site[0].path, "/hook");
        assert_eq!(at_site[0].body, "hi");
        assert!(at_site[0]
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-sig") && v == "abc"));
        let again = replay(&home, 1, None).unwrap();
        assert_eq!(again.status, 200);
        assert_eq!(requests(&site).len(), 2);
        catcher.stop();
        target.stop();
    }

    #[test]
    fn forward_addresses_are_web_addresses() {
        let home = crate::testutil::tempdir();
        assert!(save_settings(
            &home,
            &HookSettings {
                forward: "file:///etc".into()
            }
        )
        .is_err());
        save_settings(
            &home,
            &HookSettings {
                forward: "https://shop.stack/".into(),
            },
        )
        .unwrap();
        assert_eq!(settings(&home).forward, "https://shop.stack");
    }
}
