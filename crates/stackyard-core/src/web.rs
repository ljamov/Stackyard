//! What serves each site: the web server's site list, and one PHP process
//! per PHP version in use.
//!
//! - PHP sites go through FastCGI: `php-fpm` on macOS and Linux, `php-cgi`
//!   on Windows (the official Windows builds have no php-fpm).
//! - Node sites are proxied to the app's own dev server, which Stackyard
//!   runs itself for sites made from a starter (`npm run dev`).
//! - Python, Go and Java sites are proxied to the app's server, which
//!   Stackyard always runs ([`crate::apps`]).
//! - Static sites are served straight from the folder.
//!
//! Every site also answers on `<name>.localhost`, which browsers send to
//! this computer on their own, so sites work before local domains are set up.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::{self, RuntimeKind};
use crate::detect::{self, Needs};
use crate::platform::{self, Os};
use crate::projects::{Category, ProjectKind};
use crate::runtimes::RuntimeManager;
use crate::services::{slash, write_config};
use crate::settings::{read_toml, write_toml, Settings};
use crate::shell::pins;
use crate::sites::{Site, SiteRuntime, SiteStore};
use crate::supervisor::ProcessSpec;
use crate::{domain, ports, Error, Result};

/// The web server's ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ports {
    pub http: u16,
    pub https: u16,
}

impl Ports {
    pub const STANDARD: Ports = Ports {
        http: 80,
        https: 443,
    };
    /// Used when the standard ports are taken or not allowed (Linux keeps
    /// ports below 1024 for administrators until system setup lowers that).
    pub const FALLBACK: Ports = Ports {
        http: 8080,
        https: 8443,
    };

    /// The standard ports when this computer lets Stackyard use them.
    /// Only meaningful while the web server is stopped.
    pub fn choose() -> Ports {
        let free = |p: &Ports| ports::is_free(p.http) && ports::is_free(p.https);
        std::iter::once(Ports::STANDARD)
            .chain((0..20).map(|n| Ports {
                http: Ports::FALLBACK.http + n,
                https: Ports::FALLBACK.https + n,
            }))
            .find(free)
            .unwrap_or(Ports::FALLBACK)
    }

    /// The ports the web server last started with, saved by [`Ports::save`].
    pub fn current(home: &Path) -> Ports {
        read_toml(&ports_file(home))
            .ok()
            .flatten()
            .unwrap_or(Ports::STANDARD)
    }

    pub fn save(self, home: &Path) -> Result<()> {
        write_toml(&ports_file(home), &self)
    }

    /// `https://myapp.stack`, with the port only when it is not the usual one.
    pub fn url(self, domain: &str, https: bool) -> String {
        let (scheme, port, usual) = if https {
            ("https", self.https, 443)
        } else {
            ("http", self.http, 80)
        };
        if port == usual {
            format!("{scheme}://{domain}")
        } else {
            format!("{scheme}://{domain}:{port}")
        }
    }
}

fn ports_file(home: &Path) -> PathBuf {
    home.join("config").join("caddy").join("ports.toml")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum Backend {
    Php {
        version: String,
        /// The FastCGI port of that version's PHP process.
        port: u16,
        installed: bool,
    },
    Node {
        version: String,
        /// The app's dev server.
        port: u16,
    },
    /// A Python, Go or Java app's own server.
    App {
        runtime: RuntimeKind,
        version: String,
        port: u16,
    },
    Static,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServedSite {
    #[serde(flatten)]
    pub site: Site,
    /// Found in a parked folder rather than added by hand.
    pub parked: bool,
    pub framework: Option<&'static str>,
    /// The folder the web server serves.
    pub root: PathBuf,
    pub backend: Backend,
}

impl ServedSite {
    pub fn domain(&self) -> String {
        self.site.domain()
    }

    /// The `.localhost` name that works without any system setup.
    pub fn localhost(&self) -> String {
        format!("{}.localhost", self.site.key())
    }
}

/// Whether `url` is a page on this computer: `127.0.0.1`, `localhost`, a
/// `.localhost` name or a name under one of `endings` (e.g. `.stack`), over
/// http or https, with nothing in it a shell or browser could misread.
pub fn is_local_url(url: &str, endings: &[String]) -> bool {
    let safe = url
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b":/.-_?=&%#".contains(&b));
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = host_port.split_once(':').unwrap_or((host_port, ""));
    let host = host.to_ascii_lowercase();
    let port_ok = port.is_empty() || port.parse::<u16>().is_ok();
    let local = host == "127.0.0.1"
        || host == "localhost"
        || host.ends_with(".localhost")
        || endings.iter().any(|e| {
            let e = e.trim_start_matches('.').to_ascii_lowercase();
            !e.is_empty() && host.ends_with(&format!(".{e}"))
        });
    safe && port_ok && local
}

/// The FastCGI port for a PHP version: 8.4 → 9084.
pub fn php_port(version: &str) -> u16 {
    let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
    let major: u16 = major.parse().unwrap_or(0);
    let minor: u16 = minor.parse().unwrap_or(0);
    9000 + major.min(9) * 10 + minor.min(9)
}

/// Every site the web server should serve: the ones added by hand first,
/// then one per project folder inside each parked folder.
pub fn sites(
    home: &Path,
    settings: &Settings,
    runtimes: &RuntimeManager,
) -> Result<Vec<ServedSite>> {
    let mut store = SiteStore::load_from(&home.join("sites.toml"))?;
    // Projects moved to a parked folder (say, on another drive) take their
    // site along instead of leaving it on a folder that is gone.
    if !store.relink_moved(&settings.parked).is_empty() {
        store.save()?;
    }
    let mut served: Vec<ServedSite> = store
        .list()
        .iter()
        .map(|site| from_site(site.clone(), false, runtimes))
        .collect();
    let mut taken: BTreeSet<String> = served.iter().map(ServedSite::domain).collect();
    // A site of the user's own by that name wins.
    if let Some(site) = crate::phpmyadmin::site(home, settings, runtimes) {
        if taken.insert(site.domain()) {
            served.push(from_site(site, false, runtimes));
        }
    }
    for folder in &settings.parked {
        for (name, path) in project_folders(folder) {
            if settings.hidden.contains(&path) {
                continue;
            }
            // Already served as a site the user added, under its own name.
            if store
                .list()
                .iter()
                .any(|s| crate::sites::same_folder(&s.path, &path))
            {
                continue;
            }
            let site = parked_site(name, path, settings, runtimes);
            if taken.insert(site.domain()) {
                served.push(from_site(site, true, runtimes));
            }
        }
    }
    give_own_php_ports(&mut served);
    Ok(served)
}

fn from_site(site: Site, parked: bool, runtimes: &RuntimeManager) -> ServedSite {
    let detected = detect::detect(&site.path);
    // A version file in the project wins over the version saved with the
    // site, as it does in a terminal there.
    let version = |kind, saved: &String| match pins::pinned(&site.path, kind) {
        Ok(Some(pin)) => pin.version,
        _ => saved.clone(),
    };
    let backend = match &site.runtime {
        SiteRuntime::Php { version: saved } => {
            let version = version(RuntimeKind::Php, saved);
            Backend::Php {
                port: php_port(&version),
                installed: runtimes.get(RuntimeKind::Php, &version).is_some(),
                version,
            }
        }
        SiteRuntime::Node {
            version: saved,
            port,
        } => Backend::Node {
            version: version(RuntimeKind::Node, saved),
            port: *port,
        },
        SiteRuntime::Python {
            version: saved,
            port,
        }
        | SiteRuntime::Go {
            version: saved,
            port,
        }
        | SiteRuntime::Java {
            version: saved,
            port,
        }
        | SiteRuntime::Bun {
            version: saved,
            port,
        }
        | SiteRuntime::Deno {
            version: saved,
            port,
        }
        | SiteRuntime::Dotnet {
            version: saved,
            port,
        } => {
            let runtime = site.runtime.kind().expect("an app runtime");
            Backend::App {
                runtime,
                version: version(runtime, saved),
                port: *port,
            }
        }
        SiteRuntime::Static => Backend::Static,
    };
    // A framework's public folder applies to PHP and plain files alike;
    // a folder picked in the site's settings wins.
    let root = match (&backend, &site.settings.root, detected.needs) {
        (Backend::Php { .. } | Backend::Static, Some(root), _) => site.path.join(root),
        (_, _, Needs::Node { .. } | Needs::App { .. }) => site.path.clone(),
        _ => site.path.join(&detected.root),
    };
    let mut site = site;
    let project = &mut site.settings.project;
    let unsorted = parked || project.category == Some(Category::Project);
    if unsorted && project.kind == ProjectKind::Website {
        project.category = Some(looks_like(detected.framework, &root));
    }
    ServedSite {
        site,
        parked,
        framework: detected.framework,
        root,
        backend,
    }
}

/// A folder with a framework or a start page is a site; scripts, a library
/// or anything else with nothing to open in a browser is an app.
fn looks_like(framework: Option<&str>, root: &Path) -> Category {
    let page = ["index.php", "index.html", "index.htm"]
        .iter()
        .any(|f| root.join(f).is_file());
    if framework.is_some() || page {
        Category::Site
    } else {
        Category::App
    }
}

/// Project folders inside a parked folder, as (site name, path), by name.
pub fn project_folders(parked: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(parked) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let file_name = e.file_name();
            let file_name = file_name.to_str()?;
            if file_name.starts_with('.') {
                return None;
            }
            Some((site_name(file_name)?, e.path()))
        })
        .collect();
    found.sort();
    found
}

/// `My Shop_v2` → `my-shop-v2`; `None` when nothing usable is left.
pub fn site_name(folder: &str) -> Option<String> {
    let mut name = String::new();
    for c in folder.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            name.push(c);
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    let name: String = name.trim_matches('-').chars().take(63).collect();
    let name = name.trim_end_matches('-').to_string();
    domain::validate_site_name(&name).ok().map(|_| name)
}

fn parked_site(
    name: String,
    path: PathBuf,
    settings: &Settings,
    runtimes: &RuntimeManager,
) -> Site {
    Site {
        name,
        tld: settings.tld.clone(),
        runtime: runtime_for(&path, settings, runtimes),
        path,
        https: true,
        dev_server: false,
        // A folder made by hand is listed as what it looks like, see
        // `from_site`, until it is given a list.
        settings: Default::default(),
    }
}

/// The runtime a project folder needs, with the default versions.
pub fn runtime_for(path: &Path, settings: &Settings, runtimes: &RuntimeManager) -> SiteRuntime {
    // A version pinned in the project's `.stackyard` file, else the default.
    let version = |kind| match pins::pinned(path, kind) {
        Ok(Some(pin)) => pin.version,
        _ => default_version(settings, runtimes, kind),
    };
    match detect::detect(path).needs {
        Needs::Php => SiteRuntime::Php {
            version: version(RuntimeKind::Php),
        },
        Needs::Node { port } => SiteRuntime::Node {
            version: version(RuntimeKind::Node),
            port,
        },
        Needs::App { runtime, port } => SiteRuntime::new(runtime, version(runtime), port),
        Needs::Static => SiteRuntime::Static,
    }
}

/// The default version, else the newest installed, else the newest offered.
pub fn default_version(
    settings: &Settings,
    runtimes: &RuntimeManager,
    kind: RuntimeKind,
) -> String {
    if let Some(installed) = runtimes.default_for(settings, kind) {
        return installed.version;
    }
    let versions = catalog::runtime(kind).versions;
    versions
        .iter()
        .find(|v| runtimes.get(kind, v).is_some())
        .or(versions.first())
        .map_or_else(String::new, |v| v.to_string())
}

/// Caddyfile site blocks for every site.
pub fn caddy_sites(sites: &[ServedSite]) -> String {
    caddy_sites_guarded(sites, &crate::share::Guards::new())
}

/// Caddyfile site blocks, with the rules of each site's public link.
pub fn caddy_sites_guarded(sites: &[ServedSite], guards: &crate::share::Guards) -> String {
    let mut out = String::new();
    for served in sites {
        let own_port = matches!(served.backend, Backend::Node { .. } | Backend::App { .. });
        // Where this site's directives start, for its phone block below.
        let mut body_at = None;
        if served.site.settings.no_address {
            // An app with its own server is opened on its port; one served
            // by PHP or as plain files only at its `.localhost` name.
            if own_port {
                continue;
            }
            out.push_str(&format!(
                "\n# {}\nhttp://{} {{\n",
                served.site.path.display(),
                served.localhost()
            ));
        } else {
            let scheme = if served.site.https { "" } else { "http://" };
            let mut names = vec![served.domain(), served.localhost()];
            names.extend(
                served
                    .site
                    .settings
                    .subdomains
                    .iter()
                    .map(|sub| format!("{sub}.{}", served.domain())),
            );
            let addresses: Vec<String> = names.iter().map(|n| format!("{scheme}{n}")).collect();
            out.push_str(&format!(
                "\n# {}\n{} {{\n",
                served.site.path.display(),
                addresses.join(", ")
            ));
            body_at = Some(out.len());
            if let Some(guard) = guards.get(&served.domain()) {
                out.push_str(&crate::share::guard_lines(guard));
            }
        }
        match &served.backend {
            Backend::Php {
                version,
                installed: false,
                ..
            } => out.push_str(&format!(
                "\trespond \"PHP {version} is not installed. Install it in Stackyard under Runtimes.\" 503\n"
            )),
            Backend::Php { port, .. } => {
                out.push_str(&format!("\troot * {}\n", quote(&slash(&served.root))));
                out.push_str(&htaccess_rules(served));
                out.push_str(&empty_folder_page(served));
                out.push_str("\tencode zstd gzip\n");
                out.push_str(&format!("\tphp_fastcgi 127.0.0.1:{port}"));
                // The site's variables reach PHP as `getenv()` and `$_SERVER`.
                if served.site.settings.env.is_empty() {
                    out.push('\n');
                } else {
                    out.push_str(" {\n");
                    for (key, value) in &served.site.settings.env {
                        out.push_str(&format!("\t\tenv {key} {}\n", quote(value)));
                    }
                    out.push_str("\t}\n");
                }
                out.push_str("\tfile_server\n");
            }
            Backend::Node { port, .. } | Backend::App { port, .. } => {
                // Dev servers often refuse unknown host names, so pass theirs.
                out.push_str(&format!(
                    "\treverse_proxy localhost:{port} {{\n\t\theader_up Host {{upstream_hostport}}\n\t}}\n"
                ));
            }
            Backend::Static => {
                out.push_str(&format!("\troot * {}\n", quote(&slash(&served.root))));
                out.push_str(&htaccess_rules(served));
                out.push_str(&empty_folder_page(served));
                out.push_str("\tencode zstd gzip\n");
                out.push_str("\tfile_server\n");
            }
        }
        out.push_str("}\n");
        // Other devices on the network (a phone) reach the site on a port
        // of its own. Every other address listens on 127.0.0.1 only
        // (`default_bind`), so this one is a block of its own that listens
        // on the network too, with the same directives.
        if let (Some(at), Some(port)) = (body_at, served.site.settings.lan_port) {
            let body = out[at..].to_string();
            out.push_str(&format!(
                "\n# {} on phones and tablets\nhttp://:{port} {{\n\tbind 0.0.0.0\n{body}",
                served.domain()
            ));
        }
    }
    out
}

/// The site's `.htaccess` rules as Caddy lines, when it follows them.
fn htaccess_rules(served: &ServedSite) -> String {
    if !served.site.settings.htaccess {
        return String::new();
    }
    let converted = crate::htaccess::convert_site(&served.root);
    converted
        .caddy
        .iter()
        .map(|line| format!("{line}\n"))
        .collect()
}

/// Instead of the browser's bare "HTTP ERROR 404", a site whose folder has
/// no start page yet says where to put one. Checked on every visit, so it
/// goes away as soon as the file is there.
fn empty_folder_page(served: &ServedSite) -> String {
    let text = format!(
        "{} works, but its folder has no index.php or index.html yet. \
         Put one in {} and reload this page.",
        if served.site.settings.no_address {
            served.localhost()
        } else {
            served.domain()
        },
        slash(&served.root)
    );
    format!(
        "\t@empty {{\n\t\tpath /\n\t\tnot file index.php index.html index.htm\n\t}}\n\
         \trespond @empty {} 200\n",
        quote(&text)
    )
}

/// A Caddyfile string token.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The process id of a site's dev server, e.g. `dev-blog`.
pub fn dev_server_id(site: &str) -> String {
    format!("dev-{site}")
}

/// `npm run dev` for each Node site Stackyard runs the dev server of, and
/// the server of every Python, Go and Java site ([`crate::apps::server`]),
/// on the site's port, with the site's version.
pub fn dev_servers(home: &Path, sites: &[ServedSite]) -> Vec<ProcessSpec> {
    let wanted: Vec<&ServedSite> = sites
        .iter()
        .filter(|s| {
            let runs = s.site.dev_server
                || s.site.runtime.runs_own_server()
                || s.site.settings.command.is_some();
            runs && !s.parked
        })
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let context = match crate::shell::Context::load(home) {
        Ok(context) => context,
        Err(e) => {
            eprintln!("could not start dev servers: {e}");
            return Vec::new();
        }
    };
    wanted
        .into_iter()
        .filter_map(|served| {
            if let Some(command) = &served.site.settings.command {
                return command_server(&context, served, command)
                    .map_err(|e| eprintln!("could not run the command of {}: {e}", served.domain()))
                    .ok();
            }
            let launch = match served.backend {
                Backend::Node { port, .. } => {
                    let args = ["run", "dev", "--", "--port", &port.to_string()]
                        .map(std::ffi::OsString::from)
                        .to_vec();
                    context.launch(crate::shell::Tool::Npm, &served.site.path, args)
                }
                Backend::App { runtime, port, .. } => {
                    crate::apps::server(&context, &served.site.path, runtime, port)
                }
                _ => return None,
            };
            let launch = launch
                .map_err(|e| eprintln!("no dev server for {}: {e}", served.domain()))
                .ok()?;
            let port = served.site.runtime.port()?;
            let mut env = vec![(
                "PATH".to_string(),
                launch.path_var().to_string_lossy().into_owned(),
            )];
            env.extend(
                launch
                    .env
                    .iter()
                    .map(|(k, v)| (k.clone(), v.to_string_lossy().into_owned())),
            );
            env.extend(served.site.settings.env.clone());
            Some(ProcessSpec {
                id: dev_server_id(&served.site.key()),
                name: format!("{} dev server", served.domain()),
                program: launch.program,
                args: launch
                    .args
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect(),
                env,
                cwd: Some(served.site.path.clone()),
                ports: vec![port],
                restart_on_crash: true,
                stop_with: None,
                wake_on: None,
            })
        })
        .collect()
}

/// A site's own start command, run by the system shell in the project
/// folder with the site's runtime versions first on `PATH`, its variables,
/// and its port in `PORT` when it has one.
fn command_server(
    context: &crate::shell::Context,
    served: &ServedSite,
    command: &str,
) -> Result<ProcessSpec> {
    Ok(shell_spec(
        context,
        &served.site,
        command,
        dev_server_id(&served.site.key()),
        format!("{} command", served.domain()),
        true,
    ))
}

/// A command run by the system shell in the site's folder, with the site's
/// runtime versions first on `PATH` and its variables; with `with_port`,
/// also the site's port in `PORT` (and that port must be free to start).
pub fn shell_spec(
    context: &crate::shell::Context,
    site: &crate::sites::Site,
    command: &str,
    id: String,
    name: String,
    with_port: bool,
) -> ProcessSpec {
    use crate::shell::Tool;
    let mut path_first = Vec::new();
    let mut env: Vec<(String, String)> = Vec::new();
    for kind in crate::shell::site_runtimes(site) {
        let tool = match kind {
            RuntimeKind::Php => Tool::Php,
            RuntimeKind::Node => Tool::Node,
            RuntimeKind::Python => Tool::Python,
            RuntimeKind::Go => Tool::Go,
            RuntimeKind::Java => Tool::Java,
            RuntimeKind::Bun => Tool::Bun,
            RuntimeKind::Deno => Tool::Deno,
            RuntimeKind::Dotnet => Tool::Dotnet,
        };
        // A runtime that is not installed is left out; the command says
        // what it is missing in its log.
        if let Ok(launch) = context.launch(tool, &site.path, Vec::new()) {
            path_first.push(launch.path_first.clone());
            env.extend(
                launch
                    .env
                    .iter()
                    .map(|(k, v)| (k.clone(), v.to_string_lossy().into_owned())),
            );
        }
    }
    let rest = std::env::var_os("PATH").unwrap_or_default();
    path_first.extend(std::env::split_paths(&rest));
    let path = std::env::join_paths(path_first).unwrap_or(rest);
    env.insert(0, ("PATH".into(), path.to_string_lossy().into_owned()));
    let port = site.runtime.port().filter(|_| with_port);
    if let Some(port) = port {
        env.push(("PORT".into(), port.to_string()));
    }
    env.extend(site.settings.env.clone());
    let (program, args) = if context.os == Os::Windows {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        (
            PathBuf::from(system).join("System32").join("cmd.exe"),
            vec![
                "/D".to_string(),
                "/S".to_string(),
                "/C".to_string(),
                command.to_string(),
            ],
        )
    } else {
        (
            PathBuf::from("/bin/sh"),
            vec!["-c".to_string(), command.to_string()],
        )
    };
    ProcessSpec {
        id,
        name,
        program,
        args,
        env,
        cwd: Some(site.path.clone()),
        ports: port.into_iter().collect(),
        restart_on_crash: true,
        stop_with: None,
        wake_on: None,
    }
}

/// Every worker of every site (see [`crate::workers`]); parked folders have
/// no settings, so no workers.
pub fn workers(home: &Path, sites: &[ServedSite]) -> Vec<ProcessSpec> {
    if sites.iter().all(|s| s.site.settings.workers.is_empty()) {
        return Vec::new();
    }
    let context = match crate::shell::Context::load(home) {
        Ok(context) => context,
        Err(e) => {
            eprintln!("could not set up workers: {e}");
            return Vec::new();
        }
    };
    sites
        .iter()
        .flat_map(|s| crate::workers::specs(&context, &s.site, &s.domain()))
        .collect()
}

/// One process per installed PHP version that a site uses, plus one for
/// each site with PHP settings of its own (see [`own_php_port`]).
pub fn php_processes(
    home: &Path,
    sites: &[ServedSite],
    runtimes: &RuntimeManager,
) -> Result<Vec<ProcessSpec>> {
    let versions: BTreeSet<&str> = sites
        .iter()
        .filter_map(|s| match &s.backend {
            Backend::Php {
                version,
                installed: true,
                ..
            } if own_php_port(s).is_none() => Some(version.as_str()),
            _ => None,
        })
        .collect();
    let os = runtimes.platform().os;
    let sleep = Settings::load_from(&home.join("settings.toml"))
        .ok()
        .and_then(|s| s.sleep_after("php"));
    let mut specs: Vec<ProcessSpec> = versions
        .into_iter()
        .filter_map(|v| runtimes.get(RuntimeKind::Php, v))
        .map(|installed| php_process(home, &installed.version, &installed.path, os, None))
        .collect::<Result<_>>()?;
    for served in sites {
        if let Backend::Php {
            version,
            installed: true,
            ..
        } = &served.backend
        {
            if own_php_port(served).is_some() {
                if let Some(installed) = runtimes.get(RuntimeKind::Php, version) {
                    specs.push(php_process(
                        home,
                        version,
                        &installed.path,
                        os,
                        Some(served),
                    )?);
                }
            }
        }
    }
    if let Some(idle) = sleep {
        for spec in &mut specs {
            sleep_when_idle(spec, idle);
        }
    }
    Ok(specs)
}

/// Moves a PHP process to a private port, with Stackyard holding its usual
/// one to wake it after it slept (see [`crate::wake`]).
fn sleep_when_idle(spec: &mut ProcessSpec, idle: std::time::Duration) {
    let (Some(&public), Some(private)) = (spec.ports.first(), crate::wake::private_port()) else {
        return;
    };
    let (old, new) = (
        format!("127.0.0.1:{public}"),
        format!("127.0.0.1:{private}"),
    );
    let mut moved = false;
    for arg in &mut spec.args {
        if *arg == old {
            *arg = new.clone();
            moved = true;
        }
    }
    // php-fpm reads its port from its config file.
    if !moved {
        if let Some(conf) = spec
            .args
            .iter()
            .position(|a| a == "--fpm-config")
            .and_then(|i| spec.args.get(i + 1))
        {
            let path = std::path::PathBuf::from(conf);
            if let Ok(text) = std::fs::read_to_string(&path) {
                if text.contains(&old) && std::fs::write(&path, text.replace(&old, &new)).is_ok() {
                    moved = true;
                }
            }
        }
    }
    if moved {
        spec.ports = vec![private];
        spec.wake_on = Some(crate::wake::WakeOn { port: public, idle });
    }
}

/// The first port of PHP processes that serve one site each.
const SITE_PHP_PORTS: u16 = 9200;

/// php-fpm and php-cgi keep a setting made for one request (by `[HOST=]`
/// sections or `PHP_VALUE`) for the next requests the same worker serves,
/// whatever site they are for. So a site with PHP settings of its own gets
/// a PHP process of its own, on one of these ports, numbered by domain.
fn give_own_php_ports(served: &mut [ServedSite]) {
    let mut own: Vec<(String, usize)> = served
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            !s.parked && !s.site.settings.php.is_empty() && matches!(s.backend, Backend::Php { .. })
        })
        .map(|(i, s)| (s.domain(), i))
        .collect();
    own.sort();
    for (n, (_, i)) in own.into_iter().take(100).enumerate() {
        if let Backend::Php { port, .. } = &mut served[i].backend {
            *port = SITE_PHP_PORTS + n as u16;
        }
    }
}

/// The port of a site's own PHP process, when it has one.
pub fn own_php_port(served: &ServedSite) -> Option<u16> {
    match &served.backend {
        Backend::Php { port, .. } if (SITE_PHP_PORTS..SITE_PHP_PORTS + 100).contains(port) => {
            Some(*port)
        }
        _ => None,
    }
}

/// The process id of a site's own PHP process, e.g. `php-8.4-shop.stack`.
pub fn site_php_process_id(version: &str, domain: &str) -> String {
    format!("php-{version}-{domain}")
}

/// A `php.ini` line, quoted only when the value needs it: unquoted, values
/// like `E_ALL & ~E_DEPRECATED` and `On` keep their meaning.
fn ini_line(key: &str, value: &str) -> String {
    let plain = !value.is_empty()
        && value.trim() == value
        && !value.contains([';', '=', '{', '}', '$', '[', ']', '#']);
    if plain {
        format!("{key} = {value}\n")
    } else {
        format!("{key} = \"{value}\"\n")
    }
}

/// The process id for a PHP version, e.g. `php-8.4`.
pub fn php_process_id(version: &str) -> String {
    format!("php-{version}")
}

/// The `php.ini` of an installed PHP version, written with development
/// defaults the first time. The web server and the terminal commands both
/// use it, so they see the same extensions and settings.
pub fn php_ini_file(home: &Path, version: &str, install: &Path, os: Os) -> Result<PathBuf> {
    let config = home.join("config").join("php").join(version);
    std::fs::create_dir_all(&config).map_err(|source| Error::Io {
        path: config.clone(),
        source,
    })?;
    let ini = config.join("php.ini");
    let cache = config.join("opcache");
    if !ini.exists() {
        write_config(&ini, &php_ini(install, &cache, os))?;
    } else if let Ok(text) = std::fs::read_to_string(&ini) {
        if let Some(text) = upgrade_php_ini(&text, &cache, os) {
            write_config(&ini, &text)?;
        }
    }
    if os == Os::Windows {
        let _ = std::fs::create_dir_all(&cache);
    }
    Ok(ini)
}

/// The PHP process for a version, or for one site with PHP settings of
/// its own: that one reads the version's `php.ini` with the site's lines
/// added at the end, copied before each start.
fn php_process(
    home: &Path,
    version: &str,
    install: &Path,
    os: Os,
    own: Option<&ServedSite>,
) -> Result<ProcessSpec> {
    let mut ini = php_ini_file(home, version, install, os)?;
    let mut config = ini.parent().expect("in a folder").to_path_buf();
    let mut port = php_port(version);
    let mut id = php_process_id(version);
    let mut name = format!("PHP {version}");
    if let Some(served) = own {
        let domain = served.domain();
        let base = std::fs::read_to_string(&ini).map_err(|source| Error::Io {
            path: ini.clone(),
            source,
        })?;
        let mut text = format!(
            "; Written by Stackyard before each start: PHP {version}'s php.ini, then the\n\
             ; settings of {domain} from the Sites screen. Edits here are replaced.\n\n{}\n\n",
            base.trim_end()
        );
        for (key, value) in &served.site.settings.php {
            text.push_str(&ini_line(key, value));
        }
        config = config.join("sites").join(&domain);
        std::fs::create_dir_all(&config).map_err(|source| Error::Io {
            path: config.clone(),
            source,
        })?;
        ini = config.join("php.ini");
        write_config(&ini, &text)?;
        port = own_php_port(served).unwrap_or(port);
        id = site_php_process_id(version, &domain);
        name = format!("PHP {version} for {domain}");
    }
    let (program, args, env) = if os == Os::Windows {
        (
            install.join("php-cgi.exe"),
            vec![
                "-b".to_string(),
                format!("127.0.0.1:{port}"),
                "-c".to_string(),
                slash(&ini),
            ],
            vec![
                // Serve requests until stopped instead of exiting after 500.
                ("PHP_FCGI_MAX_REQUESTS".to_string(), "0".to_string()),
                // One php-cgi answers one request at a time, so a page that
                // waits on another request to its own site (WordPress cron,
                // WooCommerce's background jobs, the REST API) waited until
                // the time limit. php-cgi starts this many workers instead.
                (
                    "PHP_FCGI_CHILDREN".to_string(),
                    windows_php_workers(platform::total_memory()).to_string(),
                ),
            ],
        )
    } else {
        let fpm = config.join("php-fpm.conf");
        write_config(&fpm, &fpm_conf(port))?;
        let mut args = vec![
            "--nodaemonize".to_string(),
            "--fpm-config".to_string(),
            slash(&fpm),
            "-c".to_string(),
            slash(&ini),
        ];
        // php-fpm refuses to run as root unless told to (containers, CI).
        if platform::running_as_root() {
            args.push("--allow-to-run-as-root".into());
        }
        (install.join("bin/php-fpm"), args, Vec::new())
    };
    Ok(ProcessSpec {
        id,
        name,
        program,
        args,
        env,
        cwd: Some(config),
        ports: vec![port],
        restart_on_crash: true,
        stop_with: None,
        wake_on: None,
    })
}

/// php-cgi workers per PHP process on Windows: six, or four on a computer
/// with less than 8 GB of memory, where each idle worker (tens of MB, per
/// PHP version in use) pushes the sites' files out of the disk cache.
fn windows_php_workers(memory: Option<u64>) -> u32 {
    match memory {
        Some(bytes) if bytes < 8 * 1024 * 1024 * 1024 - 512 * 1024 * 1024 => 4,
        _ => 6,
    }
}

const PHP_INI_HEADER: &str =
    "; Created by Stackyard with development defaults. Your edits are kept.\n";

/// Settings every Stackyard `php.ini` has: big sites such as WooCommerce
/// shops load thousands of files and run long admin pages, and Windows
/// counts waiting (disk, database, the network) toward the time limit.
fn php_defaults(cache: &Path, os: Os) -> Vec<(&'static str, String)> {
    let mut lines: Vec<(&'static str, String)> = [
        ("memory_limit", "512M"),
        ("upload_max_filesize", "128M"),
        ("post_max_size", "128M"),
        ("max_execution_time", "300"),
        ("max_input_time", "300"),
        ("max_input_vars", "5000"),
        ("display_errors", "On"),
        ("display_startup_errors", "On"),
        ("error_reporting", "E_ALL"),
        ("log_errors", "On"),
        ("date.timezone", "UTC"),
        ("realpath_cache_size", "16M"),
        ("realpath_cache_ttl", "600"),
        // A site's .user.ini is read again within seconds of a change,
        // not after PHP's usual five minutes.
        ("user_ini.cache_ttl", "5"),
        ("opcache.enable", "1"),
        ("opcache.memory_consumption", "256"),
        ("opcache.interned_strings_buffer", "32"),
        ("opcache.max_accelerated_files", "60000"),
        ("opcache.validate_timestamps", "1"),
        ("opcache.revalidate_freq", "2"),
    ]
    .into_iter()
    .map(|(k, v)| (k, v.to_string()))
    .collect();
    if os == Os::Windows {
        // A php-cgi worker that can't share the code cache uses files.
        lines.push(("opcache.file_cache", quote(&slash(cache))));
    }
    lines
}

/// Whether `text` sets `key` on a line of its own, commented out or not
/// (a commented-out line is the user's choice too).
fn ini_has(text: &str, key: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start().trim_start_matches(';').trim_start();
        line.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// A `php.ini` Stackyard made before these defaults, given the settings it
/// lacks and the old time limit raised. The user's own values are kept;
/// `None` when nothing changes or the file is not Stackyard's.
fn upgrade_php_ini(text: &str, cache: &Path, os: Os) -> Option<String> {
    if !text.starts_with(PHP_INI_HEADER.trim_end()) {
        return None;
    }
    let mut out = String::with_capacity(text.len() + 512);
    let mut changed = false;
    for line in text.split_inclusive('\n') {
        if line.trim_end() == "max_execution_time = 120" {
            out.push_str("max_execution_time = 300\n");
            changed = true;
        } else {
            out.push_str(line);
        }
    }
    let missing: Vec<_> = php_defaults(cache, os)
        .into_iter()
        .filter(|(key, _)| !ini_has(text, key))
        .collect();
    if !missing.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("; Added by Stackyard for big sites.\n");
        for (key, value) in missing {
            out.push_str(&format!("{key} = {value}\n"));
        }
        changed = true;
    }
    changed.then_some(out)
}

/// Development defaults. Written once; the user's edits are kept.
fn php_ini(install: &Path, cache: &Path, os: Os) -> String {
    let mut ini = String::from(PHP_INI_HEADER);
    for (key, value) in php_defaults(cache, os) {
        ini.push_str(&format!("{key} = {value}\n"));
    }
    if os == Os::Windows {
        // The Windows builds ship extensions as separate files; turn on the
        // ones most projects need, where this version has them.
        let ext = install.join("ext");
        ini.push_str(&format!("extension_dir = {}\n", quote(&slash(&ext))));
        for name in [
            "bz2",
            "curl",
            "fileinfo",
            "gd",
            "gd2",
            "gmp",
            "intl",
            "mbstring",
            "exif",
            "mysqli",
            "openssl",
            "pdo_mysql",
            "pdo_pgsql",
            "pdo_sqlite",
            "pgsql",
            "sodium",
            "sqlite3",
            "zip",
        ] {
            if ext.join(format!("php_{name}.dll")).is_file() {
                ini.push_str(&format!("extension={name}\n"));
            }
        }
        if ext.join("php_opcache.dll").is_file() {
            ini.push_str("zend_extension=opcache\n");
        }
    }
    ini
}

fn fpm_conf(port: u16) -> String {
    format!(
        "; Written by Stackyard before each start; edits here are replaced.\n\
         [global]\n\
         error_log = /dev/stderr\n\
         daemonize = no\n\
         \n\
         [stackyard]\n\
         listen = 127.0.0.1:{port}\n\
         pm = ondemand\n\
         pm.max_children = 10\n\
         pm.process_idle_timeout = 60s\n\
         clear_env = no\n\
         catch_workers_output = yes\n\
         decorate_workers_output = no\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    #[test]
    fn knows_local_urls() {
        let endings = [".stack".to_string()];
        for url in [
            "http://127.0.0.1:8025",
            "http://localhost",
            "https://myapp.stack/",
            "https://myapp.stack:8443/admin?x=1",
            "http://shop.localhost:8080",
        ] {
            assert!(is_local_url(url, &endings), "{url}");
        }
        for url in [
            "https://example.com",
            "https://stack",
            "file:///etc/passwd",
            "http://localhost.evil.com",
            "https://a.stack\"&calc",
            "http://localhost:99999",
            "javascript:alert(1)",
        ] {
            assert!(!is_local_url(url, &endings), "{url}");
        }
    }

    #[test]
    fn php_ports_follow_the_version() {
        assert_eq!(php_port("8.4"), 9084);
        assert_eq!(php_port("7.4"), 9074);
        assert_eq!(php_port("8.10"), 9089);
    }

    #[test]
    fn urls_skip_the_usual_ports() {
        assert_eq!(Ports::STANDARD.url("a.stack", true), "https://a.stack");
        assert_eq!(Ports::STANDARD.url("a.stack", false), "http://a.stack");
        assert_eq!(Ports::FALLBACK.url("a.stack", true), "https://a.stack:8443");
        let home = crate::testutil::tempdir();
        assert_eq!(Ports::current(&home), Ports::STANDARD);
        Ports::FALLBACK.save(&home).unwrap();
        assert_eq!(Ports::current(&home), Ports::FALLBACK);
    }

    #[test]
    fn names_sites_after_folders() {
        assert_eq!(site_name("My Shop_v2").as_deref(), Some("my-shop-v2"));
        assert_eq!(site_name("--api--").as_deref(), Some("api"));
        assert_eq!(site_name("ü"), None);
        assert_eq!(site_name(&"a".repeat(80)).unwrap().len(), 63);
    }

    #[test]
    fn parked_folders_become_sites() {
        let home = crate::testutil::tempdir();
        let code = home.join("Code");
        touch(&code.join("blog/artisan"));
        touch(&code.join("blog/public/index.php"));
        touch(&code.join("Landing Page/index.html"));
        touch(&code.join(".hidden/index.html"));
        touch(&code.join("notes.txt"));
        std::fs::create_dir_all(code.join("shop")).unwrap();
        std::fs::write(
            code.join("shop/package.json"),
            r#"{"scripts": {"dev": "vite"}, "devDependencies": {"vite": "7"}}"#,
        )
        .unwrap();

        // A site added by hand keeps its name over a parked folder.
        let mut store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        store
            .add(Site {
                name: "shop".into(),
                tld: ".stack".into(),
                path: home.join("elsewhere"),
                runtime: SiteRuntime::Static,
                https: false,
                dev_server: false,
                settings: Default::default(),
            })
            .unwrap();
        store.save().unwrap();

        let mut settings = Settings::default();
        settings.park(&code).unwrap();
        let runtimes = RuntimeManager::new(&home);
        let served = sites(&home, &settings, &runtimes).unwrap();
        let names: Vec<_> = served.iter().map(|s| s.domain()).collect();
        assert_eq!(names, ["shop.stack", "blog.stack", "landing-page.stack"]);

        let blog = &served[1];
        assert!(blog.parked);
        assert_eq!(blog.framework, Some("Laravel"));
        assert_eq!(blog.root, code.join("blog/public"));
        assert_eq!(
            blog.backend,
            Backend::Php {
                version: "8.5".into(),
                port: 9085,
                installed: false
            }
        );
        assert_eq!(served[2].backend, Backend::Static);
        assert!(!served[0].parked);
        // Folders made by hand are listed as what they look like; saved
        // sites stay sites.
        assert_eq!(blog.site.settings.project.category(), Category::Site);
        assert_eq!(served[0].site.settings.project.category(), Category::Site);

        // A `.stackyard` file in the project picks its version.
        std::fs::write(code.join("blog/.stackyard"), "php = \"8.2\"\n").unwrap();
        let served = sites(&home, &settings, &runtimes).unwrap();
        assert!(matches!(&served[1].backend, Backend::Php { version, .. } if version == "8.2"));

        // A removed project in a parked folder stays off the list.
        assert!(settings.hide_parked(&code.join("blog")));
        assert!(!settings.hide_parked(&home.join("elsewhere")));
        let served = sites(&home, &settings, &runtimes).unwrap();
        let names: Vec<_> = served.iter().map(|s| s.domain()).collect();
        assert_eq!(names, ["shop.stack", "landing-page.stack"]);
        assert!(settings.unhide(&code.join("blog")));
        assert_eq!(sites(&home, &settings, &runtimes).unwrap().len(), 3);
    }

    #[test]
    fn folders_without_a_page_are_apps() {
        let home = crate::testutil::tempdir();
        let code = home.join("Code");
        touch(&code.join("tools/main.py"));
        touch(&code.join("shop/index.php"));
        let mut settings = Settings::default();
        settings.park(&code).unwrap();
        let runtimes = RuntimeManager::new(&home);
        let served = sites(&home, &settings, &runtimes).unwrap();
        let list = |name: &str| {
            let s = served.iter().find(|s| s.site.name == name).unwrap();
            s.site.settings.project.category()
        };
        assert_eq!(list("tools"), Category::App);
        assert_eq!(list("shop"), Category::Site);

        // Saved when Projects was a list of its own: the same goes.
        let mut store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        let mut old = served
            .iter()
            .find(|s| s.site.name == "tools")
            .unwrap()
            .site
            .clone();
        old.settings.project.category = Some(Category::Project);
        store.add(old).unwrap();
        store.save().unwrap();
        let served = sites(&home, &settings, &runtimes).unwrap();
        let tools = served.iter().find(|s| s.site.name == "tools").unwrap();
        assert!(!tools.parked);
        assert_eq!(tools.site.settings.project.category(), Category::App);
    }

    #[test]
    fn moved_sites_follow_their_folder_into_a_parked_folder() {
        let home = crate::testutil::tempdir();
        let old = home.join("C/www");
        let new = home.join("D/Sites");
        touch(&new.join("shop/index.php"));
        touch(&new.join("blog/index.php"));
        touch(&old.join("blog/index.php"));
        let mut store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        for name in ["shop", "blog"] {
            store
                .add(Site {
                    name: name.into(),
                    tld: ".stack".into(),
                    path: old.join(name),
                    runtime: SiteRuntime::Static,
                    https: true,
                    dev_server: false,
                    settings: crate::sites::SiteSettings {
                        command: Some("npm start".into()),
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        store.save().unwrap();

        let mut settings = Settings::default();
        settings.park(&new).unwrap();
        let runtimes = RuntimeManager::new(&home);
        let served = sites(&home, &settings, &runtimes).unwrap();
        // The moved one now uses its new folder and keeps its settings; the
        // one still in its old folder stays there. Neither shows up twice.
        let paths: Vec<_> = served
            .iter()
            .map(|s| (s.domain(), s.site.path.clone(), s.parked))
            .collect();
        assert_eq!(
            paths,
            [
                ("shop.stack".to_string(), new.join("shop"), false),
                ("blog.stack".to_string(), old.join("blog"), false),
            ]
        );
        assert!(served[0].site.settings.command.is_some());
        // And it is saved.
        let store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        assert_eq!(store.list()[0].path, new.join("shop"));

        // A site pointed at a folder inside the parked folder under another
        // name is not listed twice.
        let mut store = SiteStore::load_from(&home.join("sites.toml")).unwrap();
        store.set_folder("blog", &new.join("blog")).unwrap();
        store.save().unwrap();
        let served = sites(&home, &settings, &runtimes).unwrap();
        assert_eq!(served.len(), 2);
        assert!(served.iter().all(|s| !s.parked));
    }

    #[test]
    fn writes_site_blocks() {
        let served = |runtime, https| ServedSite {
            site: Site {
                name: "app".into(),
                tld: ".stack".into(),
                path: PathBuf::from("/code/app"),
                runtime,
                https,
                dev_server: false,
                settings: Default::default(),
            },
            parked: false,
            framework: None,
            root: PathBuf::from("/code/app/public"),
            backend: Backend::Static,
        };
        let mut php = served(
            SiteRuntime::Php {
                version: "8.4".into(),
            },
            true,
        );
        php.backend = Backend::Php {
            version: "8.4".into(),
            port: 9084,
            installed: true,
        };
        let text = caddy_sites(&[php.clone()]);
        assert!(text.contains("app.stack, app.localhost {"), "{text}");
        assert!(text.contains("root * \"/code/app/public\""), "{text}");
        assert!(text.contains("php_fastcgi 127.0.0.1:9084"), "{text}");
        // An empty folder explains itself instead of a bare 404.
        assert!(
            text.contains("not file index.php index.html index.htm"),
            "{text}"
        );
        assert!(text.contains("Put one in /code/app/public"), "{text}");

        php.backend = Backend::Php {
            version: "8.4".into(),
            port: 9084,
            installed: false,
        };
        assert!(caddy_sites(std::slice::from_ref(&php)).contains("not installed"));

        let mut node = served(
            SiteRuntime::Node {
                version: "22".into(),
                port: 5173,
            },
            false,
        );
        node.backend = Backend::Node {
            version: "22".into(),
            port: 5173,
        };
        let text = caddy_sites(std::slice::from_ref(&node));
        assert!(
            text.contains("http://app.stack, http://app.localhost {"),
            "{text}"
        );
        assert!(text.contains("reverse_proxy localhost:5173"), "{text}");

        // Other names under the address, and a port for phones on the network.
        node.site.settings.subdomains = vec!["api".into()];
        node.site.settings.lan_port = Some(8800);
        let text = caddy_sites(std::slice::from_ref(&node));
        assert!(
            text.contains("http://app.stack, http://app.localhost, http://api.app.stack {"),
            "{text}"
        );
        // The phone port listens on the network, not only on 127.0.0.1.
        assert!(
            text.contains("http://:8800 {\n\tbind 0.0.0.0\n\treverse_proxy localhost:5173"),
            "{text}"
        );
        assert_eq!(
            text.matches("reverse_proxy localhost:5173").count(),
            2,
            "{text}"
        );
        node.site.settings.subdomains.clear();
        node.site.settings.lan_port = None;

        // An app with no address: one with its own server is left to its
        // port, a PHP one is served only at its `.localhost` name.
        node.site.settings.no_address = true;
        assert!(!caddy_sites(std::slice::from_ref(&node)).contains("app."));
        php.site.settings.no_address = true;
        php.backend = Backend::Php {
            version: "8.4".into(),
            port: 9084,
            installed: true,
        };
        let text = caddy_sites(&[php]);
        assert!(text.contains("\nhttp://app.localhost {"), "{text}");
        assert!(!text.contains("app.stack"), "{text}");
        assert_eq!(quote("C:/a \"b\""), "\"C:/a \\\"b\\\"\"");
    }

    #[test]
    fn site_settings_reach_the_web_server_and_php() {
        let home = crate::testutil::tempdir();
        let project = home.join("app");
        touch(&project.join("web/index.php"));
        let mut site = Site {
            name: "app".into(),
            tld: ".stack".into(),
            path: project.clone(),
            runtime: SiteRuntime::Php {
                version: "8.4".into(),
            },
            https: true,
            dev_server: false,
            settings: Default::default(),
        };
        site.settings.root = Some("web".into());
        site.settings
            .env
            .insert("APP_ENV".into(), "local \"dev\"".into());
        site.settings.php.insert("memory_limit".into(), "1G".into());
        let served = from_site(site, false, &RuntimeManager::new(&home));
        assert_eq!(served.root, project.join("web"));
        let mut served = served;
        served.backend = Backend::Php {
            version: "8.4".into(),
            port: 9084,
            installed: true,
        };
        let text = caddy_sites(std::slice::from_ref(&served));
        assert!(
            text.contains(
                "php_fastcgi 127.0.0.1:9084 {\n\t\tenv APP_ENV \"local \\\"dev\\\"\"\n\t}"
            ),
            "{text}"
        );

        // PHP settings of its own give the site a PHP process of its own.
        let mut others = served.clone();
        others.site.name = "other".into();
        others.site.settings.php.clear();
        let mut list = [others, served.clone()];
        give_own_php_ports(&mut list);
        assert_eq!(own_php_port(&list[0]), None);
        assert_eq!(own_php_port(&list[1]), Some(9200));
        served = list[1].clone();
        let install = home.join("runtimes/php/8.4");
        let base = php_ini_file(&home, "8.4", &install, Os::Linux).unwrap();
        std::fs::write(&base, "memory_limit = 512M\nerror_reporting = E_ALL\n").unwrap();
        served
            .site
            .settings
            .php
            .insert("error_reporting".into(), "E_ALL & ~E_DEPRECATED".into());
        served
            .site
            .settings
            .php
            .insert("error_log".into(), "C:/logs/a;b.log".into());
        let spec = php_process(&home, "8.4", &install, Os::Linux, Some(&served)).unwrap();
        assert_eq!(spec.id, "php-8.4-app.stack");
        assert_eq!(spec.ports, vec![9200]);
        let own =
            std::fs::read_to_string(home.join("config/php/8.4/sites/app.stack/php.ini")).unwrap();
        assert!(own.contains("memory_limit = 512M\n"), "{own}");
        assert!(own.ends_with(
            "error_log = \"C:/logs/a;b.log\"\nerror_reporting = E_ALL & ~E_DEPRECATED\nmemory_limit = 1G\n"
        ), "{own}");
        let text = caddy_sites(std::slice::from_ref(&served));
        assert!(text.contains("php_fastcgi 127.0.0.1:9200"), "{text}");
    }

    #[test]
    fn runs_a_sites_own_command() {
        let home = crate::testutil::tempdir();
        let mut site = Site {
            name: "api".into(),
            tld: ".stack".into(),
            path: home.join("api"),
            runtime: SiteRuntime::Node {
                version: "22".into(),
                port: 4000,
            },
            https: true,
            dev_server: false,
            settings: Default::default(),
        };
        site.settings.command = Some("npm run start".into());
        site.settings.env.insert("API_KEY".into(), "local".into());
        let served = from_site(site, false, &RuntimeManager::new(&home));
        let specs = dev_servers(&home, &[served]);
        assert_eq!(specs.len(), 1);
        let spec = &specs[0];
        assert_eq!(spec.id, "dev-api");
        assert_eq!(spec.ports, vec![4000]);
        assert_eq!(spec.args.last().map(String::as_str), Some("npm run start"));
        let env: std::collections::HashMap<_, _> = spec.env.iter().cloned().collect();
        assert_eq!(env["PORT"], "4000");
        assert_eq!(env["API_KEY"], "local");
        assert!(env.contains_key("PATH"));
    }

    #[test]
    fn writes_php_settings_once() {
        let home = crate::testutil::tempdir();
        let install = home.join("runtimes/php/8.4");
        let spec = php_process(&home, "8.4", &install, Os::Linux, None).unwrap();
        assert_eq!(spec.id, "php-8.4");
        assert_eq!(spec.ports, vec![9084]);
        assert!(spec.program.ends_with("bin/php-fpm"));
        let fpm = std::fs::read_to_string(home.join("config/php/8.4/php-fpm.conf")).unwrap();
        assert!(fpm.contains("listen = 127.0.0.1:9084"));

        let ini = home.join("config/php/8.4/php.ini");
        std::fs::write(&ini, "memory_limit = 1G\n").unwrap();
        php_process(&home, "8.4", &install, Os::Linux, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "memory_limit = 1G\n"
        );

        touch(&install.join("ext/php_mbstring.dll"));
        let windows = php_process(&home, "8.3", &install, Os::Windows, None).unwrap();
        assert!(windows.program.ends_with("php-cgi.exe"));
        let ini = std::fs::read_to_string(home.join("config/php/8.3/php.ini")).unwrap();
        assert!(ini.contains("extension=mbstring"), "{ini}");
        assert!(!ini.contains("extension=curl"), "{ini}");
        assert!(ini.contains("max_execution_time = 300\n"), "{ini}");
        assert!(ini.contains("opcache.file_cache = "), "{ini}");
        assert!(home.join("config/php/8.3/opcache").is_dir());
        assert!(windows.env.iter().any(|(k, _)| k == "PHP_FCGI_CHILDREN"));
    }

    #[test]
    fn fewer_php_workers_with_little_memory() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert_eq!(windows_php_workers(Some(6 * GB)), 4);
        // "8 GB" computers report a little less.
        assert_eq!(windows_php_workers(Some(8 * GB - 200 * 1024 * 1024)), 6);
        assert_eq!(windows_php_workers(Some(16 * GB)), 6);
        assert_eq!(windows_php_workers(None), 6);
    }

    #[test]
    fn brings_old_php_settings_up_to_date() {
        let cache = Path::new("C:/stackyard/config/php/8.3/opcache");
        let old = "; Created by Stackyard with development defaults. Your edits are kept.\n\
                   memory_limit = 1G\n\
                   max_execution_time = 120\n\
                   ;opcache.enable = 0\n\
                   zend_extension=opcache\n";
        let new = upgrade_php_ini(old, cache, Os::Windows).unwrap();
        assert!(new.contains("memory_limit = 1G\n"), "{new}");
        assert!(!new.contains("memory_limit = 512M"), "{new}");
        assert!(new.contains("max_execution_time = 300\n"), "{new}");
        assert!(!new.contains("opcache.enable = 1"), "{new}");
        assert!(new.contains("realpath_cache_size = 16M\n"), "{new}");
        assert!(new.contains("user_ini.cache_ttl = 5\n"), "{new}");
        assert!(new.contains("opcache.memory_consumption = 256\n"), "{new}");
        assert!(
            new.contains("opcache.file_cache = \"C:/stackyard/config/php/8.3/opcache\"\n"),
            "{new}"
        );
        assert_eq!(upgrade_php_ini(&new, cache, Os::Windows), None);
        // A php.ini the user wrote is theirs.
        assert_eq!(
            upgrade_php_ini("memory_limit = 1G\n", cache, Os::Windows),
            None
        );
    }
}
