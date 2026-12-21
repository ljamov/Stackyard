//! Remote access for Pro: while it is switched on, the app keeps a WebSocket
//! open to Stackyard Cloud (`/v1/remote/connect`), signed with the licence
//! file. The user's phone page and AI apps (remote MCP) send their requests
//! to the cloud, which passes each one down this connection; the app
//! answers and the cloud passes the answer back. Nothing listens on this
//! computer, so no port is opened and no firewall is involved.
//!
//! Messages from the cloud carry an `id` and a `kind`:
//! - `phone`: `action` and `args`, answered by the app (see `Handler`);
//! - `mcp`: one JSON-RPC message (`line`) for the AI app's `session`,
//!   answered by Stackyard's own MCP server, the same one local AI tools use,
//!   with the same allowed tools and approval cards;
//! - `mcp-end`: the AI app closed its session.
//!
//! Answers are `{"id", "ok": true, "result"}` or `{"id", "ok": false, "error"}`.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use serde::Serialize;
use serde_json::{json, Value};
use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};

use crate::{licence, mcp};

/// Answers the phone page's actions, e.g. `status` or `service_start`.
pub type Handler = Arc<dyn Fn(&str, &Value) -> Result<Value, String> + Send + Sync>;

/// What the settings card shows.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct LinkState {
    pub on: bool,
    pub connected: bool,
    /// Why the last try failed, in plain words.
    pub error: Option<String>,
    pub since: Option<String>,
}

/// The running connection, stopped when dropped.
pub struct Link {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<LinkState>>,
}

impl Link {
    pub fn state(&self) -> LinkState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

type Stream = StreamOwned<ClientConnection, TcpStream>;

const PING_EVERY: Duration = Duration::from_secs(30);
const READ_WAIT: Duration = Duration::from_millis(250);

/// Starts keeping the connection open, reconnecting after failures (from
/// 5 seconds up to 5 minutes apart). `program` is the `stackyard` program,
/// for the MCP server.
pub fn start(home: &Path, program: &Path, name: &str, version: &str, handler: Handler) -> Link {
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(LinkState {
        on: true,
        ..Default::default()
    }));
    let (home, program, name, version) = (
        home.to_owned(),
        program.to_owned(),
        name.to_string(),
        version.to_string(),
    );
    {
        let (stop, state) = (stop.clone(), state.clone());
        std::thread::spawn(move || {
            let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
            let mut wait = Duration::from_secs(5);
            while !stop.load(Ordering::Relaxed) {
                let started = Instant::now();
                let result = run_once(
                    &home, &program, &name, &version, &handler, &sessions, &stop, &state,
                );
                {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    s.connected = false;
                    s.since = None;
                    if let Err(e) = &result {
                        s.error = Some(e.clone());
                    }
                }
                // A connection that lasted a while starts the waits again.
                if started.elapsed() > Duration::from_secs(120) {
                    wait = Duration::from_secs(5);
                }
                let until = Instant::now() + wait;
                while Instant::now() < until && !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                }
                wait = (wait * 2).min(Duration::from_secs(300));
            }
        });
    }
    Link { stop, state }
}

type Sessions = Arc<Mutex<HashMap<String, Arc<Mutex<mcp::Server>>>>>;

#[allow(clippy::too_many_arguments)]
fn run_once(
    home: &Path,
    program: &Path,
    name: &str,
    version: &str,
    handler: &Handler,
    sessions: &Sessions,
    stop: &AtomicBool,
    state: &Mutex<LinkState>,
) -> Result<(), String> {
    let token =
        licence::update_token(home).ok_or("Stackyard Pro is not active on this computer")?;
    let mut ws = connect(&licence::server(), &token, name, version)?;
    {
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        s.connected = true;
        s.error = None;
        s.since = Some(licence::now_iso());
    }
    let (answers, outbox): (Sender<String>, Receiver<String>) = channel();
    let mut last_ping = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = ws.close(None);
            let _ = ws.flush();
            return Ok(());
        }
        while let Ok(text) = outbox.try_recv() {
            ws.send(Message::text(text)).map_err(plain)?;
        }
        if last_ping.elapsed() > PING_EVERY {
            // Answered by the cloud without waking the relay.
            ws.send(Message::text("ping")).map_err(plain)?;
            last_ping = Instant::now();
        }
        match ws.read() {
            Ok(Message::Text(text)) => {
                if text.as_str() == "pong" {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(text.as_str()) else {
                    continue;
                };
                let (home, program, handler, sessions, answers) = (
                    home.to_owned(),
                    program.to_owned(),
                    handler.clone(),
                    sessions.clone(),
                    answers.clone(),
                );
                // Each request on its own thread: an approval card can keep one waiting.
                std::thread::spawn(move || {
                    let answer = answer(&home, &program, &handler, &sessions, &msg);
                    let _ = answers.send(answer.to_string());
                });
            }
            Ok(Message::Close(_)) => return Err("Stackyard Cloud closed the connection".into()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(plain(e)),
        }
    }
}

fn plain(e: tungstenite::Error) -> String {
    format!("the connection to Stackyard Cloud broke: {e}")
}

fn answer(
    home: &Path,
    program: &Path,
    handler: &Handler,
    sessions: &Sessions,
    msg: &Value,
) -> Value {
    let id = msg["id"].clone();
    let result = match msg["kind"].as_str() {
        Some("phone") => handler(msg["action"].as_str().unwrap_or(""), &msg["args"]),
        Some("mcp") => Ok(mcp_line(home, program, sessions, msg)),
        Some("mcp-end") => {
            if let Some(s) = msg["session"].as_str() {
                sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(s);
            }
            Ok(Value::Null)
        }
        _ => Err("unknown request".into()),
    };
    match result {
        Ok(result) => json!({ "id": id, "ok": true, "result": result }),
        Err(error) => json!({ "id": id, "ok": false, "error": error }),
    }
}

/// One JSON-RPC message for an AI app's session; its answer as text, or
/// null for a notification.
fn mcp_line(home: &Path, program: &Path, sessions: &Sessions, msg: &Value) -> Value {
    let session = msg["session"].as_str().unwrap_or("").to_string();
    let server = {
        let mut all = sessions.lock().unwrap_or_else(|e| e.into_inner());
        // Sessions of AI apps that went away without saying so.
        if all.len() > 50 {
            all.clear();
        }
        all.entry(session)
            .or_insert_with(|| Arc::new(Mutex::new(mcp::Server::new(home, program))))
            .clone()
    };
    let line = msg["line"].as_str().unwrap_or("");
    let answer = server
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .handle_line(line);
    answer.map(Value::String).unwrap_or(Value::Null)
}

fn connect(
    server: &str,
    token: &str,
    name: &str,
    version: &str,
) -> Result<WebSocket<Stream>, String> {
    let base = server
        .strip_prefix("https://")
        .ok_or("the cloud address must start with https://")?;
    let host = base.split('/').next().unwrap_or(base).to_string();
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    let url = format!(
        "wss://{base}/v1/remote/connect?name={}&version={}",
        enc(name),
        enc(version)
    );
    let mut request = url
        .into_client_request()
        .map_err(|e| format!("bad cloud address: {e}"))?;
    request.headers_mut().insert(
        "authorization",
        format!("Licence {token}")
            .parse()
            .map_err(|_| "the licence file has characters a header can't carry".to_string())?,
    );
    let addr = (host.as_str(), 443)
        .to_socket_addrs()
        .map_err(|e| format!("could not find Stackyard Cloud ({host}): {e}"))?
        .next()
        .ok_or("Stackyard Cloud has no address")?;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(15))
        .map_err(|e| format!("could not reach Stackyard Cloud: {e}"))?;
    tcp.set_read_timeout(Some(Duration::from_secs(20))).ok();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = rustls_platform_verifier::Verifier::new(provider.clone())
        .map_err(|e| format!("could not load the system's certificates: {e}"))?;
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let name =
        ServerName::try_from(host.clone()).map_err(|_| format!("{host:?} is not a server name"))?;
    let conn =
        ClientConnection::new(Arc::new(config), name).map_err(|e| format!("TLS failed: {e}"))?;
    let stream = StreamOwned::new(conn, tcp);
    let (ws, response) = tungstenite::client(request, stream).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => {
            let body = r
                .body()
                .as_deref()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let reason = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| r.status().to_string());
            refused(&reason)
        }
        other => format!("could not connect to Stackyard Cloud: {other}"),
    })?;
    let _ = response;
    // Short reads from here on, so answers go out while waiting for requests.
    ws.get_ref()
        .get_ref()
        .set_read_timeout(Some(READ_WAIT))
        .ok();
    Ok(ws)
}

fn refused(reason: &str) -> String {
    match reason {
        "not_in_licence" => "this licence does not include remote access".into(),
        "cloud_expired" => "this licence's cloud features have ended".into(),
        other => format!("Stackyard Cloud said no: {}", licence::explain(other)),
    }
}

// ---------------------------------------------------------------------------
// The PC app's own calls: codes for phones and AI apps, and the list of them.

/// Calls the cloud with the licence file; the JSON answer.
fn call(home: &Path, path: &str, body: Option<Value>) -> crate::Result<Value> {
    use ureq::tls::{RootCerts, TlsConfig};
    let token = licence::update_token(home)
        .ok_or_else(|| crate::Error::ProNeeded("Remote access".into()))?;
    let agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let url = format!("{}{path}", licence::server());
    let auth = format!("Licence {token}");
    let fail = |e: String| crate::Error::Licence(format!("could not reach Stackyard Cloud: {e}"));
    let mut response = match body {
        Some(body) => agent
            .post(&url)
            .header("authorization", &auth)
            .header("content-type", "application/json")
            .send(body.to_string()),
        None => agent.get(&url).header("authorization", &auth).call(),
    }
    .map_err(|e| fail(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| fail(e.to_string()))?;
    let value: Value = serde_json::from_str(&text).unwrap_or_default();
    if status != 200 {
        let reason = value["error"].as_str().unwrap_or("unknown");
        return Err(crate::Error::Licence(refused(reason)));
    }
    Ok(value)
}

/// A one-time code (10 minutes) for a phone (`phone`) or an AI app (`ai`):
/// `{code, phone_url, mcp_url, expires_in}`.
pub fn new_code(home: &Path, kind: &str) -> crate::Result<Value> {
    call(home, "/v1/remote/code", Some(json!({ "kind": kind })))
}

/// Phones and AI apps let in, and whether the cloud sees this PC connected.
pub fn tokens(home: &Path) -> crate::Result<Value> {
    call(home, "/v1/remote/tokens", None)
}

pub fn revoke(home: &Path, id: &str) -> crate::Result<()> {
    call(home, "/v1/remote/revoke", Some(json!({ "id": id }))).map(|_| ())
}

/// Where remote access is switched on or off, kept beside the licence.
pub fn setting_file(home: &Path) -> PathBuf {
    home.join("remote-access.json")
}

pub fn enabled(home: &Path) -> bool {
    std::fs::read_to_string(setting_file(home))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["on"].as_bool())
        .unwrap_or(false)
}

pub fn set_enabled(home: &Path, on: bool) -> crate::Result<()> {
    let path = setting_file(home);
    std::fs::write(&path, json!({ "on": on }).to_string())
        .map_err(|source| crate::Error::Io { path, source })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_mcp_messages_per_session_and_phone_actions() {
        let home = crate::testutil::tempdir();
        let handler: Handler = Arc::new(|action, args| match action {
            "echo" => Ok(args.clone()),
            _ => Err(format!("no action {action}")),
        });
        let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
        let program = PathBuf::from("stackyard");
        let ask = |msg: Value| answer(&home, &program, &handler, &sessions, &msg);

        let a = ask(json!({ "id": "1", "kind": "phone", "action": "echo", "args": { "x": 1 } }));
        assert_eq!(a, json!({ "id": "1", "ok": true, "result": { "x": 1 } }));
        let b = ask(json!({ "id": "2", "kind": "phone", "action": "rm" }));
        assert_eq!(b["ok"], false);

        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "Claude", "version": "1" } } });
        let c = ask(json!({ "id": "3", "kind": "mcp", "session": "s1", "line": init.to_string() }));
        let text = c["result"].as_str().expect("an answer line");
        let reply: Value = serde_json::from_str(text).unwrap();
        assert_eq!(reply["id"], 1);
        assert!(reply["result"]["serverInfo"].is_object(), "{reply}");
        let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        let d = ask(json!({ "id": "4", "kind": "mcp", "session": "s1", "line": note.to_string() }));
        assert_eq!(d["result"], Value::Null);
        assert_eq!(sessions.lock().unwrap().len(), 1);
        ask(json!({ "id": "5", "kind": "mcp-end", "session": "s1" }));
        assert!(sessions.lock().unwrap().is_empty());
    }

    #[test]
    fn remembers_the_switch() {
        let home = crate::testutil::tempdir();
        assert!(!enabled(&home));
        set_enabled(&home, true).unwrap();
        assert!(enabled(&home));
    }
}
