//! The ignore list: files and folders that never go to a server, nor come
//! back from one, whichever way a site's files are copied (Upload and
//! Download, a WordPress push or pull, putting a site on a host).
//!
//! There is one list for every site, which starts as [`DEFAULTS`] and can
//! be changed in Settings, and each site can add to it. A site's entry that
//! starts with `!` takes a name off the list for that site only, e.g.
//! `!.htpasswd`.
//!
//! A pattern without `/` is a file or folder name and matches anywhere
//! (`*` and `?` work); one with `/` is a path from the top of the site's
//! folder, e.g. `storage/logs`. See [`super::sync::skipped`].

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::settings::Settings;
use crate::sites::SiteStore;

/// What no live server needs: version control, packages, editor and AI
/// tool folders, secrets and logs.
pub const DEFAULTS: &[&str] = &[
    // Version control
    ".git",
    ".svn",
    ".hg",
    ".gitignore",
    ".gitattributes",
    ".gitmodules",
    ".github",
    ".gitlab-ci.yml",
    // Packages and build caches
    "node_modules",
    ".npm",
    ".yarn",
    ".pnpm-store",
    ".cache",
    ".parcel-cache",
    ".sass-cache",
    // AI coding tools
    ".claude",
    ".skills",
    ".impeccable",
    ".cursor",
    ".windsurf",
    ".codex",
    ".gemini",
    ".aider*",
    ".continue",
    ".cline",
    ".clinerules",
    ".roo",
    ".kiro",
    ".junie",
    ".agents",
    ".mcp.json",
    ".cursorrules",
    ".windsurfrules",
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    "GEMINI.md",
    ".stackyard-requests.md",
    // Editors
    ".vscode",
    ".idea",
    ".fleet",
    ".zed",
    ".devcontainer",
    ".editorconfig",
    "*.swp",
    // Secrets
    ".env",
    ".env.*",
    "*.pem",
    "id_rsa",
    "id_rsa.pub",
    "id_ed25519",
    "id_ed25519.pub",
    ".npmrc",
    // Logs and system files
    "*.log",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
];

/// The ignore list as kept in `settings.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UploadIgnore {
    /// The list for every site; `None` is [`DEFAULTS`], so names added to
    /// them later reach people who never changed theirs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all: Option<Vec<String>>,
    /// Each site's own entries, by domain. `!name` takes a name off.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sites: BTreeMap<String, Vec<String>>,
}

impl UploadIgnore {
    pub fn is_empty(&self) -> bool {
        *self == UploadIgnore::default()
    }

    /// The list for every site.
    pub fn all(&self) -> Vec<String> {
        self.all
            .clone()
            .unwrap_or_else(|| DEFAULTS.iter().map(|s| s.to_string()).collect())
    }

    /// A site's own entries.
    pub fn site(&self, domain: &str) -> Vec<String> {
        self.sites.get(domain).cloned().unwrap_or_default()
    }

    /// What is ignored for a site: the list for every site, less the
    /// site's `!` entries, plus its others.
    pub fn for_site(&self, domain: &str) -> Vec<String> {
        combine(&self.all(), &self.site(domain))
    }

    /// Changes the list for every site; `None` goes back to [`DEFAULTS`].
    pub fn set_all(&mut self, list: Option<Vec<String>>) {
        self.all = list.map(|l| clean(&l)).filter(|l| !same_as_defaults(l));
    }

    pub fn set_site(&mut self, domain: &str, list: Vec<String>) {
        let list = clean(&list);
        if list.is_empty() {
            self.sites.remove(domain);
        } else {
            self.sites.insert(domain.to_string(), list);
        }
    }
}

fn same_as_defaults(list: &[String]) -> bool {
    list.len() == DEFAULTS.len() && list.iter().zip(DEFAULTS).all(|(a, b)| a == b)
}

/// Patterns as typed made usable: `\` becomes `/`, a leading `./` or `/`
/// and a trailing `/` go, and blanks, `#` notes and repeats are dropped.
pub fn clean(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (not, rest) = match line.strip_prefix('!') {
            Some(r) => ("!", r.trim()),
            None => ("", line),
        };
        let rest = rest.replace('\\', "/");
        let rest = rest.trim_start_matches("./").trim_matches('/');
        if rest.is_empty() || rest.split('/').any(|p| p.is_empty() || p == "..") {
            continue;
        }
        let entry = format!("{not}{rest}");
        if !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

/// `all` without the names `site` takes off with `!`, then the rest of
/// `site`.
pub fn combine(all: &[String], site: &[String]) -> Vec<String> {
    let off: Vec<&str> = site.iter().filter_map(|s| s.strip_prefix('!')).collect();
    let mut out: Vec<String> = all
        .iter()
        .filter(|p| !off.contains(&p.as_str()))
        .cloned()
        .collect();
    for p in site.iter().filter(|s| !s.starts_with('!')) {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// What is ignored for a site, read from the settings in `home`. A missing
/// or damaged settings file gives the defaults: never less than them.
pub fn for_site(home: &Path, domain: &str) -> Vec<String> {
    match Settings::load_from(&home.join("settings.toml")) {
        Ok(s) => s.upload_ignore.for_site(domain),
        Err(_) => UploadIgnore::default().for_site(domain),
    }
}

/// Whether `domain` is a known site, so a site's list isn't kept for a
/// typo.
pub fn known_site(home: &Path, domain: &str) -> bool {
    SiteStore::load_from(&home.join("sites.toml"))
        .map(|s| s.list().iter().any(|x| x.domain() == domain))
        .unwrap_or(false)
}

/// The shortest ignored part of each path, e.g. `.claude/settings.json`
/// and `.claude/skills/a.md` both give `.claude`: what to show for what
/// was left out. At most `limit` of them, sorted.
pub fn collapse<'a>(
    paths: impl IntoIterator<Item = &'a String>,
    skip: &[String],
    limit: usize,
) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for path in paths {
        let mut so_far = String::new();
        for part in path.split('/') {
            if !so_far.is_empty() {
                so_far.push('/');
            }
            so_far.push_str(part);
            if super::sync::skipped(&so_far, skip) {
                out.insert(so_far);
                break;
            }
        }
        if out.len() >= limit {
            break;
        }
    }
    out.into_iter().collect()
}

/// The lines of a project's `.gitignore` that the ignore list can use:
/// `/name` and `name/` become `name`, `**/name` becomes `name`; negations
/// (`!name`) and paths with wildcards in folders are left out, as the
/// list matches names and whole paths only.
pub fn from_gitignore(folder: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(folder.join(".gitignore")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let mut p = line.trim_end_matches('/');
        while let Some(rest) = p.strip_prefix("**/") {
            p = rest;
        }
        let p = p.trim_start_matches('/');
        if p.is_empty() || p.contains("**") || p == "*" {
            continue;
        }
        if let Some((dirs, _)) = p.rsplit_once('/') {
            if dirs.contains(['*', '?', '[']) {
                continue;
            }
            if p.rsplit('/')
                .next()
                .is_some_and(|n| n.contains(['*', '?', '[']))
            {
                continue;
            }
        } else if p.contains('[') {
            continue;
        }
        out.push(p.to_string());
    }
    clean(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::sync::skipped;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn reads_what_a_gitignore_can_give() {
        let dir = crate::testutil::tempdir();
        std::fs::write(
            dir.join(".gitignore"),
            "# deps\n/vendor/\nnode_modules\n**/cache\n*.log\n!keep.log\nstorage/logs/\nsrc/*/gen.php\n**/*.tmp\n*.[oa]\n\n",
        )
        .unwrap();
        assert_eq!(
            from_gitignore(&dir),
            s(&[
                "vendor",
                "node_modules",
                "cache",
                "*.log",
                "storage/logs",
                "*.tmp"
            ])
        );
        assert!(from_gitignore(&crate::testutil::tempdir()).is_empty());
    }

    #[test]
    fn defaults_leave_out_tool_folders_and_secrets() {
        let list = UploadIgnore::default().for_site("blog.stack");
        for path in [
            ".claude/settings.json",
            "wp-content/themes/site/.claude/skills/a.md",
            ".skills/x.md",
            ".impeccable/config.json",
            "wp-content/plugins/shop/node_modules/a/index.js",
            "wp-content/themes/site/.git/HEAD",
            ".env",
            ".env.local",
            "wp-content/debug.log",
            "CLAUDE.md",
            ".aider.conf.yml",
        ] {
            assert!(skipped(path, &list), "{path} should be ignored");
        }
        for path in [
            "index.php",
            ".htaccess",
            ".user.ini",
            "wp-content/themes/site/style.css",
            ".well-known/acme-challenge/x",
            "wp-content/plugins/shop/readme.md",
        ] {
            assert!(!skipped(path, &list), "{path} should go");
        }
    }

    #[test]
    fn a_site_adds_and_takes_off() {
        let mut ignore = UploadIgnore::default();
        ignore.set_site("blog.stack", s(&["!*.log", "wp-content/uploads/big", " "]));
        let list = ignore.for_site("blog.stack");
        assert!(!skipped("wp-content/debug.log", &list));
        assert!(skipped("wp-content/uploads/big/a.mp4", &list));
        assert!(skipped(".claude/x", &list));
        // Other sites keep the whole list.
        assert!(skipped("debug.log", &ignore.for_site("shop.stack")));
        ignore.set_site("blog.stack", Vec::new());
        assert!(ignore.sites.is_empty());
    }

    #[test]
    fn the_list_for_every_site_goes_back_to_defaults() {
        let mut ignore = UploadIgnore::default();
        ignore.set_all(Some(s(&[".git", "vendor"])));
        assert_eq!(ignore.all(), s(&[".git", "vendor"]));
        ignore.set_all(Some(DEFAULTS.iter().map(|d| d.to_string()).collect()));
        assert!(ignore.is_empty());
        ignore.set_all(Some(s(&["x"])));
        ignore.set_all(None);
        assert!(ignore.is_empty());
    }

    #[test]
    fn typed_patterns_are_cleaned() {
        assert_eq!(
            clean(&s(&[
                " ./storage\\logs/ ",
                "/vendor/",
                "# a note",
                "",
                "! .env",
                "../up",
                "a//b",
                "vendor"
            ])),
            s(&["storage/logs", "vendor", "!.env"])
        );
    }

    #[test]
    fn collapse_shows_the_ignored_folder_once() {
        let list = s(&[".claude", "*.log"]);
        let paths = s(&[
            ".claude/a.json",
            ".claude/skills/b.md",
            "wp-content/debug.log",
            "index.php",
        ]);
        assert_eq!(
            collapse(&paths, &list, 10),
            s(&[".claude", "wp-content/debug.log"])
        );
    }

    #[test]
    fn settings_keep_the_list() {
        let dir = crate::testutil::tempdir();
        let file = dir.join("settings.toml");
        let mut settings = Settings::default();
        settings
            .upload_ignore
            .set_site("blog.stack", s(&["!.github", "secret"]));
        settings.save_to(&file).unwrap();
        let list = for_site(&dir, "blog.stack");
        assert!(skipped("secret/a", &list));
        assert!(!skipped(".github/workflows/x.yml", &list));
        // No settings file: the defaults.
        let empty = crate::testutil::tempdir();
        assert!(skipped(".claude/x", &for_site(&empty, "blog.stack")));
    }
}
