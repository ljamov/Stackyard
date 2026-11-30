//! CSV export and import for the Databases screen (MySQL and MariaDB):
//! a table or a query result to a `.csv` file, and a `.csv` file into a
//! table, made with text columns from its header when it doesn't exist.

use std::path::Path;

use super::{ident, literal, Client, ResultSet};
use crate::{Error, Result};

/// Rows sent to the server in one INSERT.
const BATCH: usize = 500;

/// A result as CSV: a header line, then one line per row; NULL is empty.
pub fn to_csv(set: &ResultSet) -> String {
    let mut out = String::new();
    let line =
        |cells: Vec<&str>| cells.into_iter().map(cell).collect::<Vec<_>>().join(",") + "\r\n";
    out.push_str(&line(set.columns.iter().map(String::as_str).collect()));
    for row in &set.rows {
        out.push_str(&line(
            row.iter().map(|c| c.as_deref().unwrap_or("")).collect(),
        ));
    }
    out
}

fn cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// Splits CSV text into rows of cells (quotes, doubled quotes, line breaks
/// inside quotes); a comma or a semicolon separates, whichever the header uses.
pub fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() > first.matches(',').count() {
        ';'
    } else {
        ','
    };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].is_empty()));
    rows
}

/// Writes a whole table to `dest` as CSV.
pub fn export_table(client: &Client, database: &str, table: &str, dest: &Path) -> Result<usize> {
    let set = client.rows(database, &format!("SELECT * FROM {}", ident(table)))?;
    std::fs::write(dest, to_csv(&set)).map_err(|source| Error::Io {
        path: dest.to_owned(),
        source,
    })?;
    Ok(set.rows.len())
}

/// Adds the rows of a CSV file to `table`, creating it (text columns named
/// by the header) when it doesn't exist. All rows go in, or none.
pub fn import(client: &Client, database: &str, table: &str, file: &Path) -> Result<usize> {
    let text = std::fs::read_to_string(file).map_err(|source| Error::Io {
        path: file.to_owned(),
        source,
    })?;
    let mut rows = parse(&text).into_iter();
    let header = rows
        .next()
        .ok_or_else(|| Error::Database("the CSV file is empty".into()))?;
    if header.iter().any(|h| h.trim().is_empty()) {
        return Err(Error::Database(
            "every column in the CSV's first line needs a name".into(),
        ));
    }
    let columns: Vec<String> = header.iter().map(|h| ident(h.trim())).collect();
    let mut sql = format!(
        "CREATE TABLE IF NOT EXISTS {} ({}) CHARACTER SET utf8mb4;\nSTART TRANSACTION;\n",
        ident(table),
        columns
            .iter()
            .map(|c| format!("{c} TEXT"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let rows: Vec<Vec<String>> = rows.collect();
    for (n, row) in rows.iter().enumerate() {
        if row.len() != header.len() {
            return Err(Error::Database(format!(
                "line {} has {} values, the header has {}",
                n + 2,
                row.len(),
                header.len()
            )));
        }
    }
    for batch in rows.chunks(BATCH) {
        let values: Vec<String> = batch
            .iter()
            .map(|row| {
                format!(
                    "({})",
                    row.iter()
                        .map(|v| literal(v))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
            .collect();
        sql.push_str(&format!(
            "INSERT INTO {} ({}) VALUES {};\n",
            ident(table),
            columns.join(", "),
            values.join(",\n")
        ));
    }
    sql.push_str("COMMIT;\n");
    client.execute(database, &sql)?;
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_quotes_commas_and_line_breaks() {
        let set = ResultSet {
            columns: vec!["id".into(), "note".into()],
            rows: vec![
                vec![Some("1".into()), Some("plain".into())],
                vec![Some("2".into()), Some("a, \"quoted\"\nline".into())],
                vec![Some("3".into()), None],
            ],
            truncated: false,
        };
        let text = to_csv(&set);
        let back = parse(&text);
        assert_eq!(back[0], vec!["id", "note"]);
        assert_eq!(back[2], vec!["2", "a, \"quoted\"\nline"]);
        assert_eq!(back[3], vec!["3", ""]);
        assert_eq!(back.len(), 4);
    }

    #[test]
    fn reads_semicolon_files() {
        let rows = parse("\u{feff}name;price\r\nTea;2,50\r\n");
        assert_eq!(rows, vec![vec!["name", "price"], vec!["Tea", "2,50"]]);
    }
}
