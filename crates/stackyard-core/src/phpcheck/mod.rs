//! PHP upgrade check: before a site moves to a newer PHP, its code is
//! parsed by that PHP and searched for functions it no longer has (the site
//! would break) or warns about, grouped by plugin and theme for WordPress.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

const SCANNER: &str = include_str!("scan.php");
/// Files read at most in one check.
const LIMIT: usize = 40_000;
/// Folders never read: dependencies of other languages, caches, uploads.
const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "uploads",
    "cache",
    "upgrade",
    "storage",
    "tests",
    "test",
];

/// Functions PHP took out, with the version that did.
const REMOVED: &[(&str, &str)] = &[
    ("each", "removed in PHP 8.0"),
    ("create_function", "removed in PHP 8.0"),
    ("money_format", "removed in PHP 8.0"),
    ("get_magic_quotes_gpc", "removed in PHP 8.0"),
    ("get_magic_quotes_runtime", "removed in PHP 8.0"),
    ("fgetss", "removed in PHP 8.0"),
    ("convert_cyr_string", "removed in PHP 8.0"),
    ("hebrevc", "removed in PHP 8.0"),
    ("restore_include_path", "removed in PHP 8.0"),
    ("ezmlm_hash", "removed in PHP 8.0"),
    ("image2wbmp", "removed in PHP 8.0"),
    ("png2wbmp", "removed in PHP 8.0"),
    ("jpeg2wbmp", "removed in PHP 8.0"),
    ("read_exif_data", "removed in PHP 8.0"),
    ("gmp_random", "removed in PHP 8.0"),
    ("is_real", "removed in PHP 8.0"),
    ("ldap_sort", "removed in PHP 8.0"),
    ("mbereg", "removed in PHP 8.0"),
    ("mberegi", "removed in PHP 8.0"),
    ("mbereg_replace", "removed in PHP 8.0"),
    ("mbsplit", "removed in PHP 8.0"),
    ("ereg", "removed in PHP 7.0"),
    ("eregi", "removed in PHP 7.0"),
    ("ereg_replace", "removed in PHP 7.0"),
    ("eregi_replace", "removed in PHP 7.0"),
    ("split", "removed in PHP 7.0"),
    ("spliti", "removed in PHP 7.0"),
    ("sql_regcase", "removed in PHP 7.0"),
    ("call_user_method", "removed in PHP 7.0"),
    ("call_user_method_array", "removed in PHP 7.0"),
    ("set_magic_quotes_runtime", "removed in PHP 7.0"),
    ("magic_quotes_runtime", "removed in PHP 7.0"),
    ("set_socket_blocking", "removed in PHP 7.0"),
    ("utf8_encode", "removed in PHP 9"),
    ("utf8_decode", "removed in PHP 9"),
];

/// Functions that still work but warn, from the version that made them so.
const DEPRECATED: &[(&str, &str, (u32, u32))] = &[
    ("strftime", "deprecated since PHP 8.1", (8, 1)),
    ("gmstrftime", "deprecated since PHP 8.1", (8, 1)),
    ("date_sunrise", "deprecated since PHP 8.1", (8, 1)),
    ("date_sunset", "deprecated since PHP 8.1", (8, 1)),
    ("mhash", "deprecated since PHP 8.1", (8, 1)),
    ("mhash_count", "deprecated since PHP 8.1", (8, 1)),
    ("mhash_get_block_size", "deprecated since PHP 8.1", (8, 1)),
    ("mhash_get_hash_name", "deprecated since PHP 8.1", (8, 1)),
    ("mhash_keygen_s2k", "deprecated since PHP 8.1", (8, 1)),
    ("odbc_result_all", "deprecated since PHP 8.1", (8, 1)),
    ("utf8_encode", "deprecated since PHP 8.2", (8, 2)),
    ("utf8_decode", "deprecated since PHP 8.2", (8, 2)),
    ("lcg_value", "deprecated since PHP 8.4", (8, 4)),
    ("mysqli_ping", "deprecated since PHP 8.4", (8, 4)),
    ("mysqli_kill", "deprecated since PHP 8.4", (8, 4)),
    ("mysqli_refresh", "deprecated since PHP 8.4", (8, 4)),
];

/// One part of a site checked on its own: a plugin, a theme, or the code.
#[derive(Debug, Clone, Serialize)]
pub struct Part {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub part: String,
    pub file: String,
    pub line: u64,
    /// `breaks` (a parse error or a missing function) or `warns`.
    pub level: String,
    /// `syntax`, `interpolation` or the function's name.
    pub what: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// The PHP that did the check, e.g. `8.4.3`.
    pub php: String,
    pub files: u64,
    /// The file limit was reached; some files were not read.
    pub more: bool,
    pub issues: Vec<Issue>,
    /// Parts with no issues, to show they were checked.
    pub clean: Vec<String>,
}

#[derive(Deserialize)]
struct Scanned {
    php: String,
    files: u64,
    more: bool,
    issues: Vec<Issue>,
}

/// The parts of a site to check: for WordPress each plugin, must-use
/// plugin and theme; else the site's folder as one part.
pub fn parts(site_root: &Path) -> Vec<Part> {
    let content = site_root.join("wp-content");
    if content.is_dir() {
        let mut parts = Vec::new();
        for (folder, kind) in [("plugins", "Plugin"), ("themes", "Theme")] {
            let Ok(entries) = std::fs::read_dir(content.join(folder)) else {
                continue;
            };
            let mut found: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            found.sort();
            for path in found {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let is_code = path.is_dir() || path.extension().is_some_and(|e| e == "php");
                if is_code && name != "index.php" {
                    parts.push(Part {
                        name: format!("{kind}: {}", name.trim_end_matches(".php")),
                        path,
                    });
                }
            }
        }
        let mu = content.join("mu-plugins");
        if mu.is_dir() {
            parts.push(Part {
                name: "Must-use plugins".into(),
                path: mu,
            });
        }
        return parts;
    }
    vec![Part {
        name: "Site code".into(),
        path: site_root.to_path_buf(),
    }]
}

/// `8.4` from `8.4.3`.
fn minor(version: &str) -> (u32, u32) {
    let mut it = version.split('.').map(|p| p.parse().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// Checks `parts` with the PHP at `php` (version `version`).
pub fn check(php: &Path, version: &str, parts: &[Part], work: &Path) -> Result<Report> {
    std::fs::create_dir_all(work).map_err(|source| Error::Io {
        path: work.to_path_buf(),
        source,
    })?;
    let target = minor(version);
    let deprecated: serde_json::Map<String, serde_json::Value> = DEPRECATED
        .iter()
        .filter(|(_, _, since)| target >= *since)
        .map(|(name, why, _)| (name.to_string(), (*why).into()))
        .collect();
    let removed: serde_json::Map<String, serde_json::Value> = REMOVED
        .iter()
        .map(|(name, why)| (name.to_string(), (*why).into()))
        .collect();
    let job = serde_json::json!({
        "parts": parts,
        "deprecated": deprecated,
        "removed": removed,
        "limit": LIMIT,
        "skip": SKIP,
        "interpolation": target >= (8, 2),
    });
    let stamp = format!("{}-{}", std::process::id(), crate::scheduler::clock::now());
    let script = work.join(format!("php-check-{stamp}.php"));
    let job_file = work.join(format!("php-check-{stamp}.json"));
    let write = |path: &Path, bytes: &[u8]| {
        std::fs::write(path, bytes).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })
    };
    write(&script, SCANNER.as_bytes())?;
    write(&job_file, job.to_string().as_bytes())?;
    let mut command = Command::new(php);
    command
        // Its own php.ini, so the extensions a site gets are there too.
        .arg("-d")
        .arg("display_errors=0")
        .arg(&script)
        .arg(&job_file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::platform::hide_console(&mut command);
    let out = command.output().map_err(|source| Error::Spawn {
        program: php.display().to_string(),
        source,
    });
    let _ = std::fs::remove_file(&script);
    let _ = std::fs::remove_file(&job_file);
    let out = out?;
    let text = String::from_utf8_lossy(&out.stdout);
    let start = text.find("{\"php\"").unwrap_or(0);
    let scanned: Scanned = serde_json::from_str(text[start..].trim()).map_err(|_| {
        Error::Shell(format!(
            "PHP {version} could not run the check: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    })?;
    let clean = parts
        .iter()
        .filter(|p| !scanned.issues.iter().any(|i| i.part == p.name))
        .map(|p| p.name.clone())
        .collect();
    Ok(Report {
        php: scanned.php,
        files: scanned.files,
        more: scanned.more,
        issues: scanned.issues,
        clean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn php() -> Option<PathBuf> {
        let found = Command::new("php").arg("-v").output().ok()?;
        found.status.success().then(|| PathBuf::from("php"))
    }

    #[test]
    fn wordpress_parts_are_its_plugins_and_themes() {
        let root = crate::testutil::tempdir();
        for dir in [
            "wp-content/plugins/shop",
            "wp-content/themes/neat",
            "wp-content/mu-plugins",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("wp-content/plugins/hello.php"), "<?php").unwrap();
        std::fs::write(root.join("wp-content/plugins/index.php"), "<?php").unwrap();
        let names: Vec<String> = parts(&root).into_iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "Plugin: hello",
                "Plugin: shop",
                "Theme: neat",
                "Must-use plugins"
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_removed_functions_and_syntax_the_php_refuses() {
        let Some(php) = php() else {
            return; // no PHP on this computer
        };
        let root = crate::testutil::tempdir();
        let plugin = root.join("wp-content/plugins/old");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::create_dir_all(root.join("wp-content/plugins/fine")).unwrap();
        std::fs::write(
            plugin.join("a.php"),
            "<?php\n$f = create_function('$a', 'return $a;');\n$s = \"${f}\";\n$x = $obj->each();\n",
        )
        .unwrap();
        std::fs::write(plugin.join("b.php"), "<?php\n$a = (real) 1;\n").unwrap();
        std::fs::write(
            plugin.join("c.php"),
            "<?php\nif (!function_exists('each')) { function each($a) { return $a; } }\neach([]);\n",
        )
        .unwrap();
        std::fs::write(root.join("wp-content/plugins/fine/f.php"), "<?php echo 1;").unwrap();
        let report = check(&php, "8.3", &parts(&root), &root.join("work")).unwrap();
        let what: Vec<(&str, &str, u64)> = report
            .issues
            .iter()
            .map(|i| (i.what.as_str(), i.level.as_str(), i.line))
            .collect();
        assert!(what.contains(&("create_function", "breaks", 2)), "{what:?}");
        assert!(what.contains(&("interpolation", "warns", 3)), "{what:?}");
        assert!(
            what.iter().any(|w| w.0 == "syntax" && w.1 == "breaks"),
            "{what:?}"
        );
        // A method called each() and a polyfill are not reported.
        assert_eq!(what.iter().filter(|w| w.0 == "each").count(), 0, "{what:?}");
        assert_eq!(report.clean, vec!["Plugin: fine".to_string()]);
        assert_eq!(report.files, 4);
        let _ = std::fs::remove_dir_all(&root);
    }
}
