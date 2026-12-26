use std::path::Path;
use std::sync::Arc;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;
use tokio::sync::Semaphore;

use crate::AppError;

const DB_POOL_MAX_SIZE: u32 = 16;

#[derive(Clone)]
pub struct Db {
    pool: Pool<SqliteConnectionManager>,
    permits: Arc<Semaphore>,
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
            .max_size(DB_POOL_MAX_SIZE)
            .min_idle(Some(2))
            .build(manager)
            .map_err(AppError::internal)?;
        Ok(Self {
            pool,
            permits: Arc::new(Semaphore::new(DB_POOL_MAX_SIZE as usize)),
        })
    }

    pub async fn run<T, F>(&self, work: F) -> Result<T, AppError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, AppError> + Send + 'static,
    {
        let permit = self.permits.clone().acquire_owned().await.map_err(AppError::internal)?;
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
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
