//! Public links to a local site, for showing work to someone elsewhere.
//!
//! Uses Cloudflare's free quick tunnels: `cloudflared tunnel --url …` asks
//! trycloudflare.com for a random `https://<words>.trycloudflare.com`
//! address and passes visits to it on to this computer. No account is
//! needed. cloudflared is Cloudflare's own program (Apache 2.0), downloaded
//! from its GitHub releases the first time a link is made and checked
//! against the SHA-256 GitHub records for it.
//!
//! Quick tunnels are for testing: Cloudflare promises no uptime, and their
//! terms of use apply. Each link lasts until it is stopped, it reaches its
//! end time, or Stackyard quits.
//!
//! The other way is an SSH tunnel to localhost.run, with the `ssh` that
//! Windows already has, so nothing is downloaded. Its visits come in on a
//! port of their own, which the web server passes on to the site.
//!
//! Every visit through a link carries Cloudflare's `Cf-Connecting-Ip`
//! header (the SSH port adds it too). The site's web server block answers
//! those visits with a password prompt when the link has a password, and
//! never serves `.env` or `.git` to them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::download::Http;
use crate::install::{self, Step};
use crate::platform::{Arch, Os, Platform};
use crate::services::{github, ServiceManager};
use crate::sites::Site;
use crate::supervisor::{ProcessSpec, ProcessState, Supervisor};
use crate::web::Ports;
use crate::{Error, Result};

const REPO: &str = "cloudflare/cloudflared";
/// How long cloudflared gets to report its address.
const WAIT: Duration = Duration::from_secs(40);

pub fn dir(home: &Path) -> PathBuf {
    home.join("tools").join("cloudflared")
}

fn program_name(os: Os) -> &'static str {
    if os == Os::Windows {
        "cloudflared.exe"
    } else {
        "cloudflared"
    }
}

/// Stackyard's cloudflared, once downloaded.
pub fn program(home: &Path) -> Option<PathBuf> {
    let path = dir(home).join(program_name(Platform::current().os));
    path.is_file().then_some(path)
}

/// The installed version, e.g. `2026.10.1`.
pub fn version(home: &Path) -> Option<String> {
    program(home)?;
    install::read_receipt(&dir(home)).map(|r| r.release)
}

/// The release file for a system: a plain program, or a `.tgz` on macOS.
fn asset(platform: Platform) -> Option<&'static str> {
    Some(match (platform.os, platform.arch) {
        (Os::Windows, Arch::X64) => "cloudflared-windows-amd64.exe",
        (Os::Linux, Arch::X64) => "cloudflared-linux-amd64",
        (Os::Linux, Arch::Arm64) => "cloudflared-linux-arm64",
        (Os::Macos, Arch::X64) => "cloudflared-darwin-amd64.tgz",
        (Os::Macos, Arch::Arm64) => "cloudflared-darwin-arm64.tgz",
        _ => return None,
    })
}

/// Downloads the latest cloudflared into `tools/cloudflared`. Returns the version.
pub fn install(home: &Path, progress: &mut dyn FnMut(Step)) -> Result<String> {
    let platform = Platform::current();
    let name = asset(platform).ok_or_else(|| Error::NotOnThisSystem {
        name: "cloudflared".into(),
        system: platform.to_string(),
    })?;
    progress(Step::Resolving);
    let http = Http::new();
    let latest = github::latest(&http, REPO)?;
    let release = github::release(&latest, "cloudflared", &[name.to_string()], platform)?;
    install::install(
        &http,
        &home.join("downloads"),
        &release,
        &dir(home),
        program_name(platform.os),
        progress,
    )?;
    Ok(release.version)
}

pub fn uninstall(home: &Path) -> Result<()> {
    if dir(home).exists() {
        install::remove(&dir(home))?;
    }
    Ok(())
}

/// Which service a link goes through.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Cloudflare's quick tunnels (cloudflared is downloaded).
    #[default]
    Cloudflare,
    /// localhost.run over SSH (nothing is downloaded).
    Ssh,
}

/// A link's password, end time and service, kept in `share-links.toml` by
/// site domain while the link is up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guard {
    /// What visitors type, with the user name `guest`; empty for none.
    #[serde(default)]
    pub password: String,
    /// The password's bcrypt hash, which the web server checks.
    #[serde(default)]
    pub hash: String,
    /// When the link ends, in milliseconds since 1970; 0 for never.
    #[serde(default)]
    pub expires: u64,
    #[serde(default)]
    pub provider: Provider,
    /// The local port an SSH link's visits come in on.
    #[serde(default)]
    pub port: Option<u16>,
    /// Where the web server writes the link's visits (see
    /// [`crate::sharelog`]); filled in when the guards are read.
    #[serde(skip)]
    pub log: Option<PathBuf>,
}

pub type Guards = BTreeMap<String, Guard>;

/// The user name visitors type with a link's password.
pub const USER: &str = "guest";

fn guards_file(home: &Path) -> PathBuf {
    home.join("share-links.toml")
}

/// The guards of the links that are up, by site domain.
pub fn guards(home: &Path) -> Guards {
    let mut guards: Guards = std::fs::read_to_string(guards_file(home))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default();
    for (domain, guard) in guards.iter_mut() {
        let log = crate::sharelog::log_file(home, domain);
        if let Some(dir) = log.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        guard.log = Some(log);
    }
    guards
}

fn save_guards(home: &Path, guards: &Guards) -> Result<()> {
    let path = guards_file(home);
    if guards.is_empty() {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    let text = toml::to_string(guards).map_err(|e| Error::Shell(e.to_string()))?;
    std::fs::write(&path, text).map_err(|source| Error::Io { path, source })
}

/// Records how `domain`'s link is guarded; the web server picks it up on
/// its next start.
pub fn set_guard(home: &Path, domain: &str, guard: Guard) -> Result<()> {
    let mut all = guards(home);
    all.insert(domain.to_string(), guard);
    save_guards(home, &all)
}

/// Forgets `domain`'s guard. Returns whether there was one.
pub fn clear_guard(home: &Path, domain: &str) -> bool {
    let mut all = guards(home);
    let had = all.remove(domain).is_some();
    if had {
        let _ = save_guards(home, &all);
    }
    had
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The password as the bcrypt hash Caddy checks, made by Caddy itself.
pub fn hash_password(caddy: &Path, password: &str) -> Result<String> {
    let mut cmd = std::process::Command::new(caddy);
    cmd.args(["hash-password", "--plaintext", password]);
    crate::platform::hide_console(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| Error::Shell(format!("could not run Caddy to protect the link: {e}")))?;
    let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || !hash.starts_with('$') {
        return Err(Error::Shell(format!(
            "could not protect the link with a password: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(hash)
}

/// Lines for the start of a site's web server block while it has a link:
/// `.env` and `.git` are never served to visitors through the link, and a
/// password is asked when the link has one.
pub fn guard_lines(guard: &Guard) -> String {
    let mut out = String::from(
        "\t@stackyard_hidden {\n\t\theader Cf-Connecting-Ip *\n\t\tpath /.env* /.git /.git/* */.env* */.git/*\n\t}\n\trespond @stackyard_hidden 404\n",
    );
    if !guard.hash.is_empty() {
        out.push_str(&format!(
            "\t@stackyard_public header Cf-Connecting-Ip *\n\tbasic_auth @stackyard_public {{\n\t\t{USER} {}\n\t}}\n",
            guard.hash
        ));
    }
    if let Some(log) = &guard.log {
        out.push_str(&crate::sharelog::caddy_lines(log));
    }
    out
}

/// A web server block for each SSH link: visits on its port go on to the
/// site by name, marked as coming through a link.
pub fn caddy_blocks(guards: &Guards, sites: &[Site], ports: Ports) -> String {
    let mut out = String::new();
    for site in sites {
        let domain = site.domain();
        let Some(port) = guards.get(&domain).and_then(|g| g.port) else {
            continue;
        };
        let upstream = if site.https {
            format!(
                "https://127.0.0.1:{} {{\n\t\theader_up Host {domain}\n\t\theader_up Cf-Connecting-Ip {{remote_host}}\n\t\ttransport http {{\n\t\t\ttls_server_name {domain}\n\t\t\ttls_insecure_skip_verify\n\t\t}}\n\t}}",
                ports.https
            )
        } else {
            format!(
                "http://127.0.0.1:{} {{\n\t\theader_up Host {domain}\n\t\theader_up Cf-Connecting-Ip {{remote_host}}\n\t}}",
                ports.http
            )
        };
        out.push_str(&format!(
            "\n# Public link to {domain}\nhttp://:{port} {{\n\treverse_proxy {upstream}\n}}\n"
        ));
    }
    out
}

/// The `ssh` program: Windows' own OpenSSH, else the one on the PATH.
fn ssh_program() -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let own = PathBuf::from(root).join("System32/OpenSSH/ssh.exe");
        if own.is_file() {
            return own;
        }
    }
    PathBuf::from("ssh")
}

/// The ssh command for an SSH link: localhost.run sends visits back to
/// `port`. No key or account is used (`nokey@`).
pub fn ssh_spec(home: &Path, site: &Site, port: u16) -> ProcessSpec {
    let known = home.join("share-known-hosts");
    ProcessSpec {
        id: process_id(site),
        name: format!("Public link to {}", site.domain()),
        program: ssh_program(),
        args: vec![
            "-T".into(),
            "-o".into(),
            "StrictHostKeyChecking=accept-new".into(),
            "-o".into(),
            format!("UserKnownHostsFile={}", known.display()),
            "-o".into(),
            "ServerAliveInterval=30".into(),
            "-o".into(),
            "ExitOnForwardFailure=yes".into(),
            "-R".into(),
            format!("80:127.0.0.1:{port}"),
            "nokey@localhost.run".into(),
        ],
        env: Vec::new(),
        cwd: Some(home.to_path_buf()),
        ports: Vec::new(),
        restart_on_crash: false,
        stop_with: None,
        wake_on: None,
    }
}

/// The process id of a site's link, e.g. `share-blog`.
pub fn process_id(site: &Site) -> String {
    format!("share-{}", site.key())
}

/// The cloudflared command for a site: visits go to the local web server
/// with the site's own name, so it is served like any visit on this
/// computer.
pub fn spec(home: &Path, program: &Path, site: &Site) -> ProcessSpec {
    let ports = Ports::current(home);
    let domain = site.domain();
    let mut args: Vec<String> = vec![
        "tunnel".into(),
        // An empty settings file, so a `~/.cloudflared/config.yml` the person
        // has for their own tunnels is not picked up.
        "--config".into(),
        config_file(home).display().to_string(),
        "--no-autoupdate".into(),
        "--http-host-header".into(),
        domain.clone(),
    ];
    if site.https {
        args.extend([
            "--url".into(),
            format!("https://127.0.0.1:{}", ports.https),
            "--origin-server-name".into(),
            domain,
        ]);
        let root = ServiceManager::new(home).root_certificate();
        if root.is_file() {
            args.extend(["--origin-ca-pool".into(), root.display().to_string()]);
        } else {
            // Only the hop to this computer's own web server is unchecked.
            args.push("--no-tls-verify".into());
        }
    } else {
        args.extend(["--url".into(), format!("http://127.0.0.1:{}", ports.http)]);
    }
    ProcessSpec {
        id: process_id(site),
        name: format!("Public link to {}", site.domain()),
        program: program.to_owned(),
        args,
        env: Vec::new(),
        cwd: Some(dir(home)),
        ports: Vec::new(),
        // A new start gets a new address, which the person would not know.
        restart_on_crash: false,
        stop_with: None,
        wake_on: None,
    }
}

fn config_file(home: &Path) -> PathBuf {
    dir(home).join("empty-config.yml")
}

/// The `https://….trycloudflare.com` (or localhost.run's `….lhr.life`)
/// address in the tunnel's output.
pub fn find_url(lines: &[String]) -> Option<String> {
    lines.iter().rev().find_map(|line| {
        let start = line.find("https://")?;
        let url: String = line[start..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-'))
            .collect();
        let host = url.strip_prefix("https://")?;
        let name = host
            .strip_suffix(".trycloudflare.com")
            .or_else(|| host.strip_suffix(".lhr.life"))?;
        (!name.is_empty() && name != "api" && !name.contains('.')).then_some(url)
    })
}

/// A site's public link, while it is up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    pub site: String,
    /// `None` while the tunnel is still connecting.
    pub url: Option<String>,
    /// What visitors type (user `guest`); empty for none.
    pub password: String,
    /// When the link ends, in milliseconds since 1970; 0 for never.
    pub expires: u64,
    pub provider: Provider,
}

impl Link {
    fn new(site: &Site, url: Option<String>, guard: &Guard) -> Self {
        Link {
            site: site.domain(),
            url,
            password: guard.password.clone(),
            expires: guard.expires,
            provider: guard.provider,
        }
    }
}

/// Starts a public link for `site` and waits for its address. The guard
/// must already be recorded (see [`set_guard`]) and the web server
/// restarted with it.
pub fn start(home: &Path, supervisor: &Supervisor, site: &Site, guard: &Guard) -> Result<Link> {
    let spec = match (guard.provider, guard.port) {
        (Provider::Ssh, Some(port)) => ssh_spec(home, site, port),
        (Provider::Ssh, None) => return Err(Error::Shell("the SSH link has no port".into())),
        (Provider::Cloudflare, _) => {
            let program = program(home)
                .ok_or_else(|| Error::Shell("cloudflared is not downloaded yet".into()))?;
            let config = config_file(home);
            std::fs::write(&config, "# Stackyard's quick tunnels need no settings.\n").map_err(
                |source| Error::Io {
                    path: config.clone(),
                    source,
                },
            )?;
            spec(home, &program, site)
        }
    };
    let id = process_id(site);
    if !matches!(supervisor.state(&id), ProcessState::Running { .. }) {
        // A fresh log, so the address found is this run's.
        let _ = std::fs::remove_file(supervisor.log_path(&id));
        supervisor.start(spec)?;
    }
    let who = match guard.provider {
        Provider::Cloudflare => "Cloudflare",
        Provider::Ssh => "localhost.run",
    };
    let started = Instant::now();
    loop {
        let lines = supervisor.tail_log(&id, 200).unwrap_or_default();
        if let Some(url) = find_url(&lines) {
            return Ok(Link::new(site, Some(url), guard));
        }
        if !matches!(supervisor.state(&id), ProcessState::Running { .. }) {
            let reason = lines
                .iter()
                .rev()
                .find(|l| {
                    l.contains("ERR")
                        || l.starts_with("failed")
                        || l.contains("denied")
                        || l.contains("refused")
                })
                .cloned()
                .unwrap_or_else(|| format!("the tunnel to {who} stopped"));
            return Err(Error::Shell(format!(
                "could not make a public link: {reason}"
            )));
        }
        if started.elapsed() > WAIT {
            let _ = supervisor.stop(&id);
            return Err(Error::Shell(format!(
                "could not make a public link: {who} did not answer in time; check your internet connection and try again"
            )));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Stops a site's link. The caller restarts the web server if
/// [`clear_guard`] says the site had a guard.
pub fn stop(supervisor: &Supervisor, site: &Site) -> Result<()> {
    let id = process_id(site);
    if supervisor.state(&id) != ProcessState::Stopped {
        supervisor.stop(&id)?;
    }
    Ok(())
}

/// Every link that is up, by site domain.
pub fn links(home: &Path, supervisor: &Supervisor, sites: &[Site]) -> Vec<Link> {
    let guards = guards(home);
    sites
        .iter()
        .filter_map(|site| {
            let id = process_id(site);
            let guard = guards.get(&site.domain()).cloned().unwrap_or_default();
            matches!(supervisor.state(&id), ProcessState::Running { .. }).then(|| {
                Link::new(
                    site,
                    find_url(&supervisor.tail_log(&id, 200).unwrap_or_default()),
                    &guard,
                )
            })
        })
        .collect()
}

/// Guards whose link is no longer up, forgotten. Returns whether any was,
/// so the web server can drop their rules.
pub fn prune(home: &Path, supervisor: &Supervisor, sites: &[Site]) -> bool {
    let mut all = guards(home);
    let before = all.len();
    all.retain(|domain, _| {
        sites.iter().any(|s| {
            &s.domain() == domain
                && matches!(
                    supervisor.state(&process_id(s)),
                    ProcessState::Running { .. }
                )
        })
    });
    if all.len() == before {
        return false;
    }
    let _ = save_guards(home, &all);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::SiteRuntime;

    fn site(https: bool) -> Site {
        Site {
            name: "blog".into(),
            tld: ".stack".into(),
            path: PathBuf::from("/code/blog"),
            runtime: SiteRuntime::Static,
            https,
            dev_server: false,
            settings: Default::default(),
        }
    }

    #[test]
    fn finds_localhost_runs_address() {
        let lines = vec![
            "Connect to http://4f2a9c1be7d3.lhr.life or https://4f2a9c1be7d3.lhr.life".to_string(),
            "4f2a9c1be7d3.lhr.life tunneled with tls termination, https://4f2a9c1be7d3.lhr.life"
                .to_string(),
        ];
        assert_eq!(
            find_url(&lines).as_deref(),
            Some("https://4f2a9c1be7d3.lhr.life")
        );
        assert_eq!(
            find_url(&["https://admin.localhost.run/".to_string()]),
            None
        );
    }

    #[test]
    fn guards_hide_secrets_and_ask_a_password() {
        let open = guard_lines(&Guard::default());
        assert!(open.contains("respond @stackyard_hidden 404"), "{open}");
        assert!(
            open.contains("*/.env*") && open.contains("*/.git/*"),
            "{open}"
        );
        assert!(!open.contains("basic_auth"), "{open}");
        let locked = guard_lines(&Guard {
            hash: "$2a$14$abc".into(),
            ..Guard::default()
        });
        assert!(
            locked.contains("basic_auth @stackyard_public {\n\t\tguest $2a$14$abc"),
            "{locked}"
        );

        let mut guards = Guards::new();
        let ports = Ports {
            http: 80,
            https: 443,
        };
        assert!(caddy_blocks(&guards, &[site(true)], ports).is_empty());
        guards.insert(
            "blog.stack".into(),
            Guard {
                provider: Provider::Ssh,
                port: Some(8900),
                ..Guard::default()
            },
        );
        let block = caddy_blocks(&guards, &[site(true)], ports);
        assert!(block.contains("http://:8900 {"), "{block}");
        assert!(
            block.contains("reverse_proxy https://127.0.0.1:443"),
            "{block}"
        );
        assert!(block.contains("header_up Host blog.stack"), "{block}");
        assert!(block.contains("tls_server_name blog.stack"), "{block}");
        let plain = caddy_blocks(&guards, &[site(false)], ports);
        assert!(
            plain.contains("reverse_proxy http://127.0.0.1:80"),
            "{plain}"
        );
    }

    #[test]
    fn guards_are_kept_by_site() {
        let home = crate::testutil::tempdir();
        assert!(guards(&home).is_empty());
        let guard = Guard {
            password: "pw".into(),
            expires: 5,
            ..Guard::default()
        };
        set_guard(&home, "blog.stack", guard.clone()).unwrap();
        let read = guards(&home).get("blog.stack").cloned().unwrap();
        assert_eq!(
            Guard {
                log: None,
                ..read.clone()
            },
            guard
        );
        assert!(read.log.unwrap().ends_with("blog.stack.log"));
        assert!(clear_guard(&home, "blog.stack"));
        assert!(!clear_guard(&home, "blog.stack"));
        assert!(!guards_file(&home).exists());
    }

    #[test]
    fn finds_the_address_in_the_output() {
        let lines: Vec<String> = [
            "2026-10-17T16:57:35Z INF Requesting new quick Tunnel on trycloudflare.com...",
            "2026-10-17T16:57:36Z INF +--------------------------------------------------------------------------------------------+",
            "2026-10-17T16:57:36Z INF |  Your quick Tunnel has been created! Visit it at (it may take some time to be reachable):  |",
            "2026-10-17T16:57:36Z INF |  https://seasonal-tiger-hold-example.trycloudflare.com                                     |",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            find_url(&lines).as_deref(),
            Some("https://seasonal-tiger-hold-example.trycloudflare.com")
        );
        let failed: Vec<String> = [
            "failed to request quick Tunnel: Post \"https://api.trycloudflare.com/tunnel\": dial tcp",
            "see https://www.cloudflare.com/website-terms/",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(find_url(&failed), None);
    }

    #[test]
    fn sends_visits_to_the_local_web_server_by_name() {
        let home = crate::testutil::tempdir();
        let spec = spec(&home, Path::new("/x/cloudflared"), &site(true));
        assert_eq!(spec.id, "share-blog");
        let args = spec.args.join(" ");
        assert!(args.contains("--url https://127.0.0.1:443"), "{args}");
        assert!(args.contains("--http-host-header blog.stack"), "{args}");
        assert!(args.contains("--origin-server-name blog.stack"), "{args}");
        assert!(
            args.contains("--no-tls-verify"),
            "no certificate yet: {args}"
        );
        assert!(!spec.restart_on_crash);

        Ports::FALLBACK.save(&home).unwrap();
        let plain = super::spec(&home, Path::new("/x/cloudflared"), &site(false));
        assert!(plain.args.join(" ").contains("--url http://127.0.0.1:8080"));
    }

    #[test]
    fn has_a_download_for_the_usual_systems() {
        for (os, arch) in [
            (Os::Windows, Arch::X64),
            (Os::Linux, Arch::X64),
            (Os::Linux, Arch::Arm64),
            (Os::Macos, Arch::X64),
            (Os::Macos, Arch::Arm64),
        ] {
            assert!(asset(Platform { os, arch }).is_some());
        }
        assert_eq!(
            asset(Platform {
                os: Os::Windows,
                arch: Arch::Arm64
            }),
            None
        );
    }

    /// Downloads cloudflared for real and asks for a quick tunnel to a tiny
    /// local web server. The tunnel needs trycloudflare.com to answer, so
    /// only the download has to work; the rest is reported.
    #[test]
    #[ignore]
    fn live_share_link() {
        let home = crate::testutil::tempdir();
        let version = install(&home, &mut |_| {}).unwrap();
        println!("cloudflared {version}");
        assert!(program(&home).is_some());
        assert_eq!(super::version(&home).as_deref(), Some(version.as_str()));

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                let body = if request.contains("host: blog.stack") {
                    "hello from blog.stack"
                } else {
                    "wrong host"
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Ports {
            http: port,
            https: port,
        }
        .save(&home)
        .unwrap();
        let supervisor = Supervisor::new(home.join("logs"));
        match start(&home, &supervisor, &site(false), &Guard::default()) {
            Ok(link) => {
                let url = link.url.unwrap();
                println!("public link: {url}");
                let mut answer = None;
                for _ in 0..20 {
                    if let Ok(text) = Http::new().get_text(&url) {
                        answer = Some(text);
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                println!("answer through the link: {answer:?}");
                if let Some(text) = answer {
                    assert_eq!(text, "hello from blog.stack");
                }
                assert_eq!(links(&home, &supervisor, &[site(false)]).len(), 1);
                stop(&supervisor, &site(false)).unwrap();
            }
            Err(e) => println!("no quick tunnel from here: {e}"),
        }
    }
}
