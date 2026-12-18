use rusqlite::{Connection, OptionalExtension};
use watchit_core::{AppError, AppResult};

use super::Settings;

pub fn create_table(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS torrent_settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            value TEXT NOT NULL
        )",
    )?;
    Ok(())
}

pub fn load(conn: &Connection, default_dir: std::path::PathBuf) -> AppResult<Settings> {
    let value: Option<String> = conn
        .query_row("SELECT value FROM torrent_settings WHERE id = 1", [], |row| row.get(0))
        .optional()?;
    let Some(raw) = value else {
        return Ok(Settings::defaults(default_dir));
    };
    let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&raw).map_err(AppError::internal)?;
    if fields.contains_key("download_dir") {
        return serde_json::from_value(fields.into()).map_err(AppError::internal);
    }
    let repaired = Settings::from_backup(default_dir, fields)?.validated()?;
    save(conn, &repaired)?;
    Ok(repaired)
}

pub fn save(conn: &Connection, settings: &Settings) -> AppResult<()> {
    let value = serde_json::to_string(settings).map_err(AppError::internal)?;
    conn.execute(
        "INSERT INTO torrent_settings (id, value) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET value = excluded.value",
        [value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pathless_import_uses_the_installation_folder_on_every_restart() {
        let conn = Connection::open_in_memory().unwrap();
        create_table(&conn).unwrap();
        let folder = std::env::temp_dir();
        conn.execute("INSERT INTO torrent_settings (id, value) VALUES (1, ?1)", [r#"{"max_active":7}"#]).unwrap();
        let recovered = load(&conn, folder.clone()).unwrap();
        assert_eq!(recovered.download_dir, folder);
        let reopened = load(&conn, folder.join("other")).unwrap();
        assert_eq!(reopened.download_dir, folder);
        assert_eq!(reopened.max_active, 7);
    }
}
