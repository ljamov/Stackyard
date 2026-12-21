//! Databases screen extras: a database with its own login, CSV export and
//! import, and a nightly backup task.

use serde::Serialize;
use stackyard_core::databases::{csv, Client as DbClient, Login, ResultSet};
use stackyard_core::scheduler::{self, TaskInput};
use stackyard_core::settings::Settings;
use stackyard_core::{catalog, paths, services};

use crate::{err, CmdResult};

async fn with_db<T: Send + 'static>(
    server: Option<String>,
    work: impl FnOnce(&DbClient) -> stackyard_core::Result<T> + Send + 'static,
) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        Settings::load()?.require_module("databases")?;
        work(&DbClient::open_server(&paths::home(), server.as_deref())?)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

#[derive(Serialize)]
pub struct NewLogin {
    #[serde(flatten)]
    login: Login,
    host: &'static str,
    port: u16,
    /// `mysql` or `postgres`.
    kind: &'static str,
}

#[tauri::command]
pub async fn db_create_with_login(name: String, server: Option<String>) -> CmdResult<NewLogin> {
    with_db(server, move |c| {
        let login = c.create_with_login(&name)?;
        let id = c.id().to_string();
        let port = catalog::service(&id)
            .map(|def| services::port(&paths::home(), def))
            .unwrap_or(3306);
        Ok(NewLogin {
            login,
            host: "127.0.0.1",
            port,
            kind: if id == "postgres" {
                "postgres"
            } else {
                "mysql"
            },
        })
    })
    .await
}

/// SQL from the query box: reads only unless `changes` is on, and then all
/// statements go in or none.
#[tauri::command]
pub async fn db_run(
    database: Option<String>,
    sql: String,
    changes: bool,
    server: Option<String>,
) -> CmdResult<Vec<ResultSet>> {
    with_db(server, move |c| {
        c.run_screen_sql(database.as_deref(), &sql, changes)
    })
    .await
}

#[tauri::command]
pub async fn db_export_csv(
    database: String,
    table: String,
    dest: String,
    server: Option<String>,
) -> CmdResult<usize> {
    with_db(server, move |c| {
        csv::export_table(c, &database, &table, std::path::Path::new(&dest))
    })
    .await
}

#[tauri::command]
pub async fn db_import_csv(
    database: String,
    table: String,
    file: String,
    server: Option<String>,
) -> CmdResult<usize> {
    with_db(server, move |c| {
        csv::import(c, &database, &table, std::path::Path::new(&file))
    })
    .await
}

/// A scheduled task that backs the database up every night at 3:00 and
/// keeps the newest 14 backups.
#[tauri::command(async)]
pub fn db_schedule_backup(database: String, server: Option<String>) -> CmdResult<String> {
    stackyard_core::databases::check_name(&database).map_err(err)?;
    let home = paths::home();
    let postgres = server.as_deref() == Some("postgres");
    let command = format!(
        "stackyard db{} backup {database} --keep 14",
        if postgres { " --postgres" } else { "" }
    );
    let name = format!("Back up {database} every night");
    if scheduler::list(&home)
        .map_err(err)?
        .iter()
        .any(|t| t.command == command)
    {
        return Ok(name);
    }
    scheduler::add(
        &home,
        TaskInput {
            name: name.clone(),
            command,
            folder: home.clone(),
            schedule: "0 3 * * *".into(),
            enabled: true,
        },
    )
    .map_err(err)?;
    Ok(name)
}
