//! Checks a running site the way a visitor would: it follows the site's
//! own links from the start page (up to [`MAX_PAGES`] pages) and reports
//! broken links, slow or heavy pages and the usual SEO gaps (no title, no
//! description, no or several `<h1>`, images without `alt`, no `lang`).
//! The same walk can save the site as plain HTML files (a static export),
//! with links between its pages made relative so the folder works anywhere.
//!
//! Only the site's own address is followed. Links to other sites are
//! checked once each (a HEAD request) and never followed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::{Error, Result};

pub const MAX_PAGES: usize = 200;
/// Pages slower than this to answer are listed.
const SLOW_MS: u64 = 800;
/// Pages heavier than this (HTML only) are listed.
const HEAVY_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Default, Serialize)]
pub struct PageReport {
    pub url: String,
    pub status: u16,
    pub ms: u64,
    pub bytes: u64,
    pub title: Option<String>,
    /// SEO and speed notes for this page, plain sentences.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrokenLink {
    pub url: String,
    /// The page the link is on.
    pub on: String,
    /// The answer's status, 0 when there was none.
    pub status: u16,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub start: String,
    pub pages: Vec<PageReport>,
    pub broken: Vec<BrokenLink>,
    /// More pages were found than were checked.
    pub cut: bool,
    /// Where a static export was saved.
    pub exported: Option<String>,
    /// Files written by an export.
    pub files: usize,
}

/// Every `href`, `src` and first `srcset` address in an HTML page.
pub fn links(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    for attr in ["href", "src", "srcset"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(attr) {
            let start = from + at;
            from = start + attr.len();
            // A whole attribute name: preceded by whitespace.
            if !lower[..start].ends_with(|c: char| c.is_whitespace()) {
                continue;
            }
            let rest = lower[from..].trim_start();
            if !rest.starts_with('=') {
                continue;
            }
            let value_at = html.len() - rest.len() + 1;
            let value = html[value_at..].trim_start();
            let (quote, body) = match value.chars().next() {
                Some(q @ ('"' | '\'')) => (Some(q), &value[1..]),
                _ => (None, value),
            };
            let end = match quote {
                Some(q) => body.find(q),
                None => body.find(|c: char| c.is_whitespace() || c == '>'),
            }
            .unwrap_or(body.len());
            let mut link = body[..end].trim().to_string();
            if attr == "srcset" {
                link = link
                    .split(',')
                    .next()
                    .and_then(|first| first.split_whitespace().next())
                    .unwrap_or("")
                    .to_string();
            }
            let link = link.replace("&amp;", "&");
            if !link.is_empty() {
                out.push(link);
            }
        }
    }
    out
}

/// `link` found on `page`, as a full address without its `#part`; `None`
/// for mail, phone, script and data links.
pub fn resolve(page: &str, link: &str) -> Option<String> {
    let link = link.split('#').next()?.trim();
    if link.is_empty() {
        return None;
    }
    let lower = link.to_ascii_lowercase();
    if ["mailto:", "tel:", "javascript:", "data:", "about:", "blob:"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return None;
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(link.to_string());
    }
    let (scheme, rest) = page.split_once("://")?;
    let host_end = rest.find('/').unwrap_or(rest.len());
    let origin = format!("{scheme}://{}", &rest[..host_end]);
    if let Some(rest) = link.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    if link.starts_with('/') {
        return Some(format!("{origin}{link}"));
    }
    if link.starts_with('?') {
        let base = page.split('?').next().unwrap_or(page);
        return Some(format!("{base}{link}"));
    }
    let path = &rest[host_end..];
    let path = path.split('?').next().unwrap_or("");
    let dir = match path.rfind('/') {
        Some(i) => &path[..=i],
        None => "/",
    };
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in link.split('/') {
        match part {
            "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let ends_dir = link.ends_with('/');
    let mut joined = parts.join("/");
    if ends_dir && !joined.ends_with('/') {
        joined.push('/');
    }
    Some(format!("{origin}/{joined}"))
}

fn origin(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    let host_end = rest.find('/').unwrap_or(rest.len());
    format!("{scheme}://{}", rest[..host_end].to_ascii_lowercase())
}

fn between<'a>(html: &'a str, lower: &str, open: &str, close: &str) -> Option<&'a str> {
    let at = lower.find(open)?;
    let start = at + lower[at..].find('>')? + 1;
    let end = start + lower[start..].find(close)?;
    Some(html[start..end].trim())
}

/// SEO notes for a page's HTML.
pub fn seo_notes(html: &str) -> (Option<String>, Vec<String>) {
    let lower = html.to_ascii_lowercase();
    let mut notes = Vec::new();
    let title = between(html, &lower, "<title", "</title>")
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty());
    match &title {
        None => notes.push("No <title>.".to_string()),
        Some(t) if t.chars().count() > 65 => notes.push(format!(
            "The title is long ({} characters; about 60 show in search results).",
            t.chars().count()
        )),
        _ => {}
    }
    let described = lower.contains("name=\"description\"") || lower.contains("name='description'");
    if !described {
        notes.push("No meta description.".into());
    }
    let h1 = lower.matches("<h1").count();
    if h1 == 0 {
        notes.push("No <h1> heading.".into());
    } else if h1 > 1 {
        notes.push(format!("{h1} <h1> headings; one is usual."));
    }
    let mut no_alt = 0;
    let mut from = 0;
    while let Some(at) = lower[from..].find("<img") {
        let start = from + at;
        let end = start + lower[start..].find('>').unwrap_or(lower.len() - start);
        if !lower[start..end].contains(" alt") {
            no_alt += 1;
        }
        from = end.max(start + 4);
    }
    if no_alt > 0 {
        notes.push(format!("{no_alt} images without alt text."));
    }
    let html_tag = lower.find("<html").map(|at| {
        let end = at + lower[at..].find('>').unwrap_or(0);
        &lower[at..end]
    });
    if html_tag.is_some_and(|t| !t.contains("lang=")) {
        notes.push("The <html> tag has no lang.".into());
    }
    if !lower.contains("name=\"viewport\"") && !lower.contains("name='viewport'") {
        notes.push("No viewport meta tag, so phones show it zoomed out.".into());
    }
    (title, notes)
}

/// The agent for the site itself. Local `https://` sites carry
/// certificates from the web server's own authority, so its root
/// certificate (`local_root`) is what they are checked against.
fn site_agent(local_root: Option<&Path>) -> ureq::Agent {
    use ureq::tls::{Certificate, RootCerts};
    let roots = local_root
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|pem| Certificate::from_pem(&pem).ok())
        .map_or(RootCerts::PlatformVerifier, |cert| {
            RootCerts::new_with_certs(&[cert])
        });
    agent(roots)
}

/// The agent for links to other sites, checked against the system's own
/// trusted certificates.
fn outside_agent() -> ureq::Agent {
    agent(ureq::tls::RootCerts::PlatformVerifier)
}

fn agent(roots: ureq::tls::RootCerts) -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(roots).build())
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .max_redirects(5)
        .user_agent(concat!(
            "Stackyard/",
            env!("CARGO_PKG_VERSION"),
            " site check"
        ))
        .build()
        .into()
}

/// What a walk does with each page and file.
pub trait Visit {
    /// A page or file of the site with its body.
    fn saw(&mut self, _url: &str, _content_type: &str, _body: &[u8]) {}
}

struct NoVisit;
impl Visit for NoVisit {}

/// Walks the site from `start`. `progress` gets each page as it is checked.
/// `local_root` is the web server's root certificate, for `https://` sites.
pub fn check(
    start: &str,
    local_root: Option<&Path>,
    progress: &mut dyn FnMut(&str, usize),
) -> Result<Report> {
    walk(start, local_root, false, &mut NoVisit, progress)
}

fn walk(
    start: &str,
    local_root: Option<&Path>,
    assets: bool,
    visit: &mut dyn Visit,
    progress: &mut dyn FnMut(&str, usize),
) -> Result<Report> {
    if !(start.starts_with("http://") || start.starts_with("https://")) {
        return Err(Error::Shell(format!("{start} is not a web address")));
    }
    let agent = site_agent(local_root);
    let home = origin(start);
    let mut report = Report {
        start: start.to_string(),
        ..Report::default()
    };
    let mut queue: VecDeque<(String, String)> =
        VecDeque::from([(start.to_string(), String::new())]);
    let mut seen: BTreeSet<String> = BTreeSet::from([start.to_string()]);
    let mut outside: BTreeMap<String, Vec<String>> = BTreeMap::new();
    while let Some((url, from_page)) = queue.pop_front() {
        if report.pages.len() >= MAX_PAGES {
            report.cut = true;
            break;
        }
        progress(&url, report.pages.len() + 1);
        let started = Instant::now();
        let answer = agent.get(&url).call();
        let ms = started.elapsed().as_millis() as u64;
        let mut response = match answer {
            Ok(r) => r,
            // Not even the start page answered: nothing to report on.
            Err(e) if from_page.is_empty() => {
                return Err(Error::Shell(format!(
                    "could not open {url}: {e}. Is the web server running?"
                )));
            }
            Err(e) => {
                report.broken.push(BrokenLink {
                    url: url.clone(),
                    on: from_page,
                    status: 0,
                    error: Some(e.to_string()),
                });
                continue;
            }
        };
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if status >= 400 {
            report.broken.push(BrokenLink {
                url: url.clone(),
                on: from_page,
                status,
                error: None,
            });
            continue;
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(50 * 1024 * 1024)
            .read_to_vec()
            .unwrap_or_default();
        visit.saw(&url, &content_type, &body);
        if !content_type.contains("text/html") {
            continue;
        }
        let html = String::from_utf8_lossy(&body);
        let (title, mut notes) = seo_notes(&html);
        if ms > SLOW_MS {
            notes.push(format!("Slow: answered in {ms} ms."));
        }
        let bytes = body.len() as u64;
        if bytes > HEAVY_BYTES {
            notes.push(format!("Heavy: {} KB of HTML.", bytes / 1024));
        }
        report.pages.push(PageReport {
            url: url.clone(),
            status,
            ms,
            bytes,
            title,
            notes,
        });
        for link in links(&html) {
            let Some(target) = resolve(&url, &link) else {
                continue;
            };
            if origin(&target) == home {
                // Files (images, CSS) are checked with a HEAD request,
                // or fetched when exporting; pages are walked.
                if seen.insert(target.clone()) {
                    if looks_like_page(&target) || assets {
                        queue.push_back((target, url.clone()));
                    } else {
                        check_file(&agent, &target, &url, &mut report);
                    }
                }
            } else if target.starts_with("http") {
                outside.entry(target).or_default().push(url.clone());
            }
        }
    }
    // Links to other sites, once each, at most 100 of them.
    let agent = outside_agent();
    for (target, pages) in outside.into_iter().take(100) {
        let answer = agent.head(&target).call();
        let (status, error) = match answer {
            Ok(r) => (r.status().as_u16(), None),
            Err(e) => (0, Some(e.to_string())),
        };
        // Some servers refuse HEAD; only a missing page counts.
        if status == 404 || status == 410 || error.is_some() {
            report.broken.push(BrokenLink {
                url: target,
                on: pages[0].clone(),
                status,
                error,
            });
        }
    }
    Ok(report)
}

fn check_file(agent: &ureq::Agent, url: &str, on: &str, report: &mut Report) {
    match agent.head(url).call() {
        Ok(r) if r.status().as_u16() < 400 => {}
        Ok(r) => report.broken.push(BrokenLink {
            url: url.into(),
            on: on.into(),
            status: r.status().as_u16(),
            error: None,
        }),
        Err(e) => report.broken.push(BrokenLink {
            url: url.into(),
            on: on.into(),
            status: 0,
            error: Some(e.to_string()),
        }),
    }
}

/// Addresses that end in a file extension other than a page's are files.
fn looks_like_page(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    let last = path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        None => true,
        Some((_, ext)) => matches!(
            ext.to_ascii_lowercase().as_str(),
            "html" | "htm" | "php" | "asp" | "aspx"
        ),
    }
}

// ---------------------------------------------------------------------------
// Static export

/// Where a site address is saved in the export folder: pages as
/// `<path>/index.html`, files under their own path.
pub fn local_path(url: &str, content_type: &str) -> Option<PathBuf> {
    let (_, rest) = url.split_once("://")?;
    let path = rest.find('/').map_or("/", |i| &rest[i..]);
    let (path, query) = match path.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path, None),
    };
    let mut parts: Vec<String> = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part == ".." || part == "." || part.contains(['\\', ':']) {
            return None;
        }
        parts.push(part.to_string());
    }
    let html = content_type.contains("text/html");
    if let Some(q) = query.filter(|q| !q.is_empty()) {
        // `?page=2` becomes its own folder, so it doesn't overwrite.
        let safe: String = q
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        match parts.last_mut() {
            Some(last) if !html => last.push_str(&format!("-{safe}")),
            _ => parts.push(format!("q-{safe}")),
        }
    }
    let last_is_file = parts
        .last()
        .is_some_and(|p| p.contains('.') && !p.ends_with(".php"));
    if html && !last_is_file {
        parts.push("index.html".into());
    } else if html {
        if let Some(last) = parts.last_mut() {
            if !last.ends_with(".html") && !last.ends_with(".htm") {
                last.push_str(".html");
            }
        }
    } else if parts.is_empty() {
        return None;
    }
    Some(parts.iter().collect())
}

struct Export {
    dir: PathBuf,
    origin: String,
    files: usize,
    error: Option<Error>,
}

impl Visit for Export {
    fn saw(&mut self, url: &str, content_type: &str, body: &[u8]) {
        let Some(rel) = local_path(url, content_type) else {
            return;
        };
        let depth = rel.components().count().saturating_sub(1);
        let up = if depth == 0 {
            "./".to_string()
        } else {
            "../".repeat(depth)
        };
        let data: Vec<u8> =
            if content_type.contains("text/html") || content_type.contains("text/css") {
                // Links to this site become relative, so the folder works
                // from any address or straight from disk.
                let text = String::from_utf8_lossy(body);
                let mut text = text.replace(&format!("{}/", self.origin), &up);
                let bare = self
                    .origin
                    .split_once("://")
                    .map(|(_, h)| format!("//{h}/"));
                if let Some(bare) = bare {
                    text = text.replace(&bare, &up);
                }
                text.into_bytes()
            } else {
                body.to_vec()
            };
        let path = self.dir.join(&rel);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, data));
        match written {
            Ok(()) => self.files += 1,
            Err(source) => {
                self.error.get_or_insert(Error::Io { path, source });
            }
        }
    }
}

/// Saves the site at `start` as plain files in `dir` (which must be new or
/// empty), following its own links and fetching its own files.
pub fn export(
    start: &str,
    local_root: Option<&Path>,
    dir: &Path,
    progress: &mut dyn FnMut(&str, usize),
) -> Result<Report> {
    let has_files = dir.read_dir().is_ok_and(|mut e| e.next().is_some());
    if has_files {
        return Err(Error::Shell(format!(
            "{} is not empty; pick a new or empty folder",
            dir.display()
        )));
    }
    std::fs::create_dir_all(dir).map_err(|source| Error::Io {
        path: dir.to_owned(),
        source,
    })?;
    let mut visit = Export {
        dir: dir.to_owned(),
        origin: origin(start),
        files: 0,
        error: None,
    };
    let mut report = walk(start, local_root, true, &mut visit, progress)?;
    if let Some(e) = visit.error {
        return Err(e);
    }
    report.exported = Some(dir.display().to_string());
    report.files = visit.files;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn finds_links() {
        let html = r#"<a href="/about">About</a> <img src='logo.png' srcset="a.png 1x, b.png 2x">
            <a data-href="x" href=plain.html>p</a> <a href="mailto:a@b">m</a> <link href="/s.css?v=1&amp;x=2">"#;
        let found = links(html);
        assert!(found.contains(&"/about".to_string()));
        assert!(found.contains(&"logo.png".to_string()));
        assert!(found.contains(&"a.png".to_string()));
        assert!(found.contains(&"plain.html".to_string()));
        assert!(found.contains(&"/s.css?v=1&x=2".to_string()));
        assert!(!found.contains(&"x".to_string()));
    }

    #[test]
    fn resolves_addresses() {
        let page = "https://shop.stack/blog/post/";
        assert_eq!(resolve(page, "/about").unwrap(), "https://shop.stack/about");
        assert_eq!(
            resolve(page, "../x.png").unwrap(),
            "https://shop.stack/blog/x.png"
        );
        assert_eq!(
            resolve(page, "img/a.png#top").unwrap(),
            "https://shop.stack/blog/post/img/a.png"
        );
        assert_eq!(
            resolve(page, "//cdn.example.com/a.js").unwrap(),
            "https://cdn.example.com/a.js"
        );
        assert_eq!(
            resolve(page, "?page=2").unwrap(),
            "https://shop.stack/blog/post/?page=2"
        );
        assert_eq!(
            resolve("https://shop.stack", "a").unwrap(),
            "https://shop.stack/a"
        );
        assert!(resolve(page, "#top").is_none());
        assert!(resolve(page, "mailto:x@y").is_none());
    }

    #[test]
    fn seo_gaps() {
        let (title, notes) = seo_notes("<html><head></head><body><img src=a></body></html>");
        assert!(title.is_none());
        assert_eq!(notes.len(), 6, "{notes:?}");
        let good = r#"<html lang="en"><head><title>Shop</title><meta name="description" content="x"><meta name="viewport" content="w"></head><body><h1>Hi</h1><img src=a alt="b"></body></html>"#;
        let (title, notes) = seo_notes(good);
        assert_eq!(title.as_deref(), Some("Shop"));
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn local_paths_for_export() {
        assert_eq!(
            local_path("https://s.stack/", "text/html").unwrap(),
            PathBuf::from("index.html")
        );
        assert_eq!(
            local_path("https://s.stack/about/", "text/html").unwrap(),
            PathBuf::from("about/index.html")
        );
        assert_eq!(
            local_path("https://s.stack/a.css?v=2", "text/css").unwrap(),
            PathBuf::from("a.css-v-2")
        );
        assert_eq!(
            local_path("https://s.stack/blog/?page=2", "text/html").unwrap(),
            PathBuf::from("blog/q-page-2/index.html")
        );
        assert!(local_path("https://s.stack/../x", "text/html").is_none());
    }

    /// A tiny site: `/` links to `/about`, a missing page and a picture.
    fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten().take(20) {
                let mut stream = stream;
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let head = req.starts_with("HEAD");
                let (status, kind, body) = match path.as_str() {
                    "/" => ("200 OK", "text/html", format!("<html><title>Home</title><a href=\"/about\">a</a><a href=\"/gone\">g</a><img src=\"/p.png\" alt=x><a href=\"http://127.0.0.1:{port}/about\">abs</a></html>")),
                    "/about" => ("200 OK", "text/html", "<html><title>About</title><a href=\"/\">home</a></html>".to_string()),
                    "/p.png" => ("200 OK", "image/png", "PNG".to_string()),
                    _ => ("404 Not Found", "text/html", "no".to_string()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    if head { "" } else { &body }
                );
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    #[test]
    fn walks_a_site_and_exports_it() {
        let start = serve();
        let report = check(&start, None, &mut |_, _| {}).unwrap();
        assert_eq!(report.pages.len(), 2, "{report:?}");
        assert_eq!(report.broken.len(), 1, "{report:?}");
        assert!(report.broken[0].url.ends_with("/gone"));
        assert_eq!(report.broken[0].status, 404);

        let start = serve();
        let dir = crate::testutil::tempdir().join("out");
        let report = export(&start, None, &dir, &mut |_, _| {}).unwrap();
        assert_eq!(report.files, 3, "{report:?}");
        let home = std::fs::read_to_string(dir.join("index.html")).unwrap();
        assert!(home.contains("href=\"./about\""), "{home}");
        assert!(dir.join("about/index.html").is_file());
        assert!(dir.join("p.png").is_file());
        assert!(
            export(&start, None, &dir, &mut |_, _| {}).is_err(),
            "not over files"
        );
    }
}
