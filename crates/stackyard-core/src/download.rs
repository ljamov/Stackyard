//! HTTPS downloads. Every file Stackyard installs is checked against a
//! SHA-256 or SHA-512 checksum published by its source before anything is
//! unpacked.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256, Sha512};
use ureq::tls::{RootCerts, TlsConfig};

use crate::{Error, Result};

/// Stands in for a SHA-256 checksum where only its kind matters.
const ANY_SHA256: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Largest index or checksum file we will read into memory.
const TEXT_LIMIT: u64 = 16 * 1024 * 1024;

pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            // The OS certificate store, so company proxies and custom CAs work.
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .user_agent(concat!("Stackyard/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self { agent }
    }

    /// Fetches a small text file such as a release index.
    pub fn get_text(&self, url: &str) -> Result<String> {
        self.get_text_as(url, None)
    }

    /// Like [`Http::get_text`], for a list that a project rewrites while it
    /// publishes (a checksum list missing the newest files for a few
    /// minutes): fetches it again, up to twice, until `ready` says it has
    /// what we need, then gives back the last answer either way.
    pub fn get_text_until(&self, url: &str, ready: impl Fn(&str) -> bool) -> Result<String> {
        let mut text = self.get_text(url)?;
        for wait in [15, 45] {
            if ready(&text) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(wait));
            text = self.get_text(url)?;
        }
        Ok(text)
    }

    /// Like [`Http::get_text`], sending `token` as a bearer token when given.
    pub fn get_text_as(&self, url: &str, token: Option<&str>) -> Result<String> {
        let fail = |e: ureq::Error| download_error(url, e);
        let mut request = self.agent.get(url);
        if let Some(token) = token {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        let mut response = request.call().map_err(fail)?;
        response
            .body_mut()
            .with_config()
            .limit(TEXT_LIMIT)
            .read_to_string()
            .map_err(fail)
    }

    /// Where `url` ends up after redirects, for sources whose stable
    /// "latest" link leads to a versioned file with its checksum next to it.
    pub fn final_url(&self, url: &str) -> Result<String> {
        use ureq::ResponseExt;
        let response = self
            .agent
            .head(url)
            .call()
            .map_err(|e| download_error(url, e))?;
        Ok(response.get_uri().to_string())
    }

    /// Downloads `url` to `dest`, checking it against `checksum`
    /// (SHA-256 or SHA-512 as hex; the length says which).
    ///
    /// Data goes to `dest` + `.part` first and is only renamed into place once
    /// the checksum matches, so `dest` is either complete and verified or absent.
    /// `progress` receives (bytes so far, total size if known).
    pub fn download(
        &self,
        url: &str,
        dest: &Path,
        checksum: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()> {
        self.fetch(url, dest, Some(checksum), progress)
    }

    /// Downloads `url` to `dest` with no checksum for the whole file, for
    /// sources that publish one per file inside it instead (WordPress
    /// plugins): the caller checks each unpacked file before using any.
    pub fn download_unverified(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()> {
        self.fetch(url, dest, None, progress)
    }

    fn fetch(
        &self,
        url: &str,
        dest: &Path,
        checksum: Option<&str>,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()> {
        let fail = |e: ureq::Error| download_error(url, e);
        let io = |source| Error::Io {
            path: dest.to_owned(),
            source,
        };
        let like = checksum.unwrap_or(ANY_SHA256);
        let mut hasher = Hasher::for_checksum(like).ok_or_else(|| Error::Download {
            url: url.to_string(),
            message: format!("{like:?} is not a SHA-1, SHA-256 or SHA-512 checksum"),
        })?;
        let mut response = self.agent.get(url).call().map_err(fail)?;
        let total = response.body().content_length();
        let mut reader = response.body_mut().as_reader();

        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let part = with_suffix(dest, ".part");
        let mut file = File::create(&part).map_err(io)?;
        let mut buf = vec![0; 64 * 1024];
        let mut done = 0u64;
        let mut last_report = Instant::now();
        progress(0, total);
        let result = loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    break Err(Error::Download {
                        url: url.to_string(),
                        message: e.to_string(),
                    })
                }
            };
            hasher.update(&buf[..n]);
            if let Err(e) = file.write_all(&buf[..n]) {
                break Err(io(e));
            }
            done += n as u64;
            if last_report.elapsed() >= Duration::from_millis(100) {
                progress(done, total);
                last_report = Instant::now();
            }
        };
        let result =
            result
                .and_then(|()| file.sync_all().map_err(io))
                .and_then(|()| match checksum {
                    Some(expected) => check_checksum(dest, expected, &hasher.finish()),
                    None => Ok(()),
                });
        drop(file);
        if let Err(e) = result {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        progress(done, total);
        std::fs::rename(&part, dest).map_err(io)
    }
}

/// Waits before asking again for the rest of a download that broke off.
#[cfg(not(test))]
const RESUME_WAITS: [Duration; 5] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(30),
];
#[cfg(test)]
const RESUME_WAITS: [Duration; 5] = [Duration::from_millis(10); 5];

/// How long one request may take to send its body: one that stalls is
/// given up and asked again from where it got to.
const RESUME_REQUEST: Duration = Duration::from_secs(120);

impl Http {
    /// Downloads `url` to `dest` and goes on where it broke off: a dropped
    /// or stalled connection asks for the rest (an HTTP range) a few times
    /// with growing waits, and what came stays in `dest` + `.part`, so a
    /// later call, after a stop or a failure, goes on from there too.
    /// `progress` gets (bytes so far, total if known) and returns `false`
    /// to stop. No checksum: the caller checks the file.
    pub fn download_resumable(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<()> {
        let io = |source| Error::Io {
            path: dest.to_owned(),
            source,
        };
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let part = with_suffix(dest, ".part");
        let mut waits = RESUME_WAITS.iter();
        loop {
            let tried = self.resume_once(url, &part, progress);
            match tried {
                Ok(()) => return std::fs::rename(&part, dest).map_err(io),
                Err(Resume::Stopped) => {
                    return Err(Error::Download {
                        url: url.to_string(),
                        message: "stopped".into(),
                    })
                }
                Err(Resume::Fatal(e)) => return Err(e),
                Err(Resume::Again(e)) => match waits.next() {
                    Some(wait) => std::thread::sleep(*wait),
                    None => return Err(e),
                },
            }
        }
    }

    fn resume_once(
        &self,
        url: &str,
        part: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> std::result::Result<(), Resume> {
        let io = |source| {
            Resume::Fatal(Error::Io {
                path: part.to_owned(),
                source,
            })
        };
        let have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        let mut request = self
            .agent
            .get(url)
            .config()
            .timeout_recv_body(Some(RESUME_REQUEST))
            .build();
        if have > 0 {
            request = request.header("Range", &format!("bytes={have}-"));
        }
        let mut response = match request.call() {
            Ok(response) => response,
            // Asked for bytes past the end: the part is the whole file.
            Err(ureq::Error::StatusCode(416)) if have > 0 => return Ok(()),
            Err(ureq::Error::StatusCode(code)) if code < 500 && code != 408 && code != 429 => {
                return Err(Resume::Fatal(download_error(
                    url,
                    ureq::Error::StatusCode(code),
                )))
            }
            Err(e) => return Err(Resume::Again(download_error(url, e))),
        };
        let partial = response.status().as_u16() == 206;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        // `bytes 100-999/1000` → 1000.
        let total = if partial {
            header("content-range")
                .and_then(|r| r.rsplit_once('/').and_then(|(_, t)| t.trim().parse().ok()))
        } else {
            header("content-length").and_then(|l| l.trim().parse().ok())
        };
        let mut file = if partial {
            std::fs::OpenOptions::new()
                .append(true)
                .open(part)
                .map_err(io)?
        } else {
            File::create(part).map_err(io)?
        };
        let mut done = if partial { have } else { 0 };
        if !progress(done, total) {
            return Err(Resume::Stopped);
        }
        let mut reader = response.body_mut().as_reader();
        let mut buf = vec![0; 64 * 1024];
        let mut last_report = Instant::now();
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    let _ = file.sync_all();
                    return Err(Resume::Again(Error::Download {
                        url: url.to_string(),
                        message: e.to_string(),
                    }));
                }
            };
            file.write_all(&buf[..n]).map_err(io)?;
            done += n as u64;
            if last_report.elapsed() >= Duration::from_millis(100) {
                last_report = Instant::now();
                if !progress(done, total) {
                    let _ = file.sync_all();
                    return Err(Resume::Stopped);
                }
            }
        }
        file.sync_all().map_err(io)?;
        if total.is_some_and(|t| done < t) {
            return Err(Resume::Again(Error::Download {
                url: url.to_string(),
                message: format!("the connection closed after {done} bytes"),
            }));
        }
        progress(done, total);
        Ok(())
    }
}

/// Why one request of [`Http::download_resumable`] ended early.
enum Resume {
    Stopped,
    /// Worth asking again for the rest.
    Again(Error),
    Fatal(Error),
}

/// SHA-256 of a file on disk, as lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String> {
    file_checksum(path, &"0".repeat(64))
}

/// A file's checksum using the same algorithm as `like` (SHA-256 or SHA-512).
pub fn file_checksum(path: &Path, like: &str) -> Result<String> {
    let io = |source| Error::Io {
        path: path.to_owned(),
        source,
    };
    let mut hasher = Hasher::for_checksum(like).ok_or_else(|| {
        io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unknown checksum type",
        ))
    })?;
    let mut file = File::open(path).map_err(io)?;
    let mut buf = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(io(e)),
        }
    }
    Ok(hasher.finish())
}

enum Hasher {
    /// Only for downloads whose publisher offers nothing stronger (WordPress).
    Sha1(sha1::Sha1),
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Hasher {
    fn for_checksum(hex: &str) -> Option<Self> {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match hex.len() {
            40 => Some(Self::Sha1(sha1::Sha1::new())),
            64 => Some(Self::Sha256(Sha256::new())),
            128 => Some(Self::Sha512(Sha512::new())),
            _ => None,
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha1(h) => h.update(data),
            Self::Sha256(h) => h.update(data),
            Self::Sha512(h) => h.update(data),
        }
    }

    fn finish(self) -> String {
        match self {
            Self::Sha1(h) => hex(&h.finalize()),
            Self::Sha256(h) => hex(&h.finalize()),
            Self::Sha512(h) => hex(&h.finalize()),
        }
    }
}

/// Finds a file's checksum in a `sha256sum`/`sha512sum`-style list
/// (`<hex>  name` or `<hex> *name`, one per line).
pub fn find_checksum(list: &str, file_name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start().trim_start_matches('*');
        (name == file_name && is_checksum(hash)).then(|| hash.to_ascii_lowercase())
    })
}

pub fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A SHA-1, SHA-256 or SHA-512 checksum in hex.
pub fn is_checksum(s: &str) -> bool {
    Hasher::for_checksum(s).is_some()
}

fn check_checksum(dest: &Path, expected: &str, actual: &str) -> Result<()> {
    if expected.eq_ignore_ascii_case(actual) {
        Ok(())
    } else {
        Err(Error::Checksum {
            file: dest
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            expected: expected.to_ascii_lowercase(),
            actual: actual.to_string(),
        })
    }
}

fn download_error(url: &str, e: ureq::Error) -> Error {
    let message = match e {
        ureq::Error::StatusCode(404) => "file not found (404)".to_string(),
        ureq::Error::StatusCode(code) => format!("server answered {code}"),
        other => other.to_string(),
    };
    Error::Download {
        url: url.to_string(),
        message,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

#[cfg(test)]
pub(crate) mod testserver {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Serves `body` to every request on a local port and returns the base URL.
    /// Paths ending in `/missing` get a 404.
    pub fn serve(body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                let _ = reader.read_line(&mut request_line);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                }
                let missing = request_line.contains("/missing ");
                let (status, payload) = if missing {
                    ("404 Not Found", &b""[..])
                } else {
                    ("200 OK", &body[..])
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(payload);
            }
        });
        format!("http://{addr}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    fn finds_checksums_in_both_list_styles() {
        let list = format!(
            "{HELLO_SHA}  node-v22.1.0-linux-x64.tar.gz\n\
             {} *php-8.4.1-nts-Win32-vs17-x64.zip\n",
            HELLO_SHA.to_uppercase()
        );
        assert_eq!(
            find_checksum(&list, "node-v22.1.0-linux-x64.tar.gz").as_deref(),
            Some(HELLO_SHA)
        );
        assert_eq!(
            find_checksum(&list, "php-8.4.1-nts-Win32-vs17-x64.zip").as_deref(),
            Some(HELLO_SHA)
        );
        assert_eq!(find_checksum(&list, "node-v22.1.0-linux-x64"), None);
        assert_eq!(find_checksum("nothex  a.zip", "a.zip"), None);
    }

    #[test]
    fn goes_on_where_a_download_broke_off() {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = b"0123456789".to_vec();
        let ranges = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen_ranges = ranges.clone();
        std::thread::spawn(move || {
            for (round, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut range = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range:") {
                        range = v.trim().to_string();
                    }
                }
                seen_ranges.lock().unwrap().push(range.clone());
                if round == 0 {
                    // Promises ten bytes, sends four, hangs up.
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123"
                    );
                    continue;
                }
                let from: usize = range
                    .trim_start_matches("bytes=")
                    .trim_end_matches('-')
                    .parse()
                    .unwrap();
                let _ = write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-9/10\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    10 - from
                );
                let _ = stream.write_all(&body[from..]);
            }
        });
        let dest = crate::testutil::tempdir().join("plugin.zip");
        let mut last = (0, None);
        Http::new()
            .download_resumable(&format!("http://{addr}/plugin.zip"), &dest, &mut |d, t| {
                last = (d, t);
                true
            })
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"0123456789");
        assert_eq!(last, (10, Some(10)));
        assert_eq!(
            *ranges.lock().unwrap(),
            vec!["".to_string(), "bytes=4-".to_string()]
        );
    }

    #[test]
    fn downloads_and_verifies() {
        let base = testserver::serve(b"hello".to_vec());
        let dir = crate::testutil::tempdir();
        let dest = dir.join("hello.txt");
        let mut seen = Vec::new();
        Http::new()
            .download(
                &format!("{base}/hello.txt"),
                &dest,
                HELLO_SHA,
                &mut |d, t| seen.push((d, t)),
            )
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello");
        assert_eq!(seen.last(), Some(&(5, Some(5))));
        assert_eq!(sha256_file(&dest).unwrap(), HELLO_SHA);
    }

    #[test]
    fn rejects_a_wrong_checksum_and_leaves_nothing_behind() {
        let base = testserver::serve(b"tampered".to_vec());
        let dir = crate::testutil::tempdir();
        let dest = dir.join("hello.txt");
        let err = Http::new()
            .download(
                &format!("{base}/hello.txt"),
                &dest,
                HELLO_SHA,
                &mut |_, _| {},
            )
            .unwrap_err();
        assert!(matches!(err, Error::Checksum { .. }), "{err}");
        assert!(!dest.exists());
        assert!(!with_suffix(&dest, ".part").exists());
    }

    #[test]
    fn verifies_sha512_too() {
        const HELLO_SHA512: &str = "9b71d224bd62f3785d96d46ad3ea3d73319bfbc2890caadae2dff72519673ca72323c3d99ba5c11d7c7acc6e14b8c5da0c4663475c2e5c3adef46f73bcdec043";
        let base = testserver::serve(b"hello".to_vec());
        let dir = crate::testutil::tempdir();
        let dest = dir.join("hello.txt");
        Http::new()
            .download(
                &format!("{base}/hello.txt"),
                &dest,
                HELLO_SHA512,
                &mut |_, _| {},
            )
            .unwrap();
        assert_eq!(file_checksum(&dest, HELLO_SHA512).unwrap(), HELLO_SHA512);
        assert_eq!(
            find_checksum(&format!("{HELLO_SHA512}  caddy.tar.gz"), "caddy.tar.gz").as_deref(),
            Some(HELLO_SHA512)
        );
        let err = Http::new()
            .download(&format!("{base}/hello.txt"), &dest, "abc", &mut |_, _| {})
            .unwrap_err();
        assert!(err.to_string().contains("not a SHA-1, SHA-256"), "{err}");
    }

    #[test]
    fn reports_missing_files() {
        let base = testserver::serve(Vec::new());
        let err = Http::new()
            .get_text(&format!("{base}/missing"))
            .unwrap_err();
        assert!(err.to_string().contains("404"), "{err}");
    }
}
