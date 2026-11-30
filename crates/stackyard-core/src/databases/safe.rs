//! Safe `.sql` imports: a dump from a host is passed through this filter on
//! its way to the `mysql` client. Client commands that could run programs
//! or read other files (`\!`, `system`, `source`) are dropped, and lines
//! that need admin rights on the server that made the dump (DEFINER
//! users, GTID and binary log settings) are cleaned so the dump still loads.

use std::io::{BufRead, Read};

pub struct SafeSql<R: BufRead> {
    inner: R,
    line: Vec<u8>,
    at: usize,
    /// Lines dropped or changed, to tell the user.
    pub changed: usize,
}

impl<R: BufRead> SafeSql<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            line: Vec::new(),
            at: 0,
            changed: 0,
        }
    }
}

impl<R: BufRead> Read for SafeSql<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.at >= self.line.len() {
            self.line.clear();
            self.at = 0;
            if self.inner.read_until(b'\n', &mut self.line)? == 0 {
                return Ok(0);
            }
            if let Some(clean) = clean_line(&self.line) {
                self.changed += 1;
                self.line = clean;
            }
        }
        let n = buf.len().min(self.line.len() - self.at);
        buf[..n].copy_from_slice(&self.line[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// `None` keeps the line as it is; `Some` replaces it (empty drops it).
pub fn clean_line(line: &[u8]) -> Option<Vec<u8>> {
    // Data lines are long; only short statement lines can be one of these.
    let head = &line[..line.len().min(512)];
    let start = head
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(head.len());
    let rest = &head[start..];
    let lower: Vec<u8> = rest.iter().map(u8::to_ascii_lowercase).collect();
    let client_command = lower.starts_with(b"\\!")
        || lower.starts_with(b"\\.")
        || lower.starts_with(b"system ")
        || lower.starts_with(b"source ")
        || lower.starts_with(b"\\s")
        || lower.starts_with(b"tee ")
        || lower.starts_with(b"\\t");
    if client_command {
        return Some(Vec::new());
    }
    let admin_only = (lower.starts_with(b"set ") || lower.starts_with(b"/*!"))
        && (contains(&lower, b"gtid_purged")
            || contains(&lower, b"sql_log_bin")
            || contains(&lower, b"@@global."));
    if admin_only && line.len() < 4096 {
        return Some(Vec::new());
    }
    // `DEFINER=`user`@`host`` in views, triggers and routines: the user
    // doesn't exist here, and only an admin may name another user.
    if line.len() < 64 * 1024 && contains_ci(line, b"definer") {
        let cleaned = strip_definer(line);
        if cleaned != line {
            return Some(cleaned);
        }
    }
    None
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

/// Removes every `DEFINER = <user>@<host>` clause.
fn strip_definer(line: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        if line.len() - i >= 7 && line[i..i + 7].eq_ignore_ascii_case(b"definer") {
            let mut j = i + 7;
            while j < line.len() && line[j] == b' ' {
                j += 1;
            }
            if j < line.len() && line[j] == b'=' {
                j += 1;
                while j < line.len() && line[j] == b' ' {
                    j += 1;
                }
                // user, '@', host: each quoted with ` ' " or bare.
                if let Some(end) = skip_account(line, j) {
                    // Drop one space after, so "DEFINER=x@y SQL" reads "SQL".
                    let end = if line.get(end) == Some(&b' ') {
                        end + 1
                    } else {
                        end
                    };
                    i = end;
                    continue;
                }
            }
        }
        out.push(line[i]);
        i += 1;
    }
    out
}

fn skip_part(line: &[u8], mut j: usize) -> Option<usize> {
    let quote = *line.get(j)?;
    if matches!(quote, b'`' | b'\'' | b'"') {
        j += 1;
        while j < line.len() && line[j] != quote {
            j += 1;
        }
        (j < line.len()).then_some(j + 1)
    } else {
        let start = j;
        while j < line.len()
            && (line[j].is_ascii_alphanumeric() || matches!(line[j], b'_' | b'.' | b'%' | b'-'))
        {
            j += 1;
        }
        (j > start).then_some(j)
    }
}

fn skip_account(line: &[u8], j: usize) -> Option<usize> {
    let j = skip_part(line, j)?;
    if line.get(j) != Some(&b'@') {
        return None;
    }
    skip_part(line, j + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(sql: &str) -> (String, usize) {
        let mut safe = SafeSql::new(sql.as_bytes());
        let mut out = String::new();
        safe.read_to_string(&mut out).unwrap();
        (out, safe.changed)
    }

    #[test]
    fn drops_client_commands_and_admin_lines() {
        let (out, n) = run("CREATE TABLE a (id int);\n\\! rm -rf /\nsystem calc.exe\nSET @@GLOBAL.GTID_PURGED=/*!80000 '+'*/ 'x:1-5';\nSET @@SESSION.SQL_LOG_BIN= 0;\nINSERT INTO a VALUES (1);\n");
        assert_eq!(out, "CREATE TABLE a (id int);\nINSERT INTO a VALUES (1);\n");
        assert_eq!(n, 4);
    }

    #[test]
    fn strips_definers_but_keeps_data() {
        let (out, n) = run("/*!50013 DEFINER=`shop_user`@`localhost` SQL SECURITY DEFINER */\nCREATE DEFINER = 'a'@'%' TRIGGER t BEFORE INSERT ON a FOR EACH ROW SET NEW.x = 1;\nINSERT INTO notes VALUES ('the definer of system ');\n");
        assert_eq!(
            out,
            "/*!50013 SQL SECURITY DEFINER */\nCREATE TRIGGER t BEFORE INSERT ON a FOR EACH ROW SET NEW.x = 1;\nINSERT INTO notes VALUES ('the definer of system ');\n"
        );
        assert_eq!(n, 2);
    }
}
