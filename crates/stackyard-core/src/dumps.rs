//! Dumps: what sites print with `dump()` and `dd()` goes to Stackyard's
//! Dumps panel instead of into the page.
//!
//! While catching is on, every installed PHP version's `php.ini` loads
//! Stackyard's own small PHP file first (`auto_prepend_file`). For web
//! requests it defines `dump()` and `dd()` before the site's code does
//! (Symfony's VarDumper, which Laravel uses, only defines them when they
//! don't exist yet), writes each dumped value as readable text with the
//! file and line it came from, and appends it as one JSON line to
//! `dumps/dumps.jsonl`. `dump()` returns its first value, as Symfony's
//! does; `dd()` also prints the values and ends the request. Commands in a
//! terminal (`php artisan`, Tinker) keep the usual `dump()`.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::RuntimeKind;
use crate::platform::Platform;
use crate::runtimes::RuntimeManager;
use crate::{phpconfig, Error, Result};

const TAIL: u64 = 4 * 1024 * 1024;
/// When the file grows past this, the older half goes.
const MAX_FILE: u64 = 16 * 1024 * 1024;

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

pub fn prepend_file(home: &Path) -> PathBuf {
    home.join("tools").join("dumps").join("prepend.php")
}

pub fn dumps_file(home: &Path) -> PathBuf {
    home.join("dumps").join("dumps.jsonl")
}

fn php_string(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Stackyard's PHP file, with where it writes.
pub fn prepend_code(dumps: &Path) -> String {
    let target = php_string(&dumps.to_string_lossy().replace('\\', "/"));
    PREPEND.replace("__STACKYARD_DUMPS__", &target)
}

const PREPEND: &str = r#"<?php
// Written by Stackyard: sends dump() and dd() from web pages to its Dumps
// panel. Switch it off in Stackyard's Dumps panel.
if (PHP_SAPI !== 'cli' && !function_exists('dump')) {
    function stackyard_dump_text($value, int $depth = 0, array &$seen = []): string
    {
        $pad = str_repeat('  ', $depth + 1);
        $end = str_repeat('  ', $depth);
        if ($value === null) return 'null';
        if (is_bool($value)) return $value ? 'true' : 'false';
        if (is_int($value) || is_float($value)) return var_export($value, true);
        if (is_string($value)) {
            $len = strlen($value);
            $shown = $len > 2000 ? substr($value, 0, 2000) . '…' : $value;
            return '"' . addcslashes($shown, "\0..\37\"\\") . '"' . ($len > 20 ? " ($len)" : '');
        }
        if (is_resource($value)) return 'resource(' . get_resource_type($value) . ')';
        if (is_array($value)) {
            $count = count($value);
            if ($count === 0) return '[]';
            if ($depth >= 6) return "array:$count […]";
            $out = "array:$count [\n";
            $n = 0;
            foreach ($value as $k => $v) {
                if (++$n > 100) { $out .= $pad . "…\n"; break; }
                $key = is_int($k) ? $k : '"' . $k . '"';
                $out .= $pad . $key . ' => ' . stackyard_dump_text($v, $depth + 1, $seen) . "\n";
            }
            return $out . $end . ']';
        }
        if (is_object($value)) {
            $class = get_class($value);
            $id = spl_object_id($value);
            if ($value instanceof \Closure) return "Closure {#$id}";
            if (isset($seen[$id])) return "$class {#$id} (shown above)";
            if ($depth >= 6) return "$class {#$id …}";
            $seen[$id] = true;
            $props = (array) $value;
            if (!$props) return "$class {#$id}";
            $out = "$class {#$id\n";
            $n = 0;
            foreach ($props as $k => $v) {
                if (++$n > 100) { $out .= $pad . "…\n"; break; }
                // Private and protected properties come with \0 in their names.
                $parts = explode("\0", (string) $k);
                $name = end($parts);
                $mark = count($parts) === 1 ? '+' : ($parts[1] === '*' ? '#' : '-');
                $out .= $pad . $mark . $name . ': ' . stackyard_dump_text($v, $depth + 1, $seen) . "\n";
            }
            return $out . $end . '}';
        }
        return gettype($value);
    }

    function stackyard_dump_send(array $values, array $where): array
    {
        $texts = [];
        foreach ($values as $v) {
            $seen = [];
            $texts[] = stackyard_dump_text($v, 0, $seen);
        }
        $line = json_encode([
            'time' => (int) round(microtime(true) * 1000),
            'host' => $_SERVER['HTTP_HOST'] ?? '',
            'uri' => $_SERVER['REQUEST_URI'] ?? '',
            'method' => $_SERVER['REQUEST_METHOD'] ?? '',
            'file' => $where['file'] ?? '',
            'line' => $where['line'] ?? 0,
            'text' => implode("\n\n", $texts),
        ], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE);
        $file = __STACKYARD_DUMPS__;
        if (!is_dir(dirname($file))) @mkdir(dirname($file), 0777, true);
        @file_put_contents($file, $line . "\n", FILE_APPEND | LOCK_EX);
        return $texts;
    }

    function dump(...$values)
    {
        $where = debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS, 1)[0] ?? [];
        stackyard_dump_send($values, $where);
        return $values[0] ?? null;
    }

    if (!function_exists('dd')) {
        function dd(...$values)
        {
            $where = debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS, 1)[0] ?? [];
            $texts = stackyard_dump_send($values, $where);
            if (!headers_sent()) {
                http_response_code(500);
                header('Content-Type: text/plain; charset=utf-8');
            }
            echo implode("\n\n", $texts), "\n";
            exit(1);
        }
    }
}
"#;

/// The `php.ini` of every installed PHP version.
fn php_inis(home: &Path) -> Vec<(String, PathBuf)> {
    let runtimes = RuntimeManager::new(home);
    runtimes
        .installed()
        .into_iter()
        .filter(|i| i.kind == RuntimeKind::Php)
        .filter_map(|i| {
            crate::web::php_ini_file(home, &i.version, &i.path, Platform::current().os)
                .ok()
                .map(|ini| (i.version, ini))
        })
        .collect()
}

fn ini_value(home: &Path) -> String {
    format!(
        "\"{}\"",
        prepend_file(home).to_string_lossy().replace('\\', "/")
    )
}

fn is_ours(home: &Path, value: Option<String>) -> bool {
    value.is_some_and(|v| v.trim_matches('"') == ini_value(home).trim_matches('"'))
}

/// Whether catching is on (in any installed PHP version).
pub fn catching(home: &Path) -> bool {
    php_inis(home).iter().any(|(_, ini)| {
        std::fs::read_to_string(ini)
            .map(|t| is_ours(home, phpconfig::value(&t, "auto_prepend_file")))
            .unwrap_or(false)
    })
}

/// Switches catching on or off for every installed PHP version and
/// returns the versions changed, whose PHP must restart.
pub fn set_catching(home: &Path, on: bool) -> Result<Vec<String>> {
    if on {
        let file = prepend_file(home);
        std::fs::create_dir_all(file.parent().expect("in a folder")).map_err(io(&file))?;
        std::fs::write(&file, prepend_code(&dumps_file(home))).map_err(io(&file))?;
    }
    let mut changed = Vec::new();
    for (version, ini) in php_inis(home) {
        let text = std::fs::read_to_string(&ini).map_err(io(&ini))?;
        let current = phpconfig::value(&text, "auto_prepend_file");
        let ours = is_ours(home, current.clone());
        let new = if on && !ours {
            if current.as_deref().is_some_and(|v| !v.is_empty()) {
                // The site's own prepend file stays; Stackyard doesn't replace it.
                continue;
            }
            phpconfig::set(&text, "auto_prepend_file", &ini_value(home))
        } else if !on && ours {
            phpconfig::set(&text, "auto_prepend_file", "")
        } else {
            continue;
        };
        std::fs::write(&ini, new).map_err(io(&ini))?;
        changed.push(version);
    }
    Ok(changed)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dump {
    /// Milliseconds since 1970.
    pub time: u64,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: u64,
    #[serde(default)]
    pub text: String,
}

/// The newest dumps first, at most `limit`, optionally only from `host`.
pub fn list(home: &Path, limit: usize, host: Option<&str>) -> Vec<Dump> {
    let path = dumps_file(home);
    let Ok(mut file) = std::fs::File::open(&path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(TAIL);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    drop(file);
    if len > MAX_FILE {
        // Keep what was just read, the newest part.
        let _ = std::fs::write(&path, &bytes);
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .iter()
        .rev()
        .filter_map(|l| serde_json::from_str::<Dump>(l).ok())
        .filter(|d| host.is_none_or(|h| d.host.split(':').next() == Some(h)))
        .take(limit)
        .collect()
}

pub fn clear(home: &Path) -> Result<()> {
    let path = dumps_file(home);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(&path)(e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dumps_newest_first_and_by_site() {
        let home = crate::testutil::tempdir();
        let path = dumps_file(&home);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            concat!(
                r#"{"time":1,"host":"shop.stack","uri":"/","file":"/x/a.php","line":3,"text":"1"}"#,
                "\nbroken\n",
                r#"{"time":2,"host":"blog.stack:8443","uri":"/p","file":"/x/b.php","line":9,"text":"\"hi\""}"#,
                "\n"
            ),
        )
        .unwrap();
        let all = list(&home, 10, None);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].host, "blog.stack:8443");
        assert_eq!(list(&home, 10, Some("blog.stack")).len(), 1);
        assert_eq!(list(&home, 1, None).len(), 1);
        clear(&home).unwrap();
        assert!(list(&home, 10, None).is_empty());
        clear(&home).unwrap();
    }

    #[test]
    fn the_php_file_writes_where_it_is_told() {
        let code = prepend_code(Path::new("C:\\Users\\me\\Stackyard\\dumps\\dumps.jsonl"));
        assert!(code.starts_with("<?php"));
        assert!(
            code.contains("$file = 'C:/Users/me/Stackyard/dumps/dumps.jsonl';"),
            "{code}"
        );
        assert!(code.contains("PHP_SAPI !== 'cli'"));
        assert!(!code.contains("__STACKYARD_DUMPS__"));
        assert_eq!(php_string("it's"), "'it\\'s'");
    }

    /// Runs the PHP file with a real PHP, when one is on the PATH.
    #[test]
    fn real_php_sends_dumps() {
        let Ok(out) = std::process::Command::new("php-cgi").arg("-v").output() else {
            return;
        };
        if !out.status.success() {
            return;
        }
        let home = crate::testutil::tempdir();
        let dumps = dumps_file(&home);
        let prepend = home.join("prepend.php");
        std::fs::write(&prepend, prepend_code(&dumps)).unwrap();
        let page = home.join("page.php");
        std::fs::write(
            &page,
            "<?php class Item { public $name = 'cup'; private $secret = 1; protected $kind = [1, 2]; }\n$r = dump(['a' => 1, 'b' => [true, null]], new Item());\necho json_encode($r);\n",
        )
        .unwrap();
        let out = std::process::Command::new("php-cgi")
            .args(["-n", "-q", "-d"])
            // Quoted: a short Windows path such as C:\Users\RUNNER~1 has a
            // `~`, which php.ini syntax reads as an operator.
            .arg(format!("auto_prepend_file=\"{}\"", prepend.display()))
            .arg(&page)
            .env("REDIRECT_STATUS", "1")
            .env("HTTP_HOST", "shop.stack")
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&out.stdout);
        assert!(printed.contains("{\"a\":1"), "{printed}");
        let got = list(&home, 10, Some("shop.stack"));
        assert_eq!(got.len(), 1, "{printed}");
        let text = &got[0].text;
        assert!(text.contains("array:2 ["), "{text}");
        assert!(text.contains("\"b\" => array:2"), "{text}");
        assert!(text.contains("Item {#"), "{text}");
        assert!(text.contains("+name: \"cup\""), "{text}");
        assert!(text.contains("-secret: 1"), "{text}");
        assert!(text.contains("#kind: array:2"), "{text}");
        assert!(got[0].file.ends_with("page.php"));
        assert_eq!(got[0].line, 2);
    }
}
