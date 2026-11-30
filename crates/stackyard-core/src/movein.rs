//! Move in from other local tools: XAMPP, Laragon, Local (by Flywheel)
//! and WordPress Studio. Their sites are found where those tools keep
//! them and added to Stackyard where they are; their MySQL databases are
//! copied into Stackyard's server and checked table by table (the row
//! count of every table must match). Nothing of the other tool is changed:
//! its folders and settings stay, and a site or database Stackyard has
//! already is never overwritten.
//!
//! To read a database, the tool's own MySQL is started for a moment on a
//! spare port with its own data folder, dumped with its own mysqldump, and
//! stopped again. So the tool's MySQL must not be running at the time.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::databases::{ident, literal, Client};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Xampp,
    Laragon,
    Local,
    Studio,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Xampp => "XAMPP",
            Tool::Laragon => "Laragon",
            Tool::Local => "Local",
            Tool::Studio => "WordPress Studio",
        }
    }
}

/// A MySQL of another tool: its programs and data folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbServer {
    pub mysqld: PathBuf,
    pub data: PathBuf,
    /// The passwords to try for `root`, in order.
    pub passwords: Vec<String>,
}

impl DbServer {
    fn tool(&self, name: &str) -> PathBuf {
        let exe = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        };
        self.mysqld.with_file_name(exe)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSite {
    pub tool: Tool,
    /// The folder's name, used as the site's name.
    pub name: String,
    pub path: PathBuf,
    /// Its database, from wp-config.php or .env, when it has one.
    pub database: Option<String>,
    /// The server that database is in.
    pub server: Option<DbServer>,
    /// Studio sites keep their database in a file (SQLite).
    pub sqlite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub tool: Tool,
    pub root: PathBuf,
    pub sites: Vec<FoundSite>,
}

/// Where to look: drive roots (`C:\`, `D:\`), the user's folder and
/// `%APPDATA%`.
pub struct Places {
    pub drives: Vec<PathBuf>,
    pub user: PathBuf,
    pub appdata: PathBuf,
}

impl Places {
    pub fn current() -> Places {
        let drives = if cfg!(windows) {
            ["C:\\", "D:\\", "E:\\"]
                .iter()
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
                .collect()
        } else {
            vec![PathBuf::from("/opt"), PathBuf::from("/")]
        };
        let user = dirs::home_dir().unwrap_or_default();
        let appdata = dirs::config_dir().unwrap_or_default();
        Places {
            drives,
            user,
            appdata,
        }
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    list.sort();
    list
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// The database a project uses: `DB_NAME` in wp-config.php, or
/// `DB_DATABASE` in .env.
pub fn project_database(dir: &Path) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(dir.join("wp-config.php")) {
        if let Some(name) = crate::wordpress::config::WpConfig::read(&text).get("DB_NAME") {
            return Some(name.to_string());
        }
    }
    let env = std::fs::read_to_string(dir.join(".env")).ok()?;
    env.lines().find_map(|line| {
        let value = line.trim().strip_prefix("DB_DATABASE=")?;
        let value = value.trim().trim_matches(['"', '\'']);
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// Folders XAMPP puts in htdocs itself.
const XAMPP_OWN: &[&str] = &[
    "dashboard",
    "img",
    "webalizer",
    "xampp",
    "forbidden",
    "restricted",
];

fn folder_sites(
    tool: Tool,
    www: &Path,
    skip: &[&str],
    server: Option<&DbServer>,
) -> Vec<FoundSite> {
    subdirs(www)
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_string();
            if skip.contains(&name.as_str()) || name.starts_with('.') {
                return None;
            }
            let database = project_database(&path);
            Some(FoundSite {
                tool,
                name,
                server: database.as_ref().and(server.cloned()),
                database,
                path,
                sqlite: false,
            })
        })
        .collect()
}

fn xampp(root: &Path) -> Option<Found> {
    let www = root.join("htdocs");
    if !www.is_dir() {
        return None;
    }
    let mysqld = root.join("mysql").join("bin").join(exe("mysqld"));
    let server = mysqld.is_file().then(|| DbServer {
        mysqld,
        data: root.join("mysql").join("data"),
        passwords: vec![String::new()],
    });
    Some(Found {
        tool: Tool::Xampp,
        root: root.to_owned(),
        sites: folder_sites(Tool::Xampp, &www, XAMPP_OWN, server.as_ref()),
    })
}

fn laragon(root: &Path) -> Option<Found> {
    let www = root.join("www");
    if !www.is_dir() {
        return None;
    }
    // The newest MySQL in bin/mysql, and its data folder: `data/mysql-8`
    // for MySQL 8, `data/mysql` for older ones.
    let mysql = subdirs(&root.join("bin").join("mysql"))
        .into_iter()
        .next_back();
    let server = mysql.and_then(|dir| {
        let mysqld = dir.join("bin").join(exe("mysqld"));
        let version = dir.file_name()?.to_str()?.to_ascii_lowercase();
        let major = version
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .split('.')
            .next()
            .unwrap_or("")
            .to_string();
        let data = [format!("mysql-{major}"), "mysql".to_string()]
            .iter()
            .map(|n| root.join("data").join(n))
            .find(|p| p.is_dir())?;
        mysqld.is_file().then(|| DbServer {
            mysqld,
            data,
            passwords: vec![String::new()],
        })
    });
    Some(Found {
        tool: Tool::Laragon,
        root: root.to_owned(),
        sites: folder_sites(Tool::Laragon, &www, &[], server.as_ref()),
    })
}

/// Local keeps its sites in `%APPDATA%\Local\sites.json`; each runs its
/// own MySQL with data in `run\<id>\mysql\data`.
fn local(places: &Places) -> Option<Found> {
    let base = places.appdata.join("Local");
    let text = std::fs::read_to_string(base.join("sites.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let services = base.join("lightning-services");
    let mut sites = Vec::new();
    for (id, site) in json.as_object()? {
        let Some(name) = site.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(path) = site.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        let path = match path.strip_prefix("~") {
            Some(rest) => places.user.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(path),
        };
        let public = path.join("app").join("public");
        if !public.is_dir() {
            continue;
        }
        let database = site
            .pointer("/mysql/database")
            .and_then(|v| v.as_str())
            .unwrap_or("local")
            .to_string();
        let password = site
            .pointer("/mysql/password")
            .and_then(|v| v.as_str())
            .unwrap_or("root")
            .to_string();
        let version = site
            .pointer("/services/mysql/version")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mysqld = subdirs(&services)
            .into_iter()
            .filter(|d| {
                d.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&format!("mysql-{version}")))
            })
            .flat_map(|d| {
                [
                    d.join("bin/win64/bin").join(exe("mysqld")),
                    d.join("bin/linux/bin").join(exe("mysqld")),
                    d.join("bin/darwin/bin").join(exe("mysqld")),
                ]
            })
            .find(|p| p.is_file());
        let data = base.join("run").join(id).join("mysql").join("data");
        let server = mysqld.filter(|_| data.is_dir()).map(|mysqld| DbServer {
            mysqld,
            data,
            passwords: vec![password, String::new()],
        });
        sites.push(FoundSite {
            tool: Tool::Local,
            name: name.to_string(),
            path: public,
            database: server.as_ref().map(|_| database),
            server,
            sqlite: false,
        });
    }
    (!sites.is_empty()).then_some(Found {
        tool: Tool::Local,
        root: base,
        sites,
    })
}

/// Studio keeps sites in `~/Studio/<name>`, each with its database in
/// `wp-content/database/.ht.sqlite`.
fn studio(places: &Places) -> Option<Found> {
    let root = places.user.join("Studio");
    let sites: Vec<FoundSite> = subdirs(&root)
        .into_iter()
        .filter(|p| p.join("wp-config.php").is_file() || p.join("wp-content").is_dir())
        .filter_map(|path| {
            Some(FoundSite {
                tool: Tool::Studio,
                name: path.file_name()?.to_str()?.to_string(),
                sqlite: path.join("wp-content/database/.ht.sqlite").is_file(),
                path,
                database: None,
                server: None,
            })
        })
        .collect();
    (!sites.is_empty()).then_some(Found {
        tool: Tool::Studio,
        root,
        sites,
    })
}

/// Every install of the four tools found in `places`.
pub fn find(places: &Places) -> Vec<Found> {
    let mut found = Vec::new();
    for drive in &places.drives {
        found.extend(xampp(&drive.join("xampp")));
        found.extend(laragon(&drive.join("laragon")));
    }
    found.extend(local(places));
    found.extend(studio(places));
    found
}

/// A name for the site from its folder: lowercase letters, digits and
/// dashes.
pub fn site_name(folder: &str) -> String {
    let s: String = folder
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "site".into()
    } else {
        s
    }
}

// ---------------------------------------------------------------------------
// Databases

/// The other tool's MySQL, started for a moment on a spare port.
struct Borrowed {
    child: Child,
    port: u16,
    password: String,
    server: DbServer,
}

impl Borrowed {
    fn start(server: &DbServer) -> Result<Borrowed> {
        if !server.data.is_dir() {
            return Err(Error::Database(format!(
                "no MySQL data folder at {}",
                server.data.display()
            )));
        }
        let port = (33_990..34_090)
            .find(|p| crate::ports::is_free(*p))
            .ok_or_else(|| Error::Database("no free port to read the database".into()))?;
        let mut cmd = Command::new(&server.mysqld);
        cmd.arg("--no-defaults")
            .arg(format!("--datadir={}", server.data.display()))
            .arg(format!("--port={port}"))
            .args(["--bind-address=127.0.0.1", "--skip-log-bin", "--console"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        crate::platform::hide_console(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| {
            Error::Database(format!("could not start {}: {e}", server.mysqld.display()))
        })?;
        let started = Instant::now();
        loop {
            if let Ok(Some(_)) = child.try_wait() {
                let mut text = String::new();
                if let Some(mut err) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut err, &mut text);
                }
                let locked = text.contains("lock") || text.contains("in use");
                return Err(Error::Database(if locked {
                    "its MySQL is running; stop MySQL in that tool first, then try again".into()
                } else {
                    let last = text
                        .lines()
                        .rev()
                        .find(|l| l.contains("ERROR"))
                        .unwrap_or("");
                    format!("its MySQL did not start. {last}")
                }));
            }
            if !crate::ports::is_free(port) {
                break;
            }
            if started.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                return Err(Error::Database("its MySQL did not start in time".into()));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        // Its stderr is not read from now on; don't let it fill and block.
        drop(child.stderr.take());
        let mut borrowed = Borrowed {
            child,
            port,
            password: String::new(),
            server: server.clone(),
        };
        let password = server
            .passwords
            .iter()
            .find(|p| {
                borrowed.password = (*p).clone();
                borrowed.sql("SELECT 1").is_ok()
            })
            .cloned();
        match password {
            Some(p) => {
                borrowed.password = p;
                Ok(borrowed)
            }
            None => Err(Error::Database(
                "could not log in to its MySQL as root with the usual password".into(),
            )),
        }
    }

    fn login_args(&self, cmd: &mut Command) {
        cmd.arg("--no-defaults")
            .args(["--protocol=TCP", "--host=127.0.0.1", "--user=root"])
            .arg(format!("--port={}", self.port));
        if !self.password.is_empty() {
            cmd.arg(format!("--password={}", self.password));
        }
        crate::platform::hide_console(cmd);
    }

    /// Runs SQL and returns its rows as tab-separated lines.
    fn sql(&self, sql: &str) -> Result<Vec<String>> {
        let mut cmd = Command::new(self.server.tool("mysql"));
        self.login_args(&mut cmd);
        let out = cmd
            .args(["--batch", "--skip-column-names", "-e", sql])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Error::Database(e.to_string()))?;
        if !out.status.success() {
            return Err(Error::Database(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect())
    }

    fn databases(&self) -> Result<Vec<String>> {
        Ok(self
            .sql("SHOW DATABASES")?
            .into_iter()
            .filter(|d| !SYSTEM.contains(&d.as_str()))
            .collect())
    }

    fn dump(&self, database: &str, dest: &Path) -> Result<()> {
        let mut cmd = Command::new(self.server.tool("mysqldump"));
        self.login_args(&mut cmd);
        let out = cmd
            .args([
                "--single-transaction",
                "--routines",
                "--triggers",
                "--hex-blob",
                "--skip-lock-tables",
                "--default-character-set=utf8mb4",
            ])
            .arg(format!("--result-file={}", dest.display()))
            .arg(database)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Error::Database(e.to_string()))?;
        if !out.status.success() {
            return Err(Error::Database(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        Ok(())
    }

    fn stop(mut self) {
        let mut cmd = Command::new(self.server.tool("mysqladmin"));
        self.login_args(&mut cmd);
        let _ = cmd
            .arg("shutdown")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(30) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        let _ = self.child.kill();
    }
}

const SYSTEM: &[&str] = &[
    "information_schema",
    "mysql",
    "performance_schema",
    "sys",
    "phpmyadmin",
    "test",
];

/// Each base table's row count, by an exact `COUNT(*)`.
fn count_sql(database: &str, tables: &[String]) -> String {
    tables
        .iter()
        .map(|t| {
            format!(
                "SELECT {}, COUNT(*) FROM {}.{}",
                literal(t),
                ident(database),
                ident(t)
            )
        })
        .collect::<Vec<_>>()
        .join(" UNION ALL ")
}

fn tables_sql(database: &str) -> String {
    format!(
        "SELECT table_name FROM information_schema.tables WHERE table_schema = {} AND table_type = 'BASE TABLE' ORDER BY table_name",
        literal(database)
    )
}

fn parse_counts(lines: &[String]) -> Vec<(String, u64)> {
    let mut counts: Vec<(String, u64)> = lines
        .iter()
        .filter_map(|l| {
            let (t, n) = l.rsplit_once('\t')?;
            Some((t.to_string(), n.trim().parse().ok()?))
        })
        .collect();
    counts.sort();
    counts
}

/// A dump, with collations MySQL 8 has and MariaDB doesn't (and the other
/// way round) swapped for ones both have.
fn portable_copy(from: &Path, to: &Path) -> Result<()> {
    use std::io::{BufRead, Write};
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Io { path, source }
    };
    let reader = std::io::BufReader::new(std::fs::File::open(from).map_err(io(from))?);
    let mut out = std::io::BufWriter::new(std::fs::File::create(to).map_err(io(to))?);
    for line in reader.split(b'\n') {
        let line = line.map_err(io(from))?;
        if line.starts_with(b"INSERT") {
            out.write_all(&line).map_err(io(to))?;
        } else {
            let text = crate::wordpress::sync::portable_line(&String::from_utf8_lossy(&line));
            out.write_all(text.as_bytes()).map_err(io(to))?;
        }
        out.write_all(b"\n").map_err(io(to))?;
    }
    out.flush().map_err(io(to))
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MovedDatabase {
    /// The name in the other tool.
    pub from: String,
    /// The name in Stackyard (the same).
    pub name: String,
    pub tables: usize,
    pub rows: u64,
    /// Tables whose row count differs after the copy, with both counts.
    pub mismatched: Vec<(String, u64, u64)>,
}

/// Copies `databases` from another tool's MySQL into Stackyard's under
/// the same names (one Stackyard has already is left alone), and checks
/// every table's row count afterwards. Results come back in the same order.
pub fn move_databases(
    home: &Path,
    server: &DbServer,
    databases: &[String],
    progress: &mut dyn FnMut(&str),
) -> Result<Vec<Result<MovedDatabase>>> {
    let ours = Client::open(home)?;
    let taken: Vec<String> = ours.databases()?.into_iter().map(|d| d.name).collect();
    let temp = home.join("downloads").join("move-in");
    std::fs::create_dir_all(&temp).map_err(|source| Error::Io {
        path: temp.clone(),
        source,
    })?;
    progress("starting");
    let theirs = Borrowed::start(server)?;
    let mut results = Vec::new();
    let mut used = taken.clone();
    for database in databases {
        progress(database);
        let one = (|| -> Result<MovedDatabase> {
            if used.contains(database) {
                return Err(Error::Database(format!(
                    "Stackyard already has a database named {database}; it was left as it is"
                )));
            }
            let name = database.clone();
            let tables = theirs.sql(&tables_sql(database))?;
            let before = if tables.is_empty() {
                Vec::new()
            } else {
                parse_counts(&theirs.sql(&count_sql(database, &tables))?)
            };
            let raw = temp.join(format!("{name}.raw.sql"));
            let file = temp.join(format!("{name}.sql"));
            theirs.dump(database, &raw)?;
            portable_copy(&raw, &file)?;
            let _ = std::fs::remove_file(&raw);
            let loaded = ours.load(&name, &file);
            let _ = std::fs::remove_file(&file);
            loaded?;
            used.push(name.clone());
            let after = if tables.is_empty() {
                Vec::new()
            } else {
                let set = ours.rows(&name, &count_sql(&name, &tables))?;
                let lines: Vec<String> = set
                    .rows
                    .into_iter()
                    .map(|r| {
                        r.into_iter()
                            .map(Option::unwrap_or_default)
                            .collect::<Vec<_>>()
                            .join("\t")
                    })
                    .collect();
                parse_counts(&lines)
            };
            let mismatched = before
                .iter()
                .filter_map(|(t, n)| {
                    let m = after.iter().find(|(a, _)| a == t).map_or(0, |(_, m)| *m);
                    (m != *n).then(|| (t.clone(), *n, m))
                })
                .collect();
            Ok(MovedDatabase {
                from: database.clone(),
                name,
                tables: before.len(),
                rows: before.iter().map(|(_, n)| n).sum(),
                mismatched,
            })
        })();
        results.push(one);
    }
    theirs.stop();
    let _ = std::fs::remove_dir_all(&temp);
    Ok(results)
}

/// The databases in another tool's MySQL (it is started for a moment).
pub fn list_databases(server: &DbServer) -> Result<Vec<String>> {
    let theirs = Borrowed::start(server)?;
    let list = theirs.databases();
    theirs.stop();
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_xampp_laragon_local_and_studio() {
        let root = crate::testutil::tempdir();
        let drive = root.join("C");
        // XAMPP with one WordPress site and its own folders.
        let x = drive.join("xampp");
        std::fs::create_dir_all(x.join("htdocs/dashboard")).unwrap();
        std::fs::create_dir_all(x.join("htdocs/My Shop")).unwrap();
        std::fs::write(
            x.join("htdocs/My Shop/wp-config.php"),
            "<?php define( 'DB_NAME', 'shop' );",
        )
        .unwrap();
        std::fs::create_dir_all(x.join("mysql/bin")).unwrap();
        std::fs::create_dir_all(x.join("mysql/data/shop")).unwrap();
        std::fs::write(x.join("mysql/bin").join(exe("mysqld")), "").unwrap();
        // Laragon with a Laravel app.
        let l = drive.join("laragon");
        std::fs::create_dir_all(l.join("www/api")).unwrap();
        std::fs::write(
            l.join("www/api/.env"),
            "APP_NAME=x\nDB_DATABASE=\"api_db\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(l.join("bin/mysql/mysql-8.0.30-winx64/bin")).unwrap();
        std::fs::write(
            l.join("bin/mysql/mysql-8.0.30-winx64/bin")
                .join(exe("mysqld")),
            "",
        )
        .unwrap();
        std::fs::create_dir_all(l.join("data/mysql-8")).unwrap();
        // Local.
        let user = root.join("user");
        let appdata = root.join("appdata");
        std::fs::create_dir_all(user.join("Local Sites/blog/app/public")).unwrap();
        std::fs::create_dir_all(appdata.join("Local/run/abc/mysql/data")).unwrap();
        let bin = appdata.join("Local/lightning-services/mysql-8.0.16+6/bin/win64/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(exe("mysqld")), "").unwrap();
        std::fs::write(
            appdata.join("Local/sites.json"),
            r#"{"abc":{"name":"Blog Site","path":"~/Local Sites/blog","mysql":{"database":"local","user":"root","password":"root"},"services":{"mysql":{"version":"8.0.16"}}}}"#,
        )
        .unwrap();
        // Studio.
        std::fs::create_dir_all(user.join("Studio/notes/wp-content/database")).unwrap();
        std::fs::write(user.join("Studio/notes/wp-content/database/.ht.sqlite"), "").unwrap();

        let found = find(&Places {
            drives: vec![drive],
            user,
            appdata,
        });
        let tools: Vec<Tool> = found.iter().map(|f| f.tool).collect();
        assert_eq!(
            tools,
            [Tool::Xampp, Tool::Laragon, Tool::Local, Tool::Studio]
        );
        let shop = &found[0].sites;
        assert_eq!(shop.len(), 1, "{shop:?}");
        assert_eq!(shop[0].name, "My Shop");
        assert_eq!(site_name(&shop[0].name), "my-shop");
        assert_eq!(shop[0].database.as_deref(), Some("shop"));
        assert!(shop[0].server.is_some());
        let api = &found[1].sites[0];
        assert_eq!(api.database.as_deref(), Some("api_db"));
        assert!(api.server.as_ref().unwrap().data.ends_with("mysql-8"));
        let blog = &found[2].sites[0];
        assert_eq!(site_name(&blog.name), "blog-site");
        assert!(blog.path.ends_with("app/public"));
        assert_eq!(blog.database.as_deref(), Some("local"));
        assert_eq!(blog.server.as_ref().unwrap().passwords[0], "root");
        let notes = &found[3].sites[0];
        assert!(notes.sqlite);
        assert!(notes.server.is_none());
    }

    #[test]
    fn counts_rows_per_table() {
        let sql = count_sql("shop", &["wp_posts".into(), "a`b".into()]);
        assert!(
            sql.contains("SELECT 'wp_posts', COUNT(*) FROM `shop`.`wp_posts`"),
            "{sql}"
        );
        assert!(sql.contains(" UNION ALL "));
        assert!(sql.contains("`a``b`"), "{sql}");
        let counts = parse_counts(&["wp_posts\t12".into(), "a\t3".into(), "junk".into()]);
        assert_eq!(counts, vec![("a".into(), 3), ("wp_posts".into(), 12)]);
    }
}
