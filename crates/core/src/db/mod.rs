use anyhow::{Context, Result};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

pub mod chain;
pub mod ingest;
pub mod read;

pub use chain::{ChainInstance, InstanceSpec};

pub async fn connect(database_url: &str) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .min_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect(database_url)
        .await
        .with_context(|| format!("connecting to PostgreSQL at {database_url}"))?;
    Ok(pool)
}

/// Wait for PostgreSQL with bounded retries so the container can start after the
/// database without relying on healthcheck ordering alone.
pub async fn connect_with_retry(database_url: &str, attempts: u32) -> Result<PgPool> {
    let mut last: Option<anyhow::Error> = None;
    for attempt in 1..=attempts {
        match connect(database_url).await {
            Ok(pool) => return Ok(pool),
            Err(e) => {
                tracing::warn!(attempt, error = %e, "PostgreSQL not ready yet");
                last = Some(e);
                tokio::time::sleep(std::time::Duration::from_millis(
                    500 * u64::from(attempt).min(10),
                ))
                .await;
            }
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("could not connect to PostgreSQL")))
}

/// Run the embedded migrations. `migrate` is a dedicated service, but the
/// backend also verifies the schema before serving.
///
/// lz4 TOAST compression is a database-level setting and cannot be changed
/// inside a migration transaction, so it is persisted here for every future
/// session; the migration run itself happens on one dedicated connection
/// carrying the same setting, so the one-time rebuild in 0003 also writes
/// lz4-compressed rows.
pub async fn migrate(pool: &PgPool) -> Result<()> {
    let db_name: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await
        .context("reading the database name")?;
    let quoted = db_name.replace('"', "\"\"");
    sqlx::query(&format!("ALTER DATABASE \"{quoted}\" SET default_toast_compression = lz4"))
        .execute(pool)
        .await
        .context("setting default_toast_compression = lz4")?;
    let mut conn = pool.acquire().await.context("acquiring a migration connection")?;
    sqlx::query("SET default_toast_compression = lz4")
        .execute(&mut *conn)
        .await?;
    sqlx::migrate!("../../migrations")
        .run(&mut *conn)
        .await
        .context("running migrations")?;
    Ok(())
}

pub async fn schema_version(pool: &PgPool) -> Result<i64> {
    let row = sqlx::query("SELECT COALESCE(MAX(version), 0) AS v FROM _sqlx_migrations WHERE success")
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.get::<i64, _>("v")).unwrap_or(0))
}


#[cfg(test)]
mod embedded_tests {
    #[test]
    fn migrations_are_embedded() {
        let migrator = sqlx::migrate!("../../migrations");
        assert!(
            !migrator.migrations.is_empty(),
            "no migrations were embedded at compile time"
        );
    }
}
