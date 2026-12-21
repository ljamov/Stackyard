//! What AI coding tools spent: tokens and their price, per site, tool and
//! model, read from the logs Claude Code and Codex keep on this computer.
//! Nothing is sent anywhere, and nothing runs until the view asks.
//!
//! The prices are list API prices. On a subscription (Claude Pro or Max,
//! ChatGPT Plus or Pro) nothing is paid per token, so the cost is what the
//! same work would have cost through the API.

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

/// The date the built-in prices were checked.
pub const PRICES_CHECKED: &str = "2026-12-21";

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Tokens {
    /// Read fresh, not from a cache.
    pub input: u64,
    pub output: u64,
    /// Written to the prompt cache (Claude only).
    pub cache_write: u64,
    /// Read back from the prompt cache.
    pub cache_read: u64,
}

impl Tokens {
    fn add(&mut self, other: &Tokens) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
    }

    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_read
    }
}

/// One answer from a model, as a log recorded it.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// `claude-code` or `codex`.
    pub tool: &'static str,
    pub model: String,
    /// The folder the tool ran in.
    pub folder: PathBuf,
    /// `YYYY-MM-DD`, UTC.
    pub day: String,
    pub session: String,
    pub tokens: Tokens,
}

/// Totals for one folder, tool and model.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    /// The site the folder belongs to, if it is one of Stackyard's.
    pub site: Option<String>,
    pub folder: String,
    pub tool: &'static str,
    pub model: String,
    pub tokens: Tokens,
    /// `None` when the model's price is not known.
    pub cost: Option<f64>,
    pub sessions: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Day {
    pub day: String,
    pub cost: f64,
    pub tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub days: u32,
    /// Most expensive first.
    pub rows: Vec<Row>,
    /// Every day of the period, oldest first, with what it cost.
    pub per_day: Vec<Day>,
    pub cost: f64,
    pub tokens: Tokens,
    pub sessions: usize,
    /// Models with no known price: their tokens count, their cost doesn't.
    pub unpriced: Vec<String>,
    pub prices_checked: &'static str,
    /// The log folders that were read.
    pub sources: Vec<String>,
}

/// A site's folders, to tell which site a log belongs to.
pub struct SiteFolders {
    pub domain: String,
    pub folders: Vec<PathBuf>,
}

/// [`report`] for the logs in this user's home folder.
pub fn for_user(days: u32, sites: &[SiteFolders]) -> crate::Result<Report> {
    let home = dirs::home_dir()
        .ok_or_else(|| crate::Error::Shell("this user has no home folder".into()))?;
    Ok(report(&home, days, sites))
}

/// Reads the logs of the last `days` days (today counts as one).
pub fn report(user_home: &Path, days: u32, sites: &[SiteFolders]) -> Report {
    let days = days.clamp(1, 366);
    let now = crate::scheduler::clock::now();
    let first_day = day_of(now - i64::from(days - 1) * 86_400);
    // A log last written before the period has nothing in it.
    let changed_since = SystemTime::now()
        .checked_sub(Duration::from_secs(u64::from(days + 1) * 86_400))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut turns = Vec::new();
    let mut sources = Vec::new();
    for dir in claude_dirs(user_home) {
        if dir.is_dir() {
            sources.push(dir.display().to_string());
            for file in jsonl_files(&dir, changed_since) {
                turns.extend(claude_turns(&file));
            }
        }
    }
    for dir in codex_dirs(user_home) {
        if dir.is_dir() {
            sources.push(dir.display().to_string());
            for file in jsonl_files(&dir, changed_since) {
                turns.extend(codex_turns(&file));
            }
        }
    }
    turns.retain(|t| t.day >= first_day);
    sum(turns, days, now, sites, sources)
}

fn sum(
    turns: Vec<Turn>,
    days: u32,
    now: i64,
    sites: &[SiteFolders],
    sources: Vec<String>,
) -> Report {
    struct Acc {
        tokens: Tokens,
        cost: Option<f64>,
        sessions: HashSet<String>,
    }
    let mut rows: BTreeMap<(String, &'static str, String), Acc> = BTreeMap::new();
    let mut per_day: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    for i in (0..days).rev() {
        per_day.insert(day_of(now - i64::from(i) * 86_400), (0.0, 0));
    }
    let mut unpriced = HashSet::new();
    let mut all_sessions = HashSet::new();
    let mut total = Tokens::default();
    let mut cost_total = 0.0;
    for turn in turns {
        let cost = price(&turn.model).map(|p| p.cost(&turn.tokens));
        if cost.is_none() {
            unpriced.insert(turn.model.clone());
        }
        let key = (
            turn.folder.display().to_string(),
            turn.tool,
            turn.model.clone(),
        );
        let acc = rows.entry(key).or_insert_with(|| Acc {
            tokens: Tokens::default(),
            cost: Some(0.0),
            sessions: HashSet::new(),
        });
        acc.tokens.add(&turn.tokens);
        acc.cost = match (acc.cost, cost) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
        acc.sessions.insert(turn.session.clone());
        let day = per_day.entry(turn.day.clone()).or_default();
        day.0 += cost.unwrap_or(0.0);
        day.1 += turn.tokens.total();
        total.add(&turn.tokens);
        cost_total += cost.unwrap_or(0.0);
        all_sessions.insert(turn.session);
    }
    let mut rows: Vec<Row> = rows
        .into_iter()
        .map(|((folder, tool, model), acc)| Row {
            site: site_of(Path::new(&folder), sites),
            folder,
            tool,
            model,
            tokens: acc.tokens,
            cost: acc.cost,
            sessions: acc.sessions.len(),
        })
        .collect();
    rows.sort_by(|a, b| {
        b.cost
            .unwrap_or(0.0)
            .total_cmp(&a.cost.unwrap_or(0.0))
            .then(b.tokens.total().cmp(&a.tokens.total()))
    });
    let mut unpriced: Vec<String> = unpriced.into_iter().collect();
    unpriced.sort();
    Report {
        days,
        rows,
        per_day: per_day
            .into_iter()
            .map(|(day, (cost, tokens))| Day { day, cost, tokens })
            .collect(),
        cost: cost_total,
        tokens: total,
        sessions: all_sessions.len(),
        unpriced,
        prices_checked: PRICES_CHECKED,
        sources,
    }
}

/// The site whose folder holds `folder` (the deepest one, for a site inside
/// another's folder).
fn site_of(folder: &Path, sites: &[SiteFolders]) -> Option<String> {
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase();
    let folder = norm(folder);
    sites
        .iter()
        .flat_map(|s| s.folders.iter().map(move |f| (s, norm(f))))
        .filter(|(_, f)| {
            let f = f.trim_end_matches('/');
            !f.is_empty() && (folder == f || folder.starts_with(&format!("{f}/")))
        })
        .max_by_key(|(_, f)| f.len())
        .map(|(s, _)| s.domain.clone())
}

fn day_of(at: i64) -> String {
    let m = crate::scheduler::clock::utc(at);
    format!("{:04}-{:02}-{:02}", m.year, m.month, m.day)
}

/// Claude Code keeps a log per session under `projects`, in
/// `CLAUDE_CONFIG_DIR` (several, split by commas) or `~/.claude` and
/// `~/.config/claude`.
fn claude_dirs(user_home: &Path) -> Vec<PathBuf> {
    if let Some(dirs) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        let dirs = dirs.to_string_lossy().into_owned();
        let found: Vec<PathBuf> = dirs
            .split(',')
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(|d| PathBuf::from(d).join("projects"))
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    vec![
        user_home.join(".claude").join("projects"),
        user_home.join(".config").join("claude").join("projects"),
    ]
}

/// Codex keeps a log per session under `sessions/YYYY/MM/DD` in
/// `CODEX_HOME` or `~/.codex`; old ones move to `archived_sessions`.
fn codex_dirs(user_home: &Path) -> Vec<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home.join(".codex"));
    vec![home.join("sessions"), home.join("archived_sessions")]
}

/// `.jsonl` files under `dir` (five folders deep at most) changed since
/// `since`.
fn jsonl_files(dir: &Path, since: SystemTime) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, since: SystemTime, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() && depth < 5 {
                walk(&path, depth + 1, since, out);
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "jsonl")
                && entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t >= since)
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 0, since, &mut out);
    out
}

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(default)]
    timestamp: String,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default, rename = "sessionId")]
    session: Option<String>,
    #[serde(default, rename = "requestId")]
    request: Option<String>,
    #[serde(default)]
    message: Option<ClaudeMessage>,
}

#[derive(Deserialize)]
struct ClaudeMessage {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    usage: Option<ClaudeUsage>,
}

#[derive(Deserialize)]
struct ClaudeUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

/// A Claude Code log writes one line per part of an answer, each with the
/// answer's whole usage, so an answer counts once (by its message and
/// request ids).
pub fn claude_turns(file: &Path) -> Vec<Turn> {
    let Ok(f) = std::fs::File::open(file) else {
        return Vec::new();
    };
    let fallback_session = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut turns = Vec::new();
    for line in BufReader::new(f).lines().map_while(std::result::Result::ok) {
        // Most lines are prompts and tool output; skip them unparsed.
        if !line.contains("\"usage\"") {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<ClaudeLine>(&line) else {
            continue;
        };
        let Some(message) = parsed.message else {
            continue;
        };
        let (Some(usage), Some(model)) = (message.usage, message.model) else {
            continue;
        };
        // Answers made up by Claude Code itself (errors) cost nothing.
        if model == "<synthetic>" || parsed.timestamp.len() < 10 {
            continue;
        }
        if let Some(id) = &message.id {
            let key = format!("{id}:{}", parsed.request.as_deref().unwrap_or(""));
            if !seen.insert(key) {
                continue;
            }
        }
        let Some(folder) = parsed.cwd else {
            continue;
        };
        turns.push(Turn {
            tool: "claude-code",
            model,
            folder,
            day: parsed.timestamp[..10].to_string(),
            session: parsed.session.unwrap_or_else(|| fallback_session.clone()),
            tokens: Tokens {
                input: usage.input_tokens,
                output: usage.output_tokens,
                cache_write: usage.cache_creation_input_tokens,
                cache_read: usage.cache_read_input_tokens,
            },
        });
    }
    turns
}

#[derive(Deserialize)]
struct CodexLine {
    #[serde(default)]
    timestamp: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    payload: serde_json::Value,
}

#[derive(Default, Clone, Copy, Deserialize)]
struct CodexUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

/// A Codex log names its folder and model first (`session_meta`,
/// `turn_context`) and then reports running totals (`token_count`); each
/// turn is the growth since the last total. Codex counts cached tokens
/// inside its input; here they are kept apart.
pub fn codex_turns(file: &Path) -> Vec<Turn> {
    let Ok(f) = std::fs::File::open(file) else {
        return Vec::new();
    };
    let mut session = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut folder: Option<PathBuf> = None;
    let mut model: Option<String> = None;
    let mut last = CodexUsage::default();
    let mut turns = Vec::new();
    for line in BufReader::new(f).lines().map_while(std::result::Result::ok) {
        if !(line.contains("session_meta")
            || line.contains("turn_context")
            || line.contains("token_count"))
        {
            continue;
        }
        let Ok(parsed) = serde_json::from_str::<CodexLine>(&line) else {
            continue;
        };
        let payload = &parsed.payload;
        let text = |key: &str| payload.get(key).and_then(|v| v.as_str()).map(String::from);
        match parsed.kind.as_str() {
            "session_meta" => {
                if let Some(id) = text("id") {
                    session = id;
                }
                if let Some(cwd) = text("cwd") {
                    folder = Some(cwd.into());
                }
                if let Some(m) = text("model") {
                    model = Some(m);
                }
            }
            "turn_context" => {
                if let Some(cwd) = text("cwd") {
                    folder = Some(cwd.into());
                }
                if let Some(m) = text("model") {
                    model = Some(m);
                }
            }
            "event_msg" if text("type").as_deref() == Some("token_count") => {
                let info = payload.get("info").filter(|i| !i.is_null());
                let Some(info) = info else {
                    continue;
                };
                let read = |key: &str| {
                    info.get(key)
                        .and_then(|v| serde_json::from_value::<CodexUsage>(v.clone()).ok())
                };
                let used = match read("total_token_usage") {
                    Some(total) => {
                        // The same total sent twice adds nothing.
                        let grown = CodexUsage {
                            input_tokens: total.input_tokens.saturating_sub(last.input_tokens),
                            cached_input_tokens: total
                                .cached_input_tokens
                                .saturating_sub(last.cached_input_tokens),
                            output_tokens: total.output_tokens.saturating_sub(last.output_tokens),
                        };
                        last = total;
                        grown
                    }
                    None => match read("last_token_usage") {
                        Some(one) => one,
                        None => continue,
                    },
                };
                if used.input_tokens + used.output_tokens == 0 {
                    continue;
                }
                let (Some(dir), true) = (&folder, parsed.timestamp.len() >= 10) else {
                    continue;
                };
                let cached = used.cached_input_tokens.min(used.input_tokens);
                turns.push(Turn {
                    tool: "codex",
                    model: model.clone().unwrap_or_else(|| "unknown".into()),
                    folder: dir.clone(),
                    day: parsed.timestamp[..10].to_string(),
                    session: session.clone(),
                    tokens: Tokens {
                        input: used.input_tokens - cached,
                        output: used.output_tokens,
                        cache_write: 0,
                        cache_read: cached,
                    },
                });
            }
            _ => {}
        }
    }
    turns
}

/// List prices in dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    /// Five-minute cache writes, which Claude Code uses.
    pub cache_write: f64,
    pub cache_read: f64,
    /// Prices for a prompt over `long_from` tokens (Claude Haiku 5.5).
    pub long: Option<(u64, &'static Price)>,
}

impl Price {
    pub fn cost(&self, t: &Tokens) -> f64 {
        let prompt = t.input + t.cache_write + t.cache_read;
        if let Some((from, long)) = self.long {
            if prompt > from {
                return long.cost(t);
            }
        }
        (t.input as f64 * self.input
            + t.output as f64 * self.output
            + t.cache_write as f64 * self.cache_write
            + t.cache_read as f64 * self.cache_read)
            / 1_000_000.0
    }
}

const fn p(input: f64, cache_write: f64, cache_read: f64, output: f64) -> Price {
    Price {
        input,
        output,
        cache_write,
        cache_read,
        long: None,
    }
}

static HAIKU_5_5_LONG: Price = p(0.50, 0.625, 0.05, 2.50);

/// Checked on the providers' price pages on [`PRICES_CHECKED`]. A model id
/// matches the longest name it starts with (after `claude-`), so dated ids
/// such as `claude-sonnet-4-5-20250929` find theirs.
static PRICES: &[(&str, Price)] = &[
    ("fable-5-2", p(8.0, 10.0, 0.20, 40.0)),
    ("fable-5-1", p(10.0, 12.5, 0.25, 50.0)),
    ("fable-5", p(10.0, 12.5, 1.0, 50.0)),
    ("mythos-5-2", p(8.0, 10.0, 0.20, 40.0)),
    ("mythos-5-1", p(10.0, 12.5, 0.25, 50.0)),
    ("mythos-5", p(10.0, 12.5, 1.0, 50.0)),
    ("opus-5-6", p(4.0, 5.0, 0.20, 20.0)),
    ("opus-5-5", p(4.0, 5.0, 0.20, 20.0)),
    ("opus-5", p(5.0, 6.25, 0.50, 25.0)),
    ("opus-4-8", p(5.0, 6.25, 0.50, 25.0)),
    ("opus-4-7", p(5.0, 6.25, 0.50, 25.0)),
    ("opus-4-6", p(5.0, 6.25, 0.50, 25.0)),
    ("opus-4-5", p(5.0, 6.25, 0.50, 25.0)),
    ("opus-4-1", p(15.0, 18.75, 1.50, 75.0)),
    ("opus-4", p(15.0, 18.75, 1.50, 75.0)),
    ("sonnet-5-6", p(2.0, 2.5, 0.10, 10.0)),
    ("sonnet-5-5", p(2.0, 2.5, 0.10, 10.0)),
    ("sonnet-5", p(2.0, 2.5, 0.20, 10.0)),
    ("sonnet-4-6", p(3.0, 3.75, 0.30, 15.0)),
    ("sonnet-4-5", p(3.0, 3.75, 0.30, 15.0)),
    ("sonnet-4", p(3.0, 3.75, 0.30, 15.0)),
    (
        "haiku-5-5",
        Price {
            long: Some((100_000, &HAIKU_5_5_LONG)),
            ..p(0.10, 0.125, 0.01, 0.50)
        },
    ),
    ("haiku-4-5", p(1.0, 1.25, 0.10, 5.0)),
    ("gpt-6.3-astra", p(8.0, 0.0, 0.40, 40.0)),
    ("gpt-6.2-sol", p(2.0, 0.0, 0.10, 10.0)),
    ("gpt-6.1-terra", p(1.0, 0.0, 0.05, 5.0)),
    ("gpt-6-luna", p(0.10, 0.0, 0.01, 0.50)),
];

/// The list price of a model, if known.
pub fn price(model: &str) -> Option<Price> {
    let model = model.to_lowercase();
    let name = model.strip_prefix("claude-").unwrap_or(&model);
    // `[1m]` and other tags Claude Code adds after the id.
    let name = name.split('[').next().unwrap_or(name);
    PRICES
        .iter()
        .filter(|(id, _)| {
            name == *id
                || name.starts_with(&format!("{id}-"))
                || name.starts_with(&format!("{id}@"))
        })
        .max_by_key(|(id, _)| id.len())
        .map(|(_, price)| *price)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, lines: &[serde_json::Value]) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        std::fs::write(&path, text.join("\n")).unwrap();
        path
    }

    #[test]
    fn claude_answers_count_once() {
        let dir = crate::testutil::tempdir();
        let answer = |part: &str| {
            serde_json::json!({
                "type": "assistant",
                "timestamp": "2026-12-20T10:00:00.000Z",
                "cwd": "C:\\Sites\\shop",
                "sessionId": "s1",
                "requestId": "r1",
                "message": {
                    "id": "m1",
                    "model": "claude-opus-5-6",
                    "content": [{"type": "text", "text": part}],
                    "usage": {
                        "input_tokens": 10,
                        "cache_creation_input_tokens": 1000,
                        "cache_read_input_tokens": 20000,
                        "output_tokens": 500
                    }
                }
            })
        };
        let file = write(
            &dir,
            "s1.jsonl",
            &[
                serde_json::json!({"type": "user", "message": {"content": "hi"}}),
                answer("a"),
                answer("b"),
                serde_json::json!({
                    "type": "assistant",
                    "timestamp": "2026-12-20T10:00:01.000Z",
                    "cwd": "C:\\Sites\\shop",
                    "message": {"id": "m2", "model": "<synthetic>", "usage": {"input_tokens": 0, "output_tokens": 0}}
                }),
            ],
        );
        let turns = claude_turns(&file);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].tokens.cache_read, 20000);
        assert_eq!(turns[0].day, "2026-12-20");
        // 10*4 + 1000*5 + 20000*0.2 + 500*20, per million.
        let cost = price(&turns[0].model).unwrap().cost(&turns[0].tokens);
        assert!((cost - 0.01904).abs() < 1e-9, "{cost}");
    }

    #[test]
    fn codex_counts_growth_of_its_totals() {
        let dir = crate::testutil::tempdir();
        let count = |input: u64, cached: u64, output: u64| {
            serde_json::json!({
                "timestamp": "2026-12-21T08:00:00.000Z",
                "type": "event_msg",
                "payload": {"type": "token_count", "info": {
                    "total_token_usage": {"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output}
                }}
            })
        };
        let file = write(
            &dir,
            "rollout-1.jsonl",
            &[
                serde_json::json!({"timestamp": "2026-12-21T08:00:00.000Z", "type": "session_meta",
                    "payload": {"id": "c1", "cwd": "D:\\Sites\\blog"}}),
                serde_json::json!({"timestamp": "2026-12-21T08:00:00.000Z", "type": "turn_context",
                    "payload": {"cwd": "D:\\Sites\\blog", "model": "gpt-6.2-sol"}}),
                count(1000, 0, 100),
                count(1000, 0, 100),
                count(3000, 1500, 300),
                serde_json::json!({"timestamp": "2026-12-21T08:00:00.000Z", "type": "event_msg",
                    "payload": {"type": "token_count", "info": null}}),
            ],
        );
        let turns = codex_turns(&file);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].tokens.input, 500);
        assert_eq!(turns[1].tokens.cache_read, 1500);
        assert_eq!(turns[1].tokens.output, 200);
        assert_eq!(turns[1].session, "c1");
    }

    #[test]
    fn finds_prices_of_dated_and_tagged_ids() {
        assert_eq!(price("claude-sonnet-4-5-20250929").unwrap().input, 3.0);
        assert_eq!(price("claude-opus-4-1-20250805").unwrap().input, 15.0);
        assert_eq!(price("claude-opus-4-20250514").unwrap().input, 15.0);
        assert_eq!(price("claude-opus-5-6[1m]").unwrap().input, 4.0);
        assert_eq!(price("claude-fable-5-2").unwrap().output, 40.0);
        assert!(price("gpt-4o").is_none());
        let haiku = price("claude-haiku-5-5").unwrap();
        let small = Tokens {
            input: 50_000,
            ..Tokens::default()
        };
        assert!((haiku.cost(&small) - 0.005).abs() < 1e-9);
        // Over 100,000 prompt tokens the whole answer costs the long price.
        let long = Tokens {
            input: 200_000,
            ..Tokens::default()
        };
        assert!((haiku.cost(&long) - 0.1).abs() < 1e-9);
    }

    #[test]
    fn rows_go_to_the_deepest_site_folder() {
        let sites = [
            SiteFolders {
                domain: "shop.stack".into(),
                folders: vec!["C:\\Sites\\shop".into()],
            },
            SiteFolders {
                domain: "theme.stack".into(),
                folders: vec!["C:/Sites/shop/wp-content/themes/x".into()],
            },
        ];
        assert_eq!(
            site_of(Path::new("C:\\Sites\\shop"), &sites).as_deref(),
            Some("shop.stack")
        );
        assert_eq!(
            site_of(
                Path::new("c:\\sites\\shop\\wp-content\\themes\\x\\src"),
                &sites
            )
            .as_deref(),
            Some("theme.stack")
        );
        assert_eq!(site_of(Path::new("C:\\Sites\\shopping"), &sites), None);
    }

    #[test]
    fn a_report_sums_per_day_and_row() {
        let turn = |model: &str, day: &str, session: &str| Turn {
            tool: "claude-code",
            model: model.into(),
            folder: "/s/shop".into(),
            day: day.into(),
            session: session.into(),
            tokens: Tokens {
                input: 1_000_000,
                ..Tokens::default()
            },
        };
        let now = 1_766_318_400; // 2025-12-21 12:00 UTC
        let report = sum(
            vec![
                turn("claude-sonnet-5-6", "2025-12-21", "a"),
                turn("claude-sonnet-5-6", "2025-12-20", "b"),
                turn("mystery-1", "2025-12-21", "a"),
            ],
            2,
            now,
            &[SiteFolders {
                domain: "shop.stack".into(),
                folders: vec!["/s/shop".into()],
            }],
            Vec::new(),
        );
        assert_eq!(report.per_day.len(), 2);
        assert!((report.cost - 4.0).abs() < 1e-9);
        assert_eq!(report.sessions, 2);
        assert_eq!(report.unpriced, vec!["mystery-1".to_string()]);
        assert_eq!(report.rows[0].sessions, 2);
        assert_eq!(report.rows[0].site.as_deref(), Some("shop.stack"));
        assert!(report.rows.iter().any(|r| r.cost.is_none()));
    }
}
