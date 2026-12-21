//! What an AI coding tool needs to know about a site on this computer, in
//! the site's `AGENTS.md` (read by Codex, Cursor, Claude Code via a link,
//! and others), and the requests noted beside the site's preview, in
//! `.stackyard-requests.md`.
//!
//! Stackyard writes only its own part of `AGENTS.md`, between two marker
//! lines, so the rest of the file stays the project's. Both files are kept
//! out of pushes to live servers (see `remote::ignore`) and do not reload
//! the preview (see `watch`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sites::Site;
use crate::{Error, Result};

const START: &str = "<!-- stackyard:start -->";
const END: &str = "<!-- stackyard:end -->";
const REQUESTS: &str = ".stackyard-requests.md";

/// Facts about the site's local setup, gathered by the caller.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub url: String,
    /// `PHP 8.4`, `Node 22`, `Static`.
    pub runtime: String,
    pub framework: Option<String>,
    /// The folder the web server serves, relative to the project.
    pub root: String,
    /// `(name, server name, port)`, e.g. `("shop", "MySQL", 3306)`.
    pub database: Option<(String, String, u16)>,
    /// `http://127.0.0.1:8025` while Mailpit is on.
    pub mail: Option<String>,
    pub wordpress: bool,
    /// The user's own rules for every project (see [`load_rules`]).
    pub rules: Option<String>,
}

/// Stackyard's part of AGENTS.md, markers included.
pub fn section(site: &Site, facts: &Facts) -> String {
    let mut s = String::new();
    s.push_str(START);
    s.push_str("\n## Local development (Stackyard)\n\n");
    s.push_str(&format!(
        "This project runs locally in Stackyard at {} ({}{}).\n",
        facts.url,
        facts.runtime,
        facts
            .framework
            .as_deref()
            .map(|f| format!(", {f}"))
            .unwrap_or_default()
    ));
    if !facts.root.is_empty() && facts.root != "." {
        s.push_str(&format!(
            "The web server serves the `{}` folder.\n",
            facts.root
        ));
    }
    s.push_str("\n- In Stackyard's terminal or `stackyard shell`, `php`, `composer`, `node`, `npm` and the rest are the versions this site uses; `stackyard which` shows which one runs.\n");
    s.push_str("- `stackyard status` shows what is running; `stackyard logs <service>` shows a service's log.\n");
    if let Some((name, server, port)) = &facts.database {
        s.push_str(&format!(
            "- Database: `{name}` on {server} at 127.0.0.1:{port}, user `root` with no password. `stackyard db` lists, backs up and restores databases.\n"
        ));
    }
    if facts.wordpress {
        s.push_str("- WordPress: `stackyard wp <command>` runs WP-CLI for this site. Don't change `siteurl`/`home`.\n");
    }
    if let Some(mail) = &facts.mail {
        s.push_str(&format!(
            "- Mail the site sends is caught by Mailpit: {mail}\n"
        ));
    }
    s.push_str("- Requests noted beside the site's preview in Stackyard are in `.stackyard-requests.md`; tick them off there when done.\n");
    s.push_str("- Don't commit `.stackyard-requests.md` or put secrets in this file.\n");
    s.push_str(&format!("- Site name in Stackyard: `{}`.\n", site.domain()));
    if let Some(rules) = facts
        .rules
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        s.push_str("\n## Rules for every project\n\n");
        s.push_str(rules);
        s.push('\n');
    }
    s.push_str(END);
    s.push('\n');
    s
}

/// `text` with Stackyard's part replaced, or added at the end.
pub fn merged(text: &str, section: &str) -> String {
    match (text.find(START), text.find(END)) {
        (Some(a), Some(b)) if b > a => {
            let after = &text[b + END.len()..];
            let after = after.strip_prefix('\n').unwrap_or(after);
            format!("{}{section}{after}", &text[..a])
        }
        _ if text.trim().is_empty() => format!("# AGENTS.md\n\n{section}"),
        _ => format!("{}\n\n{section}", text.trim_end()),
    }
}

pub fn agents_file(project: &Path) -> PathBuf {
    project.join("AGENTS.md")
}

/// Writes (or brings up to date) Stackyard's part of the site's AGENTS.md.
pub fn write(site: &Site, facts: &Facts) -> Result<PathBuf> {
    let path = agents_file(&site.path);
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    let after = merged(&before, &section(site, facts));
    if after != before {
        std::fs::write(&path, after).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
    }
    link_claude(&site.path)?;
    Ok(path)
}

const RULES: &str = "ai-rules.md";
const CLAUDE_LINK: &str = "@AGENTS.md";

/// The user's own rules for AI tools, kept once in Stackyard's data folder
/// and copied into Stackyard's part of every site's AGENTS.md.
pub fn load_rules(home: &Path) -> String {
    std::fs::read_to_string(home.join(RULES)).unwrap_or_default()
}

pub fn save_rules(home: &Path, text: &str) -> Result<()> {
    let path = home.join(RULES);
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    let result = if text.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        std::fs::write(&path, format!("{text}\n"))
    };
    result.map_err(|source| Error::Io { path, source })
}

/// Claude Code reads CLAUDE.md, not AGENTS.md: makes the site's CLAUDE.md
/// load AGENTS.md with an `@AGENTS.md` line, adding the file or the line
/// only when missing. Returns whether it changed anything.
pub fn link_claude(project: &Path) -> Result<bool> {
    let path = project.join("CLAUDE.md");
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    if before.lines().any(|l| l.trim() == CLAUDE_LINK) {
        return Ok(false);
    }
    let after = if before.trim().is_empty() {
        format!("{CLAUDE_LINK}\n")
    } else {
        format!("{}\n\n{CLAUDE_LINK}\n", before.trim_end())
    };
    std::fs::write(&path, after).map_err(|source| Error::Io { path, source })?;
    Ok(true)
}

/// Whether AGENTS.md has Stackyard's part.
pub fn has_section(project: &Path) -> bool {
    std::fs::read_to_string(agents_file(project)).is_ok_and(|t| t.contains(START))
}

// ---------------------------------------------------------------------------
// Requests noted beside the preview

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// The page it is about, e.g. `/about/`.
    pub page: String,
    pub text: String,
    pub done: bool,
}

fn requests_file(project: &Path) -> PathBuf {
    project.join(REQUESTS)
}

/// The requests in `.stackyard-requests.md`: lines `- [ ] /page: text`.
pub fn requests(project: &Path) -> Vec<Request> {
    let Ok(text) = std::fs::read_to_string(requests_file(project)) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (done, rest) = if let Some(r) = line.strip_prefix("- [ ] ") {
                (false, r)
            } else {
                let r = line
                    .strip_prefix("- [x] ")
                    .or_else(|| line.strip_prefix("- [X] "))?;
                (true, r)
            };
            let (page, text) = match rest.split_once(": ") {
                Some((p, t)) if p.starts_with('/') && !p.contains(' ') => {
                    (p.to_string(), t.to_string())
                }
                _ => ("/".to_string(), rest.to_string()),
            };
            Some(Request { page, text, done })
        })
        .collect()
}

pub fn save_requests(project: &Path, list: &[Request]) -> Result<()> {
    let path = requests_file(project);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|source| Error::Io {
            path: dir.to_owned(),
            source,
        })?;
    }
    let mut text = String::from(
        "# Requests from the preview\n\nNoted beside the site's preview in Stackyard. Tick each one when it is done.\n\n",
    );
    for r in list {
        let one_line = r.text.replace(['\r', '\n'], " ");
        text.push_str(&format!(
            "- [{}] {}: {}\n",
            if r.done { "x" } else { " " },
            r.page,
            one_line.trim()
        ));
    }
    std::fs::write(&path, text).map_err(|source| Error::Io { path, source })
}

/// The open requests as a prompt for an AI tool.
pub fn prompt(site: &Site, list: &[Request]) -> String {
    let open: Vec<&Request> = list.iter().filter(|r| !r.done).collect();
    let mut s = format!(
        "Please make these changes to the site {} (see AGENTS.md for the local setup):\n",
        site.url()
    );
    for r in open {
        s.push_str(&format!("- On {}: {}\n", r.page, r.text));
    }
    s.push_str("When one is done, tick it in .stackyard-requests.md.");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::SiteRuntime;

    fn site(path: PathBuf) -> Site {
        Site {
            name: "shop".into(),
            tld: ".stack".into(),
            path,
            runtime: SiteRuntime::Php {
                version: "8.4".into(),
            },
            https: true,
            dev_server: false,
            settings: Default::default(),
        }
    }

    #[test]
    fn writes_only_its_own_part() {
        let dir = crate::testutil::tempdir();
        let s = site(dir.clone());
        let facts = Facts {
            url: "https://shop.stack".into(),
            runtime: "PHP 8.4".into(),
            framework: Some("WordPress".into()),
            root: ".".into(),
            database: Some(("shop".into(), "MySQL".into(), 3306)),
            mail: None,
            wordpress: true,
            rules: None,
        };
        std::fs::write(dir.join("AGENTS.md"), "# Rules\n\nUse tabs.\n").unwrap();
        write(&s, &facts).unwrap();
        let text = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
        assert!(
            text.starts_with("# Rules\n\nUse tabs.\n\n<!-- stackyard:start -->"),
            "{text}"
        );
        assert!(text.contains("`shop` on MySQL at 127.0.0.1:3306"));
        assert!(text.contains("stackyard wp"));
        // Again, with a change: replaced in place, the rest kept.
        std::fs::write(dir.join("AGENTS.md"), format!("{text}\nMore rules.\n")).unwrap();
        let facts = Facts {
            runtime: "PHP 8.5".into(),
            ..facts
        };
        write(&s, &facts).unwrap();
        let again = std::fs::read_to_string(dir.join("AGENTS.md")).unwrap();
        assert_eq!(again.matches(START).count(), 1);
        assert!(again.contains("PHP 8.5") && !again.contains("PHP 8.4"));
        assert!(again.trim_end().ends_with("More rules."), "{again}");
        assert!(has_section(&dir));
    }

    #[test]
    fn rules_go_into_its_part_and_claude_md_loads_it() {
        let dir = crate::testutil::tempdir();
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(load_rules(&home), "");
        save_rules(&home, "Write tests first.\r\nNo jQuery.\n\n").unwrap();
        assert_eq!(load_rules(&home), "Write tests first.\nNo jQuery.\n");
        let s = site(dir.clone());
        let facts = Facts {
            url: "https://shop.stack".into(),
            runtime: "PHP 8.4".into(),
            rules: Some(load_rules(&home)),
            ..Default::default()
        };
        let part = section(&s, &facts);
        assert!(part.contains("## Rules for every project\n\nWrite tests first.\nNo jQuery.\n<!-- stackyard:end -->"), "{part}");
        save_rules(&home, "  ").unwrap();
        assert!(!home.join(RULES).exists());

        assert!(link_claude(&dir).unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
            "@AGENTS.md\n"
        );
        assert!(!link_claude(&dir).unwrap());
        std::fs::write(dir.join("CLAUDE.md"), "# Mine\n").unwrap();
        assert!(link_claude(&dir).unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("CLAUDE.md")).unwrap(),
            "# Mine\n\n@AGENTS.md\n"
        );
    }

    #[test]
    fn keeps_requests() {
        let dir = crate::testutil::tempdir();
        assert!(requests(&dir).is_empty());
        let list = vec![
            Request {
                page: "/about/".into(),
                text: "Make the header\nsticky".into(),
                done: false,
            },
            Request {
                page: "/".into(),
                text: "Bigger logo".into(),
                done: true,
            },
        ];
        save_requests(&dir, &list).unwrap();
        let back = requests(&dir);
        assert_eq!(back[0].text, "Make the header sticky");
        assert_eq!(back[0].page, "/about/");
        assert!(back[1].done);
        let p = prompt(&site(dir), &back);
        assert!(p.contains("On /about/: Make the header sticky"));
        assert!(!p.contains("Bigger logo"));
    }
}
