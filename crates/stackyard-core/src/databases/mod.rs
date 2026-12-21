//! The Databases screen and `stackyard db`: list, create and drop
//! databases, browse tables, run queries, and back up and restore. It
//! drives the `mysql` and `mysqldump` programs that come with MySQL and
//! MariaDB, and `psql` and `pg_dump` for PostgreSQL ([`postgres`]), so no
//! database driver is built in.
//!
//! Backups are gzipped SQL dumps in `backups/<database>/` inside
//! Stackyard's data folder.

pub mod csv;
mod html;
pub mod postgres;
pub mod safe;
mod xml;

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::shell::{Context, Launch, Tool};

/// Which MySQL-type server to start for work that needs a database: `None`
/// when one is already up (running, or asleep and woken by the first
/// connection), otherwise the first of MySQL and MariaDB that is installed
/// and whose module is on. `up` tells whether a service is up, `installed`
/// whether it is installed. Fails, saying what to do, when neither can be
/// started.
pub fn server_to_start(
    up: impl Fn(&str) -> bool,
    installed: impl Fn(&str) -> bool,
    module_on: impl Fn(&str) -> bool,
) -> std::result::Result<Option<&'static str>, String> {
    const SERVERS: [&str; 2] = ["mysql", "mariadb"];
    if SERVERS.iter().any(|id| module_on(id) && up(id)) {
        return Ok(None);
    }
    if let Some(id) = SERVERS
        .into_iter()
        .find(|id| module_on(id) && installed(id))
    {
        return Ok(Some(id));
    }
    Err(match SERVERS.into_iter().find(|id| installed(id)) {
        Some(id) => format!(
            "{} is installed but its module is switched off; switch it on in Settings › Modules, or install the other one",
            if id == "mysql" { "MySQL" } else { "MariaDB" }
        ),
        None => "this needs MySQL or MariaDB; install one under Services first".into(),
    })
}
use crate::{Error, Result};

pub use xml::ResultSet;

/// Databases the server keeps for itself; never listed, dropped or replaced.
const SYSTEM: [&str; 4] = ["mysql", "information_schema", "performance_schema", "sys"];
/// Rows a query or a page of a table shows at most.
pub const MAX_ROWS: usize = 1000;
/// Output read from one query at most; the rest is cut off.
const MAX_OUTPUT: usize = 16 * 1024 * 1024;
/// How much [`Client::rows`] reads at most.
pub const MAX_ALL_OUTPUT: usize = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    /// `mysql`, `mariadb` or `postgres`.
    pub id: String,
    /// e.g. `MariaDB 11.8`.
    pub name: String,
    /// What the server says, e.g. `11.8.3-MariaDB`; `None` when it is not running.
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Database {
    pub name: String,
    pub tables: u64,
    /// Data and indexes, in bytes.
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table {
    pub name: String,
    /// The server's estimate for InnoDB tables.
    pub rows: u64,
    pub size: u64,
    /// `BASE TABLE` or `VIEW`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Backup {
    /// `postgres` for PostgreSQL backups, else `mysql` (MySQL or MariaDB).
    pub server: &'static str,
    pub database: String,
    /// The file name inside `backups/<database>/`.
    pub file: String,
    pub size: u64,
    /// Milliseconds since 1970.
    pub created: u64,
}

pub struct Client {
    home: PathBuf,
    mysql: Launch,
    server: String,
    pg: Option<postgres::Pg>,
}

/// The servers the screen can show: `mysql` when MySQL or MariaDB is
/// installed and switched on, `postgres` when PostgreSQL is.
pub fn servers(home: &Path) -> Vec<&'static str> {
    let Ok(settings) = crate::settings::Settings::load_from(&home.join("settings.toml")) else {
        return Vec::new();
    };
    let services = crate::services::ServiceManager::new(home);
    let usable = |id: &str| settings.module_enabled(id) && services.get(id).is_some();
    let mut found = Vec::new();
    if usable("mysql") || usable("mariadb") {
        found.push("mysql");
    }
    if usable("postgres") {
        found.push("postgres");
    }
    found
}

impl Client {
    /// The client for `server`: `postgres`, or MySQL and MariaDB for
    /// anything else (see [`Client::open`]).
    pub fn open_server(home: &Path, server: Option<&str>) -> Result<Self> {
        if server != Some("postgres") {
            return Self::open(home);
        }
        let pg = postgres::Pg::open(home)?;
        Ok(Self {
            home: home.to_owned(),
            mysql: Launch {
                program: PathBuf::new(),
                args: Vec::new(),
                path_first: PathBuf::new(),
                env: Vec::new(),
                summary: pg.summary().to_string(),
            },
            server: "postgres".into(),
            pg: Some(pg),
        })
    }

    /// The client for whichever of MySQL and MariaDB is installed and
    /// switched on (the running one when both are).
    pub fn open(home: &Path) -> Result<Self> {
        let context = Context::load(home)?;
        let mysql = context.launch(Tool::Mysql, home, Vec::new())?;
        // `MySQL 8.4` or `MariaDB 11.8`.
        let server = if mysql.summary.starts_with("MariaDB") {
            "mariadb"
        } else {
            "mysql"
        };
        Ok(Self {
            home: home.to_owned(),
            mysql,
            server: server.into(),
            pg: None,
        })
    }

    /// The client for one server, `mysql` or `mariadb`, even when the
    /// other is the one switched on: a site's database lives in one of
    /// them. Refuses when the other answers on the server's port, which
    /// happens on Windows where both keep 3306, so the tables shown are
    /// never another server's.
    pub fn open_service(home: &Path, id: &str) -> Result<Self> {
        let context = Context::load(home)?;
        let mysql = context.mysql_launch(id, Tool::Mysql, Vec::new())?;
        let def = crate::catalog::service(id).expect("checked by mysql_launch");
        let port = crate::services::port(home, def);
        if let Some(other) = crate::shell::mysql_flavor(port).filter(|found| *found != id) {
            let other = crate::catalog::service(other).map_or(other, |d| d.name);
            return Err(Error::Database(format!(
                "{other} is running on port {port}, but this database is in {}. Stop {other} and start {} on the Services screen",
                def.name, def.name
            )));
        }
        Ok(Self {
            home: home.to_owned(),
            mysql,
            server: id.to_string(),
            pg: None,
        })
    }

    /// `mysqldump` of the same server as `mysql`.
    fn dump_launch(&self) -> Result<Launch> {
        Context::load(&self.home)?.mysql_launch(&self.server, Tool::Mysqldump, Vec::new())
    }

    /// Whether `user` with `password` can log in on 127.0.0.1:`port`, as a
    /// site's wp-config.php would (MySQL and MariaDB only).
    pub fn can_log_in(
        &self,
        user: &str,
        password: &str,
        port: u16,
        database: Option<&str>,
    ) -> bool {
        if self.pg.is_some() {
            return false;
        }
        let mut command = client_command(&self.mysql);
        command.args([
            "--protocol=TCP".to_string(),
            "--host=127.0.0.1".to_string(),
            format!("--port={port}"),
            format!("--user={user}"),
            "--connect-timeout=5".to_string(),
        ]);
        if !password.is_empty() {
            command.arg(format!("--password={password}"));
        }
        if let Some(database) = database {
            command.arg(format!("--database={database}"));
        }
        command
            .args(["-e", "SELECT 1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// `mysql`, `mariadb` or `postgres`.
    pub fn id(&self) -> &str {
        &self.server
    }

    /// Which server this is, and its version if it is running.
    pub fn server(&self) -> Server {
        if let Some(pg) = &self.pg {
            return Server {
                id: self.server.clone(),
                name: pg.summary().to_string(),
                version: pg.version(),
            };
        }
        let version = self
            .query(None, "SELECT VERSION() AS v")
            .ok()
            .and_then(|sets| sets.into_iter().next())
            .and_then(|set| set.rows.into_iter().next())
            .and_then(|row| row.into_iter().next().flatten());
        Server {
            id: self.server.clone(),
            name: self.mysql.summary.clone(),
            version,
        }
    }

    pub fn databases(&self) -> Result<Vec<Database>> {
        if let Some(pg) = &self.pg {
            return pg.databases();
        }
        let sql = format!(
            "SELECT s.SCHEMA_NAME AS name, COUNT(t.TABLE_NAME) AS tables, \
             COALESCE(SUM(t.DATA_LENGTH + t.INDEX_LENGTH), 0) AS size \
             FROM information_schema.SCHEMATA s \
             LEFT JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = s.SCHEMA_NAME \
             WHERE s.SCHEMA_NAME NOT IN ({}) \
             GROUP BY s.SCHEMA_NAME ORDER BY s.SCHEMA_NAME",
            SYSTEM.map(literal).join(", ")
        );
        let set = self.single(None, &sql)?;
        Ok(set
            .rows
            .into_iter()
            .map(|row| Database {
                name: text(&row, 0),
                tables: number(&row, 1),
                size: number(&row, 2),
            })
            .collect())
    }

    pub fn create(&self, name: &str) -> Result<()> {
        if let Some(pg) = &self.pg {
            return pg.create(name);
        }
        check_name(name)?;
        self.query(
            None,
            &format!("CREATE DATABASE {} CHARACTER SET utf8mb4", ident(name)),
        )
        .map(|_| ())
    }

    /// A new database with a login of its own that may use only it, for an
    /// app's `.env` or `wp-config.php` (the user is named after it).
    pub fn create_with_login(&self, name: &str) -> Result<Login> {
        check_name(name)?;
        let mut bytes = [0u8; 12];
        getrandom::fill(&mut bytes).map_err(|e| Error::Database(format!("no randomness: {e}")))?;
        let password: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let user: String = name.chars().take(32).collect();
        if self.pg.is_some() {
            let id = postgres::ident(&user);
            self.query(
                None,
                &format!("CREATE ROLE {id} LOGIN PASSWORD '{password}'"),
            )?;
            self.query(
                None,
                &format!("CREATE DATABASE {} OWNER {id}", postgres::ident(name)),
            )?;
        } else {
            self.create(name)?;
            let mut sql = String::new();
            for host in ["localhost", "127.0.0.1"] {
                let account = format!("{}@{}", literal(&user), literal(host));
                sql.push_str(&format!(
                    "CREATE USER IF NOT EXISTS {account} IDENTIFIED BY '{password}';\n\
                     ALTER USER {account} IDENTIFIED BY '{password}';\n\
                     GRANT ALL PRIVILEGES ON {}.* TO {account};\n",
                    ident(name)
                ));
            }
            self.query(None, &sql)?;
        }
        Ok(Login {
            database: name.to_string(),
            user,
            password,
        })
    }

    /// Runs SQL from the Databases screen: with `changes` off, only
    /// statements that read; with it on, all statements or none (MySQL and
    /// MariaDB undo everything but table changes when one fails).
    pub fn run_screen_sql(
        &self,
        database: Option<&str>,
        sql: &str,
        changes: bool,
    ) -> Result<Vec<ResultSet>> {
        if !changes {
            crate::mcp::sql::only_reads(sql).map_err(Error::Database)?;
            let guard = if self.pg.is_some() {
                "SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY;"
            } else {
                "SET SESSION TRANSACTION READ ONLY;"
            };
            return self.query(database, &format!("{guard}\n{sql}"));
        }
        let body = sql.trim().trim_end_matches(';').trim_end();
        if body.is_empty() {
            return Ok(Vec::new());
        }
        let begin = if self.pg.is_some() {
            "BEGIN;"
        } else {
            "START TRANSACTION;"
        };
        self.query(database, &format!("{begin}\n{body};\nCOMMIT;"))
    }

    /// Drops a database and everything in it.
    pub fn drop(&self, name: &str) -> Result<()> {
        if let Some(pg) = &self.pg {
            return pg.drop(name);
        }
        check_user_database(name)?;
        self.query(None, &format!("DROP DATABASE {}", ident(name)))
            .map(|_| ())
    }

    /// Drops a site's database and the login made for it by
    /// `create_with_login` (named after it), unless that login may use
    /// other databases too. Answers whether the login was dropped.
    pub fn drop_with_login(&self, name: &str) -> Result<bool> {
        self.drop(name)?;
        let user: String = name.chars().take(32).collect();
        if user.eq_ignore_ascii_case("root") || user.eq_ignore_ascii_case("postgres") {
            return Ok(false);
        }
        if self.pg.is_some() {
            // Refused while the role still owns something else: it stays.
            return Ok(self
                .query(
                    None,
                    &format!("DROP ROLE IF EXISTS {}", postgres::ident(&user)),
                )
                .is_ok());
        }
        // DROP DATABASE leaves the grants on it, so they are left out here.
        let others = self.single(
            None,
            &format!(
                "SELECT COUNT(*) FROM mysql.db WHERE User = {} AND Db <> {}",
                literal(&user),
                literal(name)
            ),
        )?;
        if others.rows.first().is_none_or(|row| number(row, 0) > 0) {
            return Ok(false);
        }
        let accounts = ["localhost", "127.0.0.1"]
            .map(|host| format!("{}@{}", literal(&user), literal(host)))
            .join(", ");
        self.query(None, &format!("DROP USER IF EXISTS {accounts}"))?;
        Ok(true)
    }

    pub fn tables(&self, database: &str) -> Result<Vec<Table>> {
        if let Some(pg) = &self.pg {
            return pg.tables(database);
        }
        let sql = format!(
            "SELECT TABLE_NAME AS name, COALESCE(TABLE_ROWS, 0) AS `rows`, \
             COALESCE(DATA_LENGTH + INDEX_LENGTH, 0) AS size, TABLE_TYPE AS kind \
             FROM information_schema.TABLES WHERE TABLE_SCHEMA = {} ORDER BY TABLE_NAME",
            literal(database)
        );
        let set = self.single(None, &sql)?;
        Ok(set
            .rows
            .into_iter()
            .map(|row| Table {
                name: text(&row, 0),
                rows: number(&row, 1),
                size: number(&row, 2),
                kind: text(&row, 3),
            })
            .collect())
    }

    /// A page of a table's rows.
    pub fn browse(
        &self,
        database: &str,
        table: &str,
        offset: u64,
        limit: usize,
    ) -> Result<ResultSet> {
        if let Some(pg) = &self.pg {
            return pg.browse(database, table, offset, limit);
        }
        let limit = limit.clamp(1, MAX_ROWS);
        let mut set = self.single(
            Some(database),
            &format!("SELECT * FROM {} LIMIT {offset}, {limit}", ident(table)),
        )?;
        if set.columns.is_empty() {
            // No rows, so the output named no columns; ask for them.
            let columns = self.single(
                None,
                &format!(
                    "SELECT COLUMN_NAME FROM information_schema.COLUMNS \
                     WHERE TABLE_SCHEMA = {} AND TABLE_NAME = {} ORDER BY ORDINAL_POSITION",
                    literal(database),
                    literal(table)
                ),
            )?;
            set.columns = columns.rows.iter().map(|row| text(row, 0)).collect();
        }
        Ok(set)
    }

    /// Runs SQL as typed, in `database` when given. Each statement that
    /// returns rows gives one result, with at most [`MAX_ROWS`] rows.
    pub fn query(&self, database: Option<&str>, sql: &str) -> Result<Vec<ResultSet>> {
        if let Some(pg) = &self.pg {
            return pg.query(database, sql);
        }
        let mut args: Vec<OsString> = vec!["--xml".into()];
        if let Some(db) = database {
            args.push(format!("--database={db}").into());
        }
        let output = self.run(&self.mysql, args, sql.as_bytes())?;
        let mut sets = xml::parse(&output.stdout);
        for set in &mut sets {
            if set.rows.len() > MAX_ROWS {
                set.rows.truncate(MAX_ROWS);
                set.truncated = true;
            }
        }
        if output.cut_off {
            if let Some(last) = sets.last_mut() {
                last.truncated = true;
            }
        }
        Ok(sets)
    }

    /// Runs one statement and returns every row it gives, for work that
    /// must see all of them (MySQL and MariaDB only). Fails rather than
    /// cutting the rows off past [`MAX_ALL_OUTPUT`].
    pub fn rows(&self, database: &str, sql: &str) -> Result<ResultSet> {
        if self.pg.is_some() {
            return Err(Error::Database(
                "this works for MySQL and MariaDB only".into(),
            ));
        }
        let args: Vec<OsString> = vec!["--xml".into(), format!("--database={database}").into()];
        let output = self.run_limited(&self.mysql, args, sql.as_bytes(), MAX_ALL_OUTPUT)?;
        if output.cut_off {
            return Err(Error::Database(format!(
                "the answer was larger than {} MB",
                MAX_ALL_OUTPUT / 1024 / 1024
            )));
        }
        Ok(xml::parse(&output.stdout)
            .into_iter()
            .next()
            .unwrap_or_default())
    }

    /// Runs SQL statements that return no rows, e.g. a script of inserts,
    /// stopping at the first error (MySQL and MariaDB only).
    pub fn execute(&self, database: &str, sql: &str) -> Result<()> {
        if self.pg.is_some() {
            return Err(Error::Database(
                "this works for MySQL and MariaDB only".into(),
            ));
        }
        let args: Vec<OsString> = vec![format!("--database={database}").into()];
        self.run(&self.mysql, args, sql.as_bytes()).map(|_| ())
    }

    fn single(&self, database: Option<&str>, sql: &str) -> Result<ResultSet> {
        Ok(self
            .query(database, sql)?
            .into_iter()
            .next()
            .unwrap_or_default())
    }

    /// Dumps a database to a new gzipped file in its backups folder.
    pub fn backup(&self, database: &str) -> Result<Backup> {
        if let Some(pg) = &self.pg {
            return pg.backup(database);
        }
        check_user_database(database)?;
        let dump = self.dump_launch()?;
        let mut command = dump_command(&dump);
        command
            .args([
                "--single-transaction",
                "--routines",
                "--triggers",
                "--events",
                "--hex-blob",
            ])
            .arg(database);
        write_backup(
            &self.home,
            database,
            &format!("{database}-{}.sql.gz", stamp()),
            command,
            &dump.program,
            |errors| client_error(errors, &self.server),
        )
    }

    /// Loads a backup into `into` (its own database when `None`), creating
    /// that database if needed. Tables in the backup replace tables of the
    /// same name; others are left alone.
    pub fn restore(&self, database: &str, file: &str, into: Option<&str>) -> Result<()> {
        if let Some(pg) = &self.pg {
            return pg.restore(database, file, into);
        }
        let path = backup_path(&self.home, database, file)?;
        if postgres::is_backup(file) {
            return Err(Error::Database(format!(
                "{file} is a PostgreSQL backup; restore it there"
            )));
        }
        self.load(into.unwrap_or(database), &path)
    }

    /// Dumps a database to `dest`, gzipped when its name ends in `.gz`,
    /// plain SQL otherwise. `tables` limits it to those tables. The file
    /// appears only once the dump is complete.
    pub fn dump_to(&self, database: &str, tables: &[String], dest: &Path) -> Result<()> {
        self.dump_with(
            database,
            tables,
            dest,
            &[
                "--single-transaction",
                "--routines",
                "--triggers",
                "--hex-blob",
                "--skip-lock-tables",
            ],
        )
    }

    /// Dumps tables and rows only, one statement per line, without locks,
    /// triggers or comments: a file another server's PHP can load
    /// statement by statement.
    pub fn dump_portable(&self, database: &str, dest: &Path) -> Result<()> {
        self.dump_with(
            database,
            &[],
            dest,
            &[
                "--single-transaction",
                "--skip-triggers",
                "--hex-blob",
                "--skip-lock-tables",
                "--skip-add-locks",
                "--skip-comments",
                "--no-tablespaces",
                "--default-character-set=utf8mb4",
            ],
        )
    }

    fn dump_with(
        &self,
        database: &str,
        tables: &[String],
        dest: &Path,
        options: &[&str],
    ) -> Result<()> {
        if self.pg.is_some() {
            return Err(Error::Database(
                "dumping to a file works for MySQL and MariaDB only".into(),
            ));
        }
        check_user_database(database)?;
        let dump = self.dump_launch()?;
        let mut command = dump_command(&dump);
        command.args(options).arg(database).args(tables);
        let io = |path: &Path| {
            let path = path.to_owned();
            move |source| Error::Io { path, source }
        };
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        let partial = PathBuf::from(format!("{}.partial", dest.display()));
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(io(&dump.program))?;
        let mut stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let errors = std::thread::spawn(move || read_all(stderr));
        let gzip = dest.extension().is_some_and(|e| e == "gz");
        let written = (|| -> std::io::Result<()> {
            let out = File::create(&partial)?;
            if gzip {
                let mut gz = flate2::write::GzEncoder::new(out, flate2::Compression::default());
                std::io::copy(&mut stdout, &mut gz)?;
                gz.finish()?.sync_all()
            } else {
                let mut out = std::io::BufWriter::new(out);
                std::io::copy(&mut stdout, &mut out)?;
                out.into_inner()?.sync_all()
            }
        })();
        let status = child.wait().map_err(io(&dump.program))?;
        let errors = errors.join().unwrap_or_default();
        if let Err(source) = written {
            let _ = std::fs::remove_file(&partial);
            return Err(Error::Io {
                path: partial,
                source,
            });
        }
        if !status.success() {
            let _ = std::fs::remove_file(&partial);
            return Err(client_error(&errors, &self.server));
        }
        std::fs::rename(&partial, dest).map_err(io(dest))
    }

    /// Loads a `.sql` or gzipped `.sql.gz` file into `database`, creating
    /// it if needed. Tables in the file replace tables of the same name;
    /// others are left alone.
    pub fn load(&self, database: &str, file: &Path) -> Result<()> {
        self.load_with(database, file, &mut |_, _| true)
    }

    /// [`Client::load`], telling `on` how many bytes of the file are read
    /// and how big it is; returning `false` stops the load.
    pub fn load_with(
        &self,
        database: &str,
        file: &Path,
        on: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<()> {
        if self.pg.is_some() {
            return Err(Error::Database(
                "loading a SQL file works for MySQL and MariaDB only".into(),
            ));
        }
        check_user_database(database)?;
        check_name(database)?;
        self.query(
            None,
            &format!(
                "CREATE DATABASE IF NOT EXISTS {} CHARACTER SET utf8mb4",
                ident(database)
            ),
        )?;
        let path = file.to_owned();
        let source = File::open(&path).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        let total = source.metadata().map(|m| m.len()).unwrap_or(0);
        let mut source = BufReader::new(Counted {
            inner: source,
            at: 0,
            total,
            on,
        });
        let gzipped = {
            use std::io::BufRead;
            source
                .fill_buf()
                .map(|b| b.starts_with(&[0x1f, 0x8b]))
                .unwrap_or(false)
        };
        let sql: Box<dyn Read> = if gzipped {
            Box::new(flate2::read::GzDecoder::new(source))
        } else {
            Box::new(source)
        };
        // Client commands and admin-only lines are taken out on the way.
        let mut sql = safe::SafeSql::new(BufReader::with_capacity(256 * 1024, sql));
        let mut child = client_command(&self.mysql)
            .arg("--connect-timeout=5")
            .arg("--local-infile=0")
            .arg("--max-allowed-packet=1G")
            .arg(format!("--database={database}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| Error::Io {
                path: self.mysql.program.clone(),
                source,
            })?;
        let stderr = child.stderr.take().expect("piped");
        let errors = std::thread::spawn(move || read_all(stderr));
        let mut stdin = child.stdin.take().expect("piped");
        let fed = std::io::copy(&mut sql, &mut stdin);
        drop(stdin);
        let status = child.wait().map_err(|source| Error::Io {
            path: self.mysql.program.clone(),
            source,
        })?;
        let errors = errors.join().unwrap_or_default();
        if !status.success() {
            return Err(client_error(&errors, &self.server));
        }
        fed.map_err(|source| Error::Io { path, source })?;
        Ok(())
    }

    /// Runs a client program with `input` on stdin and reads its output,
    /// up to [`MAX_OUTPUT`].
    fn run(&self, launch: &Launch, args: Vec<OsString>, input: &[u8]) -> Result<Output> {
        self.run_limited(launch, args, input, MAX_OUTPUT)
    }

    fn run_limited(
        &self,
        launch: &Launch,
        args: Vec<OsString>,
        input: &[u8],
        limit: usize,
    ) -> Result<Output> {
        let mut child = client_command(launch)
            .arg("--connect-timeout=5")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| Error::Io {
                path: launch.program.clone(),
                source,
            })?;
        let stderr = child.stderr.take().expect("piped");
        let errors = std::thread::spawn(move || read_all(stderr));
        let mut stdin = child.stdin.take().expect("piped");
        let input = input.to_vec();
        let feeder = std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
        let mut stdout = child.stdout.take().expect("piped");
        let mut out = Vec::new();
        let mut buf = [0u8; 64 * 1024];
        let mut cut_off = false;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    if out.len() > limit {
                        cut_off = true;
                        let _ = child.kill();
                        break;
                    }
                }
            }
        }
        let status = child.wait().map_err(|source| Error::Io {
            path: launch.program.clone(),
            source,
        })?;
        let _ = feeder.join();
        let errors = errors.join().unwrap_or_default();
        if !status.success() && !cut_off {
            return Err(client_error(&errors, &self.server));
        }
        Ok(Output {
            stdout: out,
            cut_off,
        })
    }
}

struct Output {
    stdout: Vec<u8>,
    cut_off: bool,
}

/// Runs a dump program and gzips what it prints into `backups/<database>/<file>`,
/// which appears only once the dump is complete.
fn write_backup(
    home: &Path,
    database: &str,
    file: &str,
    mut command: Command,
    program: &Path,
    explain: impl FnOnce(&str) -> Error,
) -> Result<Backup> {
    let dir = backups_dir(home).join(database);
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Io { path, source }
    };
    std::fs::create_dir_all(&dir).map_err(io(&dir))?;
    let path = dir.join(file);
    let partial = dir.join(format!(".{file}.partial"));

    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io(program))?;
    let mut stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || read_all(stderr));
    let written = (|| -> std::io::Result<()> {
        let out = File::create(&partial)?;
        let mut gz = flate2::write::GzEncoder::new(out, flate2::Compression::default());
        std::io::copy(&mut stdout, &mut gz)?;
        gz.finish()?.sync_all()
    })();
    let status = child.wait().map_err(io(program))?;
    let errors = errors.join().unwrap_or_default();
    if let Err(source) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(Error::Io {
            path: partial,
            source,
        });
    }
    if !status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err(explain(&errors));
    }
    std::fs::rename(&partial, &path).map_err(io(&path))?;
    backup_info(database, &path).ok_or_else(|| Error::Database("the backup file vanished".into()))
}

/// The client with its connection settings: root with no password, this
/// installation's server only, and no option files from elsewhere.
fn client_command(launch: &Launch) -> Command {
    let mut command = Command::new(&launch.program);
    command
        .arg("--no-defaults")
        .args(["--user=root", "--default-character-set=utf8mb4"]);
    if let Some((_, port)) = launch.env.iter().find(|(k, _)| k == "MYSQL_TCP_PORT") {
        if cfg!(windows) {
            let mut arg = OsString::from("--port=");
            arg.push(port);
            command
                .args(["--protocol=TCP", "--host=127.0.0.1"])
                .arg(arg);
        }
    }
    command.envs(launch.env.iter().map(|(k, v)| (k, v)));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// `mysqldump` with the options every dump needs. MySQL's own asks the
/// server for column statistics, a table MariaDB and older servers don't
/// have; the dump never needs them.
fn dump_command(dump: &Launch) -> Command {
    let mut command = client_command(dump);
    if dump.summary.starts_with("MySQL") {
        command.arg("--column-statistics=0");
    }
    command
}

/// What the client said went wrong, in plain words where we know them.
/// Warnings it printed on the way are skipped.
fn client_error(stderr: &str, server: &str) -> Error {
    let name = if server == "mariadb" {
        "MariaDB"
    } else {
        "MySQL"
    };
    let warning = |l: &str| {
        let l = l
            .trim_start_matches("mysqldump: ")
            .trim_start_matches("mariadb-dump: ");
        l.starts_with("Warning") || l.starts_with("[Warning]")
    };
    let line = stderr
        .lines()
        .map(str::trim)
        .find(|l| {
            l.starts_with("ERROR")
                || l.contains("error:")
                || l.contains("Got error")
                || l.contains("Couldn't execute")
        })
        .or_else(|| {
            stderr
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !warning(l))
        })
        .or_else(|| stderr.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("the database client failed");
    // ERROR 2002 / 2003: nothing listening.
    if line.contains("2002") || line.contains("2003") || line.contains("Can't connect") {
        return Error::Database(format!(
            "{name} is not running. Start it on the Services screen or with `stackyard start {server}`."
        ));
    }
    // `ERROR 1049 (42000) at line 1: Unknown database 'x'` → `Unknown database 'x'`.
    let message = line
        .strip_prefix("ERROR")
        .and_then(|rest| rest.find(')').map(|i| &rest[i + 1..]))
        .and_then(|rest| rest.split_once(": ").map(|(_, message)| message))
        .unwrap_or(line);
    Error::Database(message.to_string())
}

fn read_all(mut from: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = from.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Every backup, newest first.
pub fn backups(home: &Path) -> Vec<Backup> {
    let mut all = Vec::new();
    let Ok(dirs) = std::fs::read_dir(backups_dir(home)) else {
        return all;
    };
    for dir in dirs.flatten() {
        let database = dir.file_name().to_string_lossy().into_owned();
        let Ok(files) = std::fs::read_dir(dir.path()) else {
            continue;
        };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.ends_with(".sql.gz") && !name.starts_with('.') {
                all.extend(backup_info(&database, &file.path()));
            }
        }
    }
    all.sort_by(|a, b| b.created.cmp(&a.created).then(a.file.cmp(&b.file)));
    all
}

pub fn remove_backup(home: &Path, database: &str, file: &str) -> Result<()> {
    let path = backup_path(home, database, file)?;
    std::fs::remove_file(&path).map_err(|source| Error::Io { path, source })
}

pub fn backups_dir(home: &Path) -> PathBuf {
    home.join("backups")
}

/// A backup's path, refusing anything that would leave its folder.
fn backup_path(home: &Path, database: &str, file: &str) -> Result<PathBuf> {
    let plain = |s: &str| {
        !s.is_empty() && !s.starts_with('.') && !s.contains(['/', '\\', ':']) && s != ".."
    };
    if !plain(database) || !plain(file) || !file.ends_with(".sql.gz") {
        return Err(Error::Database(format!(
            "there is no backup {database}/{file}"
        )));
    }
    let path = backups_dir(home).join(database).join(file);
    if !path.is_file() {
        return Err(Error::Database(format!(
            "there is no backup {database}/{file}"
        )));
    }
    Ok(path)
}

fn backup_info(database: &str, path: &Path) -> Option<Backup> {
    let meta = std::fs::metadata(path).ok()?;
    let created = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    let file = path.file_name()?.to_string_lossy().into_owned();
    Some(Backup {
        server: if postgres::is_backup(&file) {
            "postgres"
        } else {
            "mysql"
        },
        database: database.to_string(),
        file,
        size: meta.len(),
        created,
    })
}

/// `20261014-235959` in local time, for backup file names: sortable and unique enough.
pub(crate) fn stamp() -> String {
    let at = crate::scheduler::clock::now();
    let m = crate::scheduler::clock::local(at);
    format!(
        "{}{:02}{:02}-{:02}{:02}{:02}",
        m.year,
        m.month,
        m.day,
        m.hour,
        m.minute,
        at.rem_euclid(60)
    )
}

/// A database's own login; see [`Client::create_with_login`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Login {
    pub database: String,
    pub user: String,
    pub password: String,
}

/// Names for new databases: letters, digits, `_` and `-`, up to 64.
pub fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !ok {
        return Err(Error::Database(
            "use letters, digits, _ and - for database names (up to 64)".into(),
        ));
    }
    Ok(())
}

fn check_user_database(name: &str) -> Result<()> {
    if SYSTEM.iter().any(|s| s.eq_ignore_ascii_case(name)) {
        return Err(Error::Database(format!(
            "{name} belongs to the database server itself"
        )));
    }
    if name.is_empty() {
        return Err(Error::Database("choose a database".into()));
    }
    Ok(())
}

/// A name quoted for SQL: `my``table`.
pub fn ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// A string quoted for SQL in the servers' default mode, where a
/// backslash escapes.
pub fn literal(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            '\0' => out.push_str("\\0"),
            // Kept on one line, so a dump can be split at line ends.
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\x1a' => out.push_str("\\Z"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn text(row: &[Option<String>], i: usize) -> String {
    row.get(i).cloned().flatten().unwrap_or_default()
}

fn number(row: &[Option<String>], i: usize) -> u64 {
    row.get(i)
        .and_then(|v| v.as_deref())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod tests;

/// A file that says how far into it reading has got; returning `false`
/// from `on` ends the reading with an error.
struct Counted<'a> {
    inner: File,
    at: u64,
    total: u64,
    on: &'a mut dyn FnMut(u64, u64) -> bool,
}

impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.at += n as u64;
        if !(self.on)(self.at.min(self.total), self.total) {
            return Err(std::io::Error::other("stopped"));
        }
        Ok(n)
    }
}
