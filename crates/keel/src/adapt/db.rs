use crate::adapt::{Error, Store};
use crate::ddl::Grain;
use crate::wire::{Scalar, Wire};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteRow, SqliteTransactionManager};
use sqlx::{AssertSqlSafe, ConnectOptions, Row as _, TypeInfo as _, ValueRef as _};
use sqlx_core::transaction::TransactionManager;

pub struct Sqlite {
    conn: SqliteConnection,
}

impl Sqlite {
    pub async fn memory() -> Result<Self, Error> {
        Self::join(SqliteConnectOptions::new().in_memory(true)).await
    }

    pub async fn file(path: impl AsRef<std::path::Path>) -> Result<Self, Error> {
        Self::join(
            SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(true),
        )
        .await
    }

    async fn join(opts: SqliteConnectOptions) -> Result<Self, Error> {
        let conn = opts.connect().await.map_err(gone)?;
        Ok(Self { conn })
    }
}

impl Wire for Sqlite {
    fn grain(&self) -> Grain {
        Grain::Lite
    }

    async fn run(&mut self, text: &str, args: &[Scalar]) -> Result<u64, Error> {
        let done = load(text, args)
            .execute(&mut self.conn)
            .await
            .map_err(sql)?;
        Ok(done.rows_affected())
    }

    async fn plant(&mut self, text: &str, args: &[Scalar]) -> Result<i64, Error> {
        let done = load(text, args)
            .execute(&mut self.conn)
            .await
            .map_err(sql)?;
        Ok(done.last_insert_rowid())
    }

    async fn rows(&mut self, text: &str, args: &[Scalar]) -> Result<Vec<Vec<Scalar>>, Error> {
        let rows = load(text, args)
            .fetch_all(&mut self.conn)
            .await
            .map_err(sql)?;
        let mut out = Vec::new();
        for row in &rows {
            out.push(line(row)?);
        }
        Ok(out)
    }

    async fn script(&mut self, text: &str) -> Result<(), Error> {
        match text {
            "BEGIN" => {
                SqliteTransactionManager::begin(
                    &mut self.conn,
                    Some(sqlx::SqlStr::from_static("BEGIN IMMEDIATE")),
                )
                .await
            }
            "COMMIT" => SqliteTransactionManager::commit(&mut self.conn).await,
            "ROLLBACK" => SqliteTransactionManager::rollback(&mut self.conn).await,
            _ => sqlx::raw_sql(AssertSqlSafe(text.to_string()))
                .execute(&mut self.conn)
                .await
                .map(|_| ()),
        }
        .map_err(sql)
    }

    async fn epoch(&mut self) -> Result<Option<String>, Error> {
        let rows = self.rows("PRAGMA data_version", &[]).await?;
        Ok(rows.first().and_then(|row| row.first()).map(Scalar::text))
    }
}

fn load(
    text: &str,
    args: &[Scalar],
) -> sqlx::query::Query<'static, sqlx::Sqlite, sqlx::sqlite::SqliteArguments> {
    let mut query = sqlx::query::<sqlx::Sqlite>(AssertSqlSafe(text.to_string()));
    for arg in args {
        query = match arg {
            Scalar::Null => query.bind(None::<i64>),
            Scalar::Int(value) => query.bind(*value),
            Scalar::Text(value) => query.bind(value.clone()),
        };
    }
    query
}

fn line(row: &SqliteRow) -> Result<Vec<Scalar>, Error> {
    let mut out = Vec::with_capacity(row.len());
    for at in 0..row.len() {
        out.push(lift(row, at)?);
    }
    Ok(out)
}

fn lift(row: &SqliteRow, at: usize) -> Result<Scalar, Error> {
    let cell = row.try_get_raw(at).map_err(sql)?;
    if cell.is_null() {
        return Ok(Scalar::Null);
    }
    match cell.type_info().name() {
        "INTEGER" | "BOOLEAN" => row.try_get::<i64, _>(at).map(Scalar::Int).map_err(sql),
        "TEXT" => row.try_get::<String, _>(at).map(Scalar::Text).map_err(sql),
        _ => Err(Error::Store(Store::Fault("unsupported column type".into()))),
    }
}

fn gone(err: sqlx::Error) -> Error {
    Error::Store(Store::Down(err.to_string()))
}

fn sql(err: sqlx::Error) -> Error {
    let text = err.to_string();
    Error::Store(match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            let cols = db.message().rsplit(": ").next().unwrap_or_default();
            let last = cols.rsplit(", ").next().unwrap_or_default();
            Store::Taken(last.rsplit('.').next().unwrap_or_default().to_string())
        }
        sqlx::Error::Database(db) => match db.code().and_then(|code| code.parse::<i64>().ok()) {
            Some(code) if matches!(code & 0xff, BUSY | LOCKED | IOERR | CANTOPEN) => {
                Store::Down(text)
            }
            _ => Store::Fault(text),
        },
        sqlx::Error::Io(_) | sqlx::Error::WorkerCrashed | sqlx::Error::PoolClosed => {
            Store::Down(text)
        }
        _ => Store::Fault(text),
    })
}

const BUSY: i64 = 5;
const LOCKED: i64 = 6;
const IOERR: i64 = 10;
const CANTOPEN: i64 = 14;

#[cfg(test)]
mod tests;
