use std::borrow::Cow;

use anyhow::{Context, Result};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

pub mod chain;
pub mod cleanup;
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

/// The embedded migrations, with one shipped defect substituted on execution.
///
/// Migration 0003 was shipped with `setval(seq, 0, …)` for an empty `logs`
/// table. The identity sequence's minimum is 1, so a fresh database cannot
/// apply it (a fresh install of the shipped file fails at that statement).
/// The file and its recorded checksum must stay as shipped: existing
/// deployments recorded that SHA-384, and SQLx validates it against the
/// embedded file on every start. Only the SQL executed for version 3 is
/// replaced here, so a fresh database runs the fixed statement and still
/// records the shipped checksum, and an existing one keeps validating. The
/// shipped file must stay byte-for-byte unchanged: editing it would change the
/// embedded checksum and make every existing deployment fail validation.
fn migrator() -> sqlx::migrate::Migrator {
    // On an empty table `setval(…, 1, false)` restarts the sequence at 1;
    // with rows, `setval(…, MAX(id), true)` continues above them.
    const EMPTY_LOGS_SETVAL: &str = "(SELECT COALESCE(MAX(id), 0) + 1 FROM logs) - 1,";
    const FIXED_LOGS_SETVAL: &str = "GREATEST((SELECT COALESCE(MAX(id), 0) FROM logs), 1),";

    let mut migrator = sqlx::migrate!("../../migrations");
    for migration in migrator.migrations.to_mut() {
        if migration.version == 3 {
            let sql = migration.sql.replace(EMPTY_LOGS_SETVAL, FIXED_LOGS_SETVAL);
            if sql != *migration.sql {
                migration.sql = Cow::Owned(sql);
            }
        }
    }
    migrator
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
    migrator()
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

    #[test]
    fn migration_0003_keeps_the_shipped_checksum() {
        // SQLx validates `_sqlx_migrations.checksum` against the checksum the
        // macro computed from the file at compile time, not against the SQL it
        // executes. Substituting only `migration.sql` therefore keeps every
        // database that recorded the shipped SHA-384 valid.
        const SHIPPED_SHA384: &str =
            "86fb21731abe85cc8761d68fcb4c7733c944ed20642c7aed05d6024be7d4ff47a5dc48ffbb53e28fdf87fc038299bacf";
        let migrator = super::migrator();
        let migration = migrator
            .iter()
            .find(|m| m.version == 3)
            .expect("migration 3 is embedded");
        assert_eq!(
            crate::util::hex::encode(&migration.checksum),
            SHIPPED_SHA384,
            "migration 0003 must keep the checksum recorded by existing deployments"
        );
    }

    #[test]
    fn migration_0003_executes_the_fixed_setval() {
        let migrator = super::migrator();
        let migration = migrator
            .iter()
            .find(|m| m.version == 3)
            .expect("migration 3 is embedded");
        assert!(
            migration
                .sql
                .contains("GREATEST((SELECT COALESCE(MAX(id), 0) FROM logs), 1)"),
            "migration 0003 must run a setval that is valid on an empty logs table"
        );
        assert!(
            !migration
                .sql
                .contains("(SELECT COALESCE(MAX(id), 0) + 1 FROM logs) - 1"),
            "the shipped setval that fails on an empty logs table must be substituted"
        );
    }
}
