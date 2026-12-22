//! Stackyard Pro licences.
//!
//! A licence key (`SY-XXXX-XXXX-XXXX-XXXX`) is turned into a signed licence
//! file by the licence server, for this one computer. The file is checked
//! here with the public key below, so Pro keeps working offline until the
//! file's `offline_until`; the app checks in again after `refresh_after`.
//!
//! The file format is `base64url(JSON) "." base64url(Ed25519 signature of
//! the first part)`. Only the server holds the private key.
//!
//! Builds made from this public repository contain no Pro features: this
//! module only tells the app whether a licence is active.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Ed25519 public key of the licence server, raw 32 bytes in base64url.
pub const PUBLIC_KEY: &str = "XJ93yqGBrm7XxnpjRE-Nuv4nwqsouW-zouNucZPMQ_M";

/// Where the app activates and checks licences (`STACKYARD_LICENCE_SERVER`
/// overrides it, for testing against a local server).
pub const SERVER: &str = "https://stackyard-cloud.ljamov.workers.dev";

/// Where people buy or manage a licence.
pub const BUY_URL: &str = "https://ljamov.github.io/Stackyard/#pro";

const KEY_ALPHABET: &str = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const KEY_BODY: usize = 16;

/// What a signed licence file says.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Payload {
    pub v: u32,
    pub lid: String,
    pub plan: String,
    #[serde(default)]
    pub features: Vec<String>,
    pub seats: u32,
    pub device: String,
    pub exp: Option<String>,
    pub cloud_exp: Option<String>,
    pub iat: String,
    pub refresh_after: String,
    pub offline_until: String,
}

/// What is kept on disk: the key the person typed and the latest file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stored {
    pub key: String,
    #[serde(default)]
    pub token: String,
    /// Why the server last refused a check-in (revoked, expired...).
    #[serde(default)]
    pub refused: Option<String>,
    #[serde(default)]
    pub checked_at: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// No key added.
    Free,
    /// Pro is unlocked.
    Active,
    /// The licence ran out.
    Expired,
    /// No successful check-in for too long; Pro pauses until one works.
    Offline,
    /// The server refused the key (revoked, refunded, not active here...).
    Refused,
    /// The file is damaged or made for another computer.
    Invalid,
}

/// The licence as the app shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Status {
    pub state: State,
    pub plan: Option<String>,
    /// Last four characters of the key, to recognise it.
    pub key_hint: Option<String>,
    pub expires: Option<String>,
    pub offline_until: Option<String>,
    pub refresh_after: Option<String>,
    pub features: Vec<String>,
    pub seats: Option<u32>,
    pub reason: Option<String>,
    pub checked_at: Option<String>,
    pub buy_url: &'static str,
}

impl Status {
    pub fn active(&self) -> bool {
        self.state == State::Active
    }
}

fn file(home: &Path) -> PathBuf {
    home.join("licence.json")
}

/// The 16-character body of a key, forgiving spaces, dashes, the `SY`
/// prefix and the letters O and I, or `None` if it can't be a key.
pub fn normalize_key(input: &str) -> Option<String> {
    let mut s: String = input
        .to_uppercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if let Some(rest) = s.strip_prefix("SY") {
        s = rest.to_string();
    }
    let s = s.replace('O', "0").replace('I', "1");
    (s.len() == KEY_BODY && s.chars().all(|c| KEY_ALPHABET.contains(c))).then_some(s)
}

fn pretty_key(body: &str) -> String {
    let groups: Vec<&str> = (0..KEY_BODY / 4).map(|i| &body[i * 4..i * 4 + 4]).collect();
    format!("SY-{}", groups.join("-"))
}

/// Checks a licence file's signature with `public_key` and returns what it says.
pub fn verify(token: &str, public_key: &str) -> Option<Payload> {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let (body, sig) = token.trim().split_once('.')?;
    let key: [u8; 32] = URL_SAFE_NO_PAD.decode(public_key).ok()?.try_into().ok()?;
    let sig: [u8; 64] = URL_SAFE_NO_PAD.decode(sig).ok()?.try_into().ok()?;
    let key = VerifyingKey::from_bytes(&key).ok()?;
    key.verify(body.as_bytes(), &Signature::from_bytes(&sig))
        .ok()?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).ok()?).ok()
}

fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// This computer's id as sent to the server (which stores only a hash).
/// Windows' own machine id survives reinstalling Stackyard and is not
/// copied when the data folder moves to another computer.
pub fn device_id(home: &Path) -> String {
    if let Some(id) = system_machine_id() {
        return id;
    }
    // No system id: one made up once and kept outside the data folder.
    let kept = dirs::config_dir()
        .unwrap_or_else(|| home.to_path_buf())
        .join("Stackyard")
        .join("device-id");
    if let Ok(id) = std::fs::read_to_string(&kept) {
        if !id.trim().is_empty() {
            return id.trim().to_string();
        }
    }
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(dir) = kept.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&kept, &id);
    id
}

/// The hash the server puts in licence files for this computer.
pub fn device_hash(home: &Path) -> String {
    sha256_hex(&format!("stackyard-device:{}", device_id(home)))
}

#[cfg(windows)]
fn system_machine_id() -> Option<String> {
    let mut command = std::process::Command::new("reg");
    command.args([
        "query",
        r"HKLM\SOFTWARE\Microsoft\Cryptography",
        "/v",
        "MachineGuid",
    ]);
    crate::platform::hide_console(&mut command);
    let out = command.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let guid = text
        .lines()
        .find(|l| l.contains("MachineGuid"))?
        .split_whitespace()
        .last()?
        .to_string();
    (guid.len() >= 32).then(|| format!("win:{}", guid.to_lowercase()))
}

#[cfg(not(windows))]
fn system_machine_id() -> Option<String> {
    let id = std::fs::read_to_string("/etc/machine-id").ok()?;
    let id = id.trim();
    (!id.is_empty()).then(|| format!("unix:{id}"))
}

fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "this computer".into())
}

pub fn load(home: &Path) -> Option<Stored> {
    let text = std::fs::read_to_string(file(home)).ok()?;
    serde_json::from_str(&text).ok()
}

fn save(home: &Path, stored: &Stored) -> Result<()> {
    let path = file(home);
    let text = serde_json::to_string_pretty(stored).unwrap_or_default();
    std::fs::create_dir_all(home).map_err(|source| Error::Io {
        path: home.to_path_buf(),
        source,
    })?;
    std::fs::write(&path, text).map_err(|source| Error::Io { path, source })
}

fn parse_time(text: &str) -> Option<u64> {
    // RFC 3339 / ISO 8601 in UTC as the server writes it: 2026-12-01T10:00:00.000Z
    let t = text.trim();
    let (date, time) = t.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let time = time.trim_end_matches('Z');
    let time = time.split(['+']).next()?;
    let mut parts = time.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let min: i64 = parts.next()?.parse().ok()?;
    let sec: f64 = parts.next().unwrap_or("0").parse().ok()?;
    // Days since 1970-01-01 (Howard Hinnant's civil calendar formula).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + min * 60 + sec as i64;
    u64::try_from(secs).ok()
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn now_iso() -> String {
    let secs = now_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Inverse of the formula in parse_time.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Works out the licence's state from what is stored, at time `now`.
pub fn evaluate(stored: Option<&Stored>, device_hash: &str, public_key: &str, now: u64) -> Status {
    let mut status = Status {
        state: State::Free,
        plan: None,
        key_hint: None,
        expires: None,
        offline_until: None,
        refresh_after: None,
        features: Vec::new(),
        seats: None,
        reason: None,
        checked_at: None,
        buy_url: BUY_URL,
    };
    let Some(stored) = stored else {
        return status;
    };
    if stored.key.is_empty() {
        return status;
    }
    status.key_hint = normalize_key(&stored.key).map(|k| k[KEY_BODY - 4..].to_string());
    status.checked_at = stored.checked_at.clone();
    if let Some(why) = &stored.refused {
        status.state = State::Refused;
        status.reason = Some(why.clone());
        if why == "expired" {
            status.state = State::Expired;
        }
        return status;
    }
    let Some(p) = verify(&stored.token, public_key) else {
        status.state = State::Invalid;
        status.reason =
            Some("the licence file is missing or damaged; activate the key again".into());
        return status;
    };
    status.plan = Some(p.plan.clone());
    status.expires = p.exp.clone();
    status.offline_until = Some(p.offline_until.clone());
    status.refresh_after = Some(p.refresh_after.clone());
    status.features = p.features.clone();
    status.seats = Some(p.seats);
    status.state = if p.device != device_hash {
        status.reason = Some("this licence file was made for another computer".into());
        State::Invalid
    } else if p
        .exp
        .as_deref()
        .and_then(parse_time)
        .is_some_and(|t| t <= now)
    {
        State::Expired
    } else if parse_time(&p.offline_until).is_none_or(|t| t <= now) {
        status.reason = Some("Stackyard could not reach the licence server for too long".into());
        State::Offline
    } else {
        State::Active
    };
    status
}

/// The licence on this computer.
pub fn status(home: &Path) -> Status {
    evaluate(
        load(home).as_ref(),
        &device_hash(home),
        PUBLIC_KEY,
        now_secs(),
    )
}

/// Whether Pro is unlocked, optionally for one feature. A licence file
/// listing no features unlocks all of Pro.
pub fn has(home: &Path, feature: &str) -> bool {
    let s = status(home);
    s.active() && (s.features.is_empty() || s.features.iter().any(|f| f == feature || f == "all"))
}

/// An error for a Pro feature used without an active licence.
pub fn require(home: &Path, feature: &str, what: &str) -> Result<()> {
    if has(home, feature) {
        Ok(())
    } else {
        Err(Error::ProNeeded(what.to_string()))
    }
}

/// The licence server's address (also where Pro updates come from).
pub fn server() -> String {
    std::env::var("STACKYARD_LICENCE_SERVER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| SERVER.to_string())
        .trim_end_matches('/')
        .to_string()
}

/// What the server answered.
enum Answer {
    Ok(serde_json::Value),
    Refused(String, serde_json::Value),
}

fn post(path: &str, body: serde_json::Value) -> Result<Answer> {
    use ureq::tls::{RootCerts, TlsConfig};
    let agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .user_agent(concat!("Stackyard/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent();
    let url = format!("{}{path}", server());
    let mut response = agent
        .post(&url)
        .header("content-type", "application/json")
        .send(body.to_string())
        .map_err(|e| Error::Licence(format!("could not reach the licence server: {e}")))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| Error::Licence(format!("the licence server's answer was cut off: {e}")))?;
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if status == 200 {
        return Ok(Answer::Ok(json));
    }
    let error = json["error"].as_str().unwrap_or("").to_string();
    if status >= 500 || error.is_empty() {
        return Err(Error::Licence(format!(
            "the licence server answered {status}; try again later"
        )));
    }
    Ok(Answer::Refused(error, json))
}

/// Plain words for the server's reasons.
pub fn explain(reason: &str) -> String {
    match reason {
        "invalid_key" => "this key is not known; check it was typed right".into(),
        "seats_full" => "this key is already active on all the computers it allows; remove it from one of them first".into(),
        "expired" => "this licence has run out".into(),
        "revoked" => "this licence was cancelled".into(),
        "refunded" => "this licence was refunded".into(),
        "unredeemed" => "this key has not been released yet".into(),
        "device_not_active" => "this computer was removed from the licence; activate the key again".into(),
        other => other.replace('_', " "),
    }
}

fn request(home: &Path, key: &str) -> serde_json::Value {
    serde_json::json!({
        "key": key,
        "device_id": device_id(home),
        "device_name": device_name(),
        "app_version": env!("CARGO_PKG_VERSION"),
    })
}

/// Activates `key` on this computer and saves the licence file.
pub fn activate(home: &Path, key: &str) -> Result<Status> {
    let body = normalize_key(key).ok_or_else(|| {
        Error::Licence("that doesn't look like a licence key (SY-XXXX-XXXX-XXXX-XXXX)".into())
    })?;
    let key = pretty_key(&body);
    match post("/v1/licence/activate", request(home, &key))? {
        Answer::Ok(json) => {
            let token = json["licence"].as_str().unwrap_or("").to_string();
            if verify(&token, PUBLIC_KEY).is_none() {
                return Err(Error::Licence(
                    "the licence server sent a licence this app can't check; update Stackyard"
                        .into(),
                ));
            }
            save(
                home,
                &Stored {
                    key,
                    token,
                    refused: None,
                    checked_at: Some(now_iso()),
                },
            )?;
            Ok(status(home))
        }
        Answer::Refused(reason, json) => {
            let mut text = explain(&reason);
            if let Some(devices) = json["devices"].as_array() {
                let names: Vec<&str> = devices.iter().filter_map(|d| d["name"].as_str()).collect();
                if !names.is_empty() {
                    text.push_str(&format!(" (active on: {})", names.join(", ")));
                }
            }
            Err(Error::Licence(text))
        }
    }
}

/// The regular check-in: fetches a fresh licence file when the current one
/// asks for it (or when `force`). Network trouble keeps the current file.
pub fn refresh(home: &Path, force: bool) -> Result<Status> {
    let Some(mut stored) = load(home) else {
        return Ok(status(home));
    };
    if stored.key.is_empty() {
        return Ok(status(home));
    }
    if !force {
        let due = verify(&stored.token, PUBLIC_KEY)
            .and_then(|p| parse_time(&p.refresh_after))
            .is_none_or(|t| t <= now_secs());
        if !due && stored.refused.is_none() {
            return Ok(status(home));
        }
    }
    match post("/v1/licence/validate", request(home, &stored.key))? {
        Answer::Ok(json) => {
            let token = json["licence"].as_str().unwrap_or("").to_string();
            if verify(&token, PUBLIC_KEY).is_some() {
                stored.token = token;
                stored.refused = None;
            }
        }
        Answer::Refused(reason, _) => {
            // The server is the one to say a licence ended; keep the key
            // so it can be activated again in one click.
            stored.refused = Some(reason);
            stored.token.clear();
        }
    }
    stored.checked_at = Some(now_iso());
    save(home, &stored)?;
    Ok(status(home))
}

/// The licence file to show the update server, while the licence is
/// active here: it is what lets this computer download Stackyard Pro.
pub fn update_token(home: &Path) -> Option<String> {
    if !status(home).active() {
        return None;
    }
    load(home).map(|s| s.token).filter(|t| !t.is_empty())
}

/// Frees this computer's seat and forgets the key here.
pub fn deactivate(home: &Path) -> Result<Status> {
    if let Some(stored) = load(home) {
        if !stored.key.is_empty() {
            // Offline removal still forgets the key; the seat frees itself
            // when the server sees no check-in, or from the account page.
            let _ = post("/v1/licence/deactivate", request(home, &stored.key));
        }
    }
    let path = file(home);
    if path.exists() {
        std::fs::remove_file(&path).map_err(|source| Error::Io { path, source })?;
    }
    Ok(status(home))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signer() -> (SigningKey, String) {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let public = URL_SAFE_NO_PAD.encode(key.verifying_key().to_bytes());
        (key, public)
    }

    fn token(key: &SigningKey, payload: &Payload) -> String {
        let body = URL_SAFE_NO_PAD.encode(serde_json::to_vec(payload).unwrap());
        let sig = key.sign(body.as_bytes());
        format!("{body}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes()))
    }

    fn payload(device: &str) -> Payload {
        Payload {
            v: 1,
            lid: "lic1".into(),
            plan: "pro".into(),
            features: vec![],
            seats: 2,
            device: device.into(),
            exp: None,
            cloud_exp: None,
            iat: "2026-12-01T00:00:00.000Z".into(),
            refresh_after: "2026-12-08T00:00:00.000Z".into(),
            offline_until: "2026-12-31T00:00:00.000Z".into(),
        }
    }

    fn stored(token: String) -> Stored {
        Stored {
            key: "SY-7KQ4-M2XD-9PRT-H3WC".into(),
            token,
            refused: None,
            checked_at: None,
        }
    }

    #[test]
    fn keys_are_normalized() {
        assert_eq!(
            normalize_key("sy-7kq4-m2xd-9prt-h3wc").as_deref(),
            Some("7KQ4M2XD9PRTH3WC")
        );
        assert_eq!(
            normalize_key(" 7KQ4 M2XD 9PRT H3WC ").as_deref(),
            Some("7KQ4M2XD9PRTH3WC")
        );
        assert_eq!(normalize_key("SY-7KQ4"), None);
        assert_eq!(pretty_key("7KQ4M2XD9PRTH3WC"), "SY-7KQ4-M2XD-9PRT-H3WC");
    }

    #[test]
    fn times_parse_both_ways() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-12-01T10:00:00.000Z"), Some(1_796_119_200));
        let now = now_iso();
        let back = parse_time(&now).unwrap();
        assert!(back.abs_diff(now_secs()) < 5, "{now}");
    }

    #[test]
    fn a_good_file_unlocks_pro() {
        let (key, public) = signer();
        let t = token(&key, &payload("dev1"));
        let now = parse_time("2026-12-02T00:00:00Z").unwrap();
        let s = evaluate(Some(&stored(t)), "dev1", &public, now);
        assert_eq!(s.state, State::Active);
        assert_eq!(s.key_hint.as_deref(), Some("H3WC"));
        assert_eq!(s.plan.as_deref(), Some("pro"));
    }

    #[test]
    fn tampered_or_foreign_files_do_not() {
        let (key, public) = signer();
        let now = parse_time("2026-12-02T00:00:00Z").unwrap();
        let t = token(&key, &payload("dev1"));
        assert_eq!(
            evaluate(Some(&stored(t.clone())), "dev2", &public, now).state,
            State::Invalid
        );
        let (body, sig) = t.split_once('.').unwrap();
        let mut forged = payload("dev1");
        forged.plan = "team".into();
        let forged_body = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&forged).unwrap());
        assert_ne!(body, forged_body);
        let s = evaluate(
            Some(&stored(format!("{forged_body}.{sig}"))),
            "dev1",
            &public,
            now,
        );
        assert_eq!(s.state, State::Invalid);
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let s = evaluate(
            Some(&stored(token(&other, &payload("dev1")))),
            "dev1",
            &public,
            now,
        );
        assert_eq!(s.state, State::Invalid);
    }

    #[test]
    fn expiry_and_offline_pause() {
        let (key, public) = signer();
        let mut p = payload("dev1");
        p.exp = Some("2026-12-10T00:00:00.000Z".into());
        let t = token(&key, &p);
        let at = |s: &str| parse_time(s).unwrap();
        assert_eq!(
            evaluate(
                Some(&stored(t.clone())),
                "dev1",
                &public,
                at("2026-12-09T00:00:00Z")
            )
            .state,
            State::Active
        );
        assert_eq!(
            evaluate(
                Some(&stored(t)),
                "dev1",
                &public,
                at("2026-12-11T00:00:00Z")
            )
            .state,
            State::Expired
        );
        let t = token(&key, &payload("dev1"));
        assert_eq!(
            evaluate(
                Some(&stored(t)),
                "dev1",
                &public,
                at("2027-01-02T00:00:00Z")
            )
            .state,
            State::Offline
        );
    }

    #[test]
    fn no_key_is_free_and_refusals_stick() {
        let (_, public) = signer();
        assert_eq!(evaluate(None, "dev1", &public, 0).state, State::Free);
        let mut s = stored(String::new());
        s.refused = Some("revoked".into());
        assert_eq!(evaluate(Some(&s), "dev1", &public, 0).state, State::Refused);
    }

    /// A file signed by the licence server's own code (WebCrypto Ed25519).
    #[test]
    fn files_signed_by_the_server_check_out() {
        let public = "p-okZJEVsbCRqhGe0ZzWYYKb3F2gnbk1_gSKBiA7zzo";
        let token = "eyJ2IjoxLCJsaWQiOiJ4IiwicGxhbiI6InBybyIsImZlYXR1cmVzIjpbXSwic2VhdHMiOjIsImRldmljZSI6ImQiLCJleHAiOm51bGwsImNsb3VkX2V4cCI6bnVsbCwiaWF0IjoiMjAyNi0xMi0wMVQwMDowMDowMC4wMDBaIiwicmVmcmVzaF9hZnRlciI6IjIwMjYtMTItMDhUMDA6MDA6MDAuMDAwWiIsIm9mZmxpbmVfdW50aWwiOiIyMDMwLTEyLTMxVDAwOjAwOjAwLjAwMFoifQ.lHkCSPc7uMWJR1nLVzMgLfr011DKxbrCbJx_bXfjpX-LzI5MC2gPxwTgGsbMkDMXvdxww_gJynXN7jMe3UhVCw";
        let p = verify(token, public).expect("signature checks out");
        assert_eq!(p.plan, "pro");
        assert_eq!(p.device, "d");
        assert!(verify(token, PUBLIC_KEY).is_none());
    }

    #[test]
    fn the_built_in_key_is_a_valid_point() {
        let raw = URL_SAFE_NO_PAD.decode(PUBLIC_KEY).unwrap();
        let raw: [u8; 32] = raw.try_into().unwrap();
        assert!(ed25519_dalek::VerifyingKey::from_bytes(&raw).is_ok());
    }
}
