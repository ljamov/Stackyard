//! Apache `.htaccess` rules turned into Caddy's, for sites that rely on
//! them (redirects, headers, folders kept private). Only what has a plain
//! Caddy equivalent is converted; every other line is listed, so nothing
//! is silently dropped.
//!
//! The usual "send everything to index.php" block (WordPress, Laravel,
//! most PHP frameworks) needs nothing: Caddy's PHP handling does the same.
//!
//! Read only for sites that switch it on, when the web server's settings
//! are written.

use std::path::Path;

use serde::Serialize;

/// Folders not searched for `.htaccess` files.
const SKIP: &[&str] = &["node_modules", "vendor", ".git", "uploads", "cache"];
/// How deep under the served folder `.htaccess` files are looked for.
const DEPTH: usize = 3;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Converted {
    /// Caddyfile lines for the site's block, tab-indented.
    pub caddy: Vec<String>,
    /// What was understood, in words, one per rule.
    pub done: Vec<String>,
    /// Lines with no Caddy equivalent here, as `file:line: text`.
    pub left: Vec<String>,
    /// Files read, relative to the served folder.
    pub files: Vec<String>,
}

/// Every `.htaccess` under `root`, converted.
pub fn convert_site(root: &Path) -> Converted {
    let mut out = Converted::default();
    let mut found = Vec::new();
    collect(root, root, 0, &mut found);
    found.sort();
    for rel in found {
        let Ok(text) = std::fs::read_to_string(root.join(&rel).join(".htaccess")) else {
            continue;
        };
        let name = if rel.is_empty() {
            ".htaccess".to_string()
        } else {
            format!("{rel}/.htaccess")
        };
        convert(&text, &rel, &name, &mut out);
        out.files.push(name);
    }
    out
}

fn collect(root: &Path, dir: &Path, depth: usize, found: &mut Vec<String>) {
    if dir.join(".htaccess").is_file() {
        let rel = dir
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        found.push(rel);
    }
    if depth >= DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if SKIP.contains(&name.as_ref()) || name.starts_with('.') {
            continue;
        }
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            collect(root, &entry.path(), depth + 1, found);
        }
    }
}

/// A path pattern for the folder `rel` (empty for the top), e.g. `/private/*`.
fn folder_glob(rel: &str) -> String {
    if rel.is_empty() {
        "*".into()
    } else {
        format!("/{rel}/*")
    }
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Splits a directive line into words, keeping quoted parts together.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// Whether a block of rewrite lines is the usual front controller.
fn front_controller(rules: &[String]) -> bool {
    let joined = rules.join("\n").to_ascii_lowercase();
    joined.contains("%{request_filename} !-f")
        && joined.contains("index.php")
        && rules.iter().all(|r| {
            let l = r.to_ascii_lowercase();
            l.starts_with("rewrite")
        })
}

fn convert(text: &str, rel: &str, file: &str, out: &mut Converted) {
    let mut n = 0usize;
    let mut matcher = 0usize;
    let lines: Vec<(usize, String)> = text
        .lines()
        .map(|l| {
            n += 1;
            (n, l.trim().to_string())
        })
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let mut rewrites: Vec<(usize, String)> = Vec::new();
    let mut files_block: Option<(usize, String, bool)> = None;
    let left = |out: &mut Converted, line: usize, text: &str| {
        out.left.push(format!("{file}:{line}: {text}"))
    };
    for (line, l) in &lines {
        let lower = l.to_ascii_lowercase();
        // <FilesMatch "pattern"> … Require all denied / Deny from all … </FilesMatch>
        if lower.starts_with("<filesmatch") || lower.starts_with("<files ") {
            let pattern = words(l.trim_start_matches('<').trim_end_matches('>'))
                .get(1)
                .cloned()
                .unwrap_or_default();
            let regex = if lower.starts_with("<files ") {
                format!("^{}$", regex_escape(&pattern))
            } else {
                pattern
            };
            files_block = Some((*line, regex, false));
            continue;
        }
        if lower.starts_with("</files") {
            if let Some((start, regex, denied)) = files_block.take() {
                if denied {
                    matcher += 1;
                    let name = format!("@htaccess_{}_{matcher}", slug(rel));
                    out.caddy.push(format!(
                        "\t{name} {{\n\t\tpath {}\n\t\tpath_regexp {}\n\t}}",
                        folder_glob(rel),
                        quote(&regex)
                    ));
                    out.caddy.push(format!("\trespond {name} 403"));
                    out.done
                        .push(format!("{file}: files matching {regex} are refused"));
                } else {
                    left(
                        out,
                        start,
                        &format!("<Files {regex}> block (only access rules convert)"),
                    );
                }
            }
            continue;
        }
        if let Some((_, _, denied)) = files_block.as_mut() {
            if lower == "require all denied" || lower.starts_with("deny from all") {
                *denied = true;
            } else if !lower.starts_with("order ") && !lower.starts_with("satisfy") {
                left(out, *line, l);
            }
            continue;
        }
        if lower.starts_with("rewrite") {
            rewrites.push((*line, l.clone()));
            continue;
        }
        let w = words(l);
        let directive = w
            .first()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match directive.as_str() {
            "require" | "deny"
                if lower == "require all denied" || lower.starts_with("deny from all") =>
            {
                if rel.is_empty() {
                    left(
                        out,
                        *line,
                        &format!("{l} (for the whole site; left out so the site still opens)"),
                    );
                } else {
                    out.caddy
                        .push(format!("\trespond {} 403", folder_glob(rel)));
                    out.done.push(format!("{file}: /{rel} is private (403)"));
                }
            }
            "order" | "allow" | "satisfy" | "require" => {}
            "redirect" | "redirectpermanent" | "redirecttemp" => {
                let (code, from, to) = match (directive.as_str(), w.len()) {
                    ("redirectpermanent", 3) => ("301".to_string(), &w[1], &w[2]),
                    ("redirecttemp", 3) => ("302".to_string(), &w[1], &w[2]),
                    ("redirect", 3) => ("302".to_string(), &w[1], &w[2]),
                    ("redirect", 4) => (status(&w[1]), &w[2], &w[3]),
                    _ => {
                        left(out, *line, l);
                        continue;
                    }
                };
                // Apache's Redirect takes the rest of the path along:
                // /old/page goes to /new/page.
                matcher += 1;
                let name = format!("htaccess_{}_{matcher}", slug(rel));
                let base = from.trim_end_matches('/');
                out.caddy.push(format!(
                    "\t@{name} path_regexp {name} {}",
                    quote(&format!("^{}(/.*)?$", regex_escape(base)))
                ));
                out.caddy.push(format!(
                    "\tredir @{name} {}{{re.{name}.1}} {code}",
                    to.trim_end_matches('/')
                ));
                out.done
                    .push(format!("{file}: {from} redirects to {to} ({code})"));
            }
            "redirectmatch" => {
                let (code, pattern, to) = match w.len() {
                    3 => ("302".to_string(), &w[1], &w[2]),
                    4 => (status(&w[1]), &w[2], &w[3]),
                    _ => {
                        left(out, *line, l);
                        continue;
                    }
                };
                matcher += 1;
                let name = format!("@htaccess_{}_{matcher}", slug(rel));
                out.caddy
                    .push(format!("\t{name} path_regexp redirect {}", quote(pattern)));
                out.caddy.push(format!(
                    "\tredir {name} {} {code}",
                    backrefs(to, "redirect")
                ));
                out.done.push(format!(
                    "{file}: paths matching {pattern} redirect to {to} ({code})"
                ));
            }
            "header" => {
                // Header set|always set|append Name "value"
                let mut rest: Vec<&String> = w.iter().skip(1).collect();
                if rest
                    .first()
                    .is_some_and(|s| s.eq_ignore_ascii_case("always"))
                {
                    rest.remove(0);
                }
                match rest.as_slice() {
                    [action, name, value] if action.eq_ignore_ascii_case("set") => {
                        out.caddy
                            .push(format!("\theader {} {}", name, quote(value)));
                        out.done.push(format!("{file}: header {name}"));
                    }
                    [action, name, value]
                        if action.eq_ignore_ascii_case("append")
                            || action.eq_ignore_ascii_case("add") =>
                    {
                        out.caddy
                            .push(format!("\theader +{} {}", name, quote(value)));
                        out.done.push(format!("{file}: header {name} added"));
                    }
                    [action, name] if action.eq_ignore_ascii_case("unset") => {
                        out.caddy.push(format!("\theader -{name}"));
                        out.done.push(format!("{file}: header {name} removed"));
                    }
                    _ => left(out, *line, l),
                }
            }
            "options" if lower.contains("-indexes") && !lower.contains("+") => {
                out.done.push(format!(
                    "{file}: folder listings stay off (Caddy doesn't list folders)"
                ));
            }
            "directoryindex" | "adddefaultcharset" | "fileetag" | "serversignature" => {
                out.done
                    .push(format!("{file}: {} needs nothing in Caddy", w[0]));
            }
            _ if lower.starts_with("<ifmodule") || lower.starts_with("</ifmodule") => {}
            _ => left(out, *line, l),
        }
    }
    convert_rewrites(&rewrites, rel, file, out, &mut matcher);
}

/// `R=301` → `301`; a bare word like `permanent` → its code.
fn status(word: &str) -> String {
    match word.to_ascii_lowercase().as_str() {
        "permanent" => "301".into(),
        "temp" => "302".into(),
        "seeother" => "303".into(),
        "gone" => "410".into(),
        w if w.chars().all(|c| c.is_ascii_digit()) => w.into(),
        _ => "302".into(),
    }
}

fn slug(rel: &str) -> String {
    let s: String = rel
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.is_empty() {
        "top".into()
    } else {
        s
    }
}

fn regex_escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '.' | '+' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' | '|' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// `$1` in a target → Caddy's capture placeholder for the named matcher.
fn backrefs(target: &str, name: &str) -> String {
    let mut out = target.to_string();
    for i in (1..=9).rev() {
        out = out.replace(&format!("${i}"), &format!("{{re.{name}.{i}}}"));
    }
    out
}

fn convert_rewrites(
    rules: &[(usize, String)],
    rel: &str,
    file: &str,
    out: &mut Converted,
    matcher: &mut usize,
) {
    if rules.is_empty() {
        return;
    }
    let texts: Vec<String> = rules.iter().map(|(_, t)| t.clone()).collect();
    if front_controller(&texts) {
        out.done.push(format!(
            "{file}: sending other paths to index.php needs nothing (Caddy's PHP handling does it)"
        ));
        return;
    }
    let mut conditions: Vec<(usize, String)> = Vec::new();
    for (line, text) in rules {
        let w = words(text);
        let directive = w
            .first()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        match directive.as_str() {
            "rewriteengine" | "rewritebase" | "rewriteoptions" => {}
            "rewritecond" => conditions.push((*line, text.clone())),
            "rewriterule" => {
                let flags = w.get(3).map(|f| f.to_ascii_uppercase()).unwrap_or_default();
                let redirect = flags.contains("R=")
                    || flags.contains("[R]")
                    || flags.contains(",R,")
                    || flags.contains("[R,");
                let gone = flags.contains("G");
                let forbidden = flags.contains("[F") || flags.contains(",F");
                let (Some(pattern), Some(target)) = (w.get(1), w.get(2)) else {
                    out.left.push(format!("{file}:{line}: {text}"));
                    continue;
                };
                if !conditions.is_empty() {
                    for (cl, ct) in conditions.drain(..) {
                        out.left.push(format!("{file}:{cl}: {ct}"));
                    }
                    out.left
                        .push(format!("{file}:{line}: {text} (has conditions)"));
                    continue;
                }
                // Apache matches without the leading slash, inside the folder.
                let prefix = if rel.is_empty() {
                    "/".to_string()
                } else {
                    format!("/{rel}/")
                };
                let anchored = pattern.trim_start_matches('^');
                let regex = format!("^{}{}", regex_escape_slashless(&prefix), anchored);
                *matcher += 1;
                let name = format!("htaccess_{}_{}", slug(rel), matcher);
                if forbidden || gone {
                    out.caddy
                        .push(format!("\t@{name} path_regexp {name} {}", quote(&regex)));
                    out.caddy.push(format!(
                        "\trespond @{name} {}",
                        if gone { 410 } else { 403 }
                    ));
                    out.done.push(format!("{file}: {pattern} is refused"));
                } else if redirect {
                    let code = flags
                        .split(['[', ']', ','])
                        .find_map(|f| f.strip_prefix("R="))
                        .map(status)
                        .unwrap_or_else(|| "302".into());
                    let to = if target.starts_with('/') || target.contains("://") {
                        target.clone()
                    } else {
                        format!("{prefix}{target}")
                    };
                    out.caddy
                        .push(format!("\t@{name} path_regexp {name} {}", quote(&regex)));
                    out.caddy.push(format!(
                        "\tredir @{name} {} {code}",
                        backrefs(&to, name.as_str())
                    ));
                    out.done
                        .push(format!("{file}: {pattern} redirects to {target} ({code})"));
                } else if target == "-" {
                    out.left.push(format!("{file}:{line}: {text}"));
                } else {
                    let to = if target.starts_with('/') {
                        target.clone()
                    } else {
                        format!("{prefix}{target}")
                    };
                    out.caddy
                        .push(format!("\t@{name} path_regexp {name} {}", quote(&regex)));
                    out.caddy.push(format!(
                        "\trewrite @{name} {}",
                        backrefs(&to, name.as_str())
                    ));
                    out.done
                        .push(format!("{file}: {pattern} is served from {target}"));
                }
            }
            _ => out.left.push(format!("{file}:{line}: {text}")),
        }
    }
    for (cl, ct) in conditions {
        out.left.push(format!("{file}:{cl}: {ct}"));
    }
}

/// A literal path prefix for a regex (slashes kept as they are).
fn regex_escape_slashless(prefix: &str) -> String {
    prefix.replace('.', "\\.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str, rel: &str) -> Converted {
        let mut out = Converted::default();
        convert(text, rel, ".htaccess", &mut out);
        out
    }

    #[test]
    fn wordpress_block_needs_nothing() {
        let wp = "# BEGIN WordPress\n<IfModule mod_rewrite.c>\nRewriteEngine On\nRewriteBase /\nRewriteRule ^index\\.php$ - [L]\nRewriteCond %{REQUEST_FILENAME} !-f\nRewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule . /index.php [L]\n</IfModule>\n# END WordPress\n";
        let c = one(wp, "");
        assert!(c.caddy.is_empty(), "{c:?}");
        assert!(c.left.is_empty(), "{c:?}");
        assert_eq!(c.done.len(), 1);
    }

    #[test]
    fn redirects_headers_and_private_files() {
        let text = "Redirect 301 /old /new\nRewriteEngine On\nRewriteRule ^blog/(.*)$ /news/$1 [R=301,L]\nHeader always set X-Frame-Options \"SAMEORIGIN\"\n<FilesMatch \"\\.(env|log)$\">\nRequire all denied\n</FilesMatch>\nPhp_value memory_limit 256M\n";
        let c = one(text, "");
        let caddy = c.caddy.join("\n");
        assert!(
            caddy.contains("redir @htaccess_top_1 /new{re.htaccess_top_1.1} 301"),
            "{caddy}"
        );
        assert!(
            caddy.contains("path_regexp htaccess_top_3 \"^/blog/(.*)$\""),
            "{caddy}"
        );
        assert!(
            caddy.contains("redir @htaccess_top_3 /news/{re.htaccess_top_3.1} 301"),
            "{caddy}"
        );
        assert!(
            caddy.contains("header X-Frame-Options \"SAMEORIGIN\""),
            "{caddy}"
        );
        assert!(caddy.contains("respond @htaccess_top_2 403"), "{caddy}");
        assert_eq!(c.left.len(), 1, "{c:?}");
        assert!(c.left[0].contains("Php_value"));
    }

    #[test]
    fn a_private_folder_and_the_site_search() {
        let c = one("Deny from all\n", "storage");
        assert_eq!(c.caddy, vec!["\trespond /storage/* 403".to_string()]);
        // At the top it would close the whole site, so it is only listed.
        let top = one("Require all denied\n", "");
        assert!(top.caddy.is_empty() && top.left.len() == 1);

        let dir = crate::testutil::tempdir();
        std::fs::create_dir_all(dir.join("private/deep")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join(".htaccess"), "Redirect /a /b\n").unwrap();
        std::fs::write(dir.join("private/.htaccess"), "Deny from all\n").unwrap();
        std::fs::write(dir.join("node_modules/x/.htaccess"), "Deny from all\n").unwrap();
        let site = convert_site(&dir);
        assert_eq!(site.files, vec![".htaccess", "private/.htaccess"]);
        assert!(site.caddy.iter().any(|l| l.contains("/private/*")));
    }
}
