use std::path::Path;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;

use crate::AppError;

#[derive(Clone)]
pub struct Db {
    pool: Pool<SqliteConnectionManager>,
}

impl Db {
    pub fn open(file: &Path) -> Result<Self, AppError> {
        Connection::open(file)?.execute_batch("PRAGMA journal_mode = WAL;")?;
        let manager = SqliteConnectionManager::file(file).with_init(|conn| {
            conn.execute_batch(
                "PRAGMA busy_timeout = 5000; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA temp_store = MEMORY; PRAGMA cache_size = -4000; PRAGMA analysis_limit = 400;",
            )
        });
        let pool = Pool::builder()
            .max_size(16)
            .min_idle(Some(2))
            .build(manager)
            .map_err(AppError::internal)?;
        Ok(Self { pool })
    }

    pub async fn run<T, F>(&self, work: F) -> Result<T, AppError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, AppError> + Send + 'static,
    {
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(AppError::internal)?;
            work(&mut conn)
        })
        .await
        .map_err(AppError::internal)?
    }

    pub fn run_blocking<T>(&self, work: impl FnOnce(&mut Connection) -> Result<T, AppError>) -> Result<T, AppError> {
        let mut conn = self.pool.get().map_err(AppError::internal)?;
        work(&mut conn)
    }

    pub fn optimize_connection(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch("PRAGMA optimize(0x10002);")?;
        Ok(())
    }

    pub async fn optimize(&self) -> Result<(), AppError> {
        self.run(|conn| Self::optimize_connection(conn)).await
    }

    pub async fn checkpoint(&self) -> Result<(), AppError> {
        self.run(|conn| {
            Self::optimize_connection(conn)?;
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
        .await
    }
}
