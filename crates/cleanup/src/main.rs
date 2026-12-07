// Orphan retention job (roadmap #11).
//
// The policy, in one sentence: orphaned blocks older than
// ORPHAN_RETENTION_HOURS are deleted — their rows and every derived row that
// belongs to them — while everything younger, and every orphan whose age
// cannot be proven, is kept.
//
// The job is a dry run unless `--apply` is passed: it prints exactly what it
// would delete and deletes nothing. That is the contract the roadmap asks
// for — an operator sees the report before the rows go. There is no archive
// table: `--apply` is a hard delete.

use anyhow::{Context, Result};
use explorer_core::db::{self, chain, cleanup};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")),
        )
        .init();

    let apply = std::env::args().any(|a| a == "--apply");
    let retention_hours: i64 = match std::env::var("ORPHAN_RETENTION_HOURS") {
        Ok(v) => {
            let hours: i64 = v.parse().with_context(|| {
                format!("ORPHAN_RETENTION_HOURS must be a whole number of hours, got {v:?}")
            })?;
            // `now() - (negative * interval '1 hour')` is in the future, so a
            // negative window would make every orphan eligible at once. That is
            // not a retention policy; refuse it instead of deleting history.
            anyhow::ensure!(
                hours >= 0,
                "ORPHAN_RETENTION_HOURS must not be negative, got {hours}"
            );
            hours
        }
        Err(_) => 72,
    };

    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://explorer:explorer@postgres:5432/explorer".to_string());
    let pool = db::connect(&database_url).await?;

    let instance = chain::active_instance(&pool)
        .await?
        .context("no chain instance registered; is the indexer running?")?;

    let report = cleanup::cleanup_orphans(&pool, instance.id, retention_hours, apply).await?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).context("report is not serialisable")?
    );
    if apply {
        eprintln!(
            "deleted {} orphaned blocks (retention {retention_hours}h); this is a hard delete, \
             there is no archive",
            report.blocks
        );
    } else {
        eprintln!("dry run: nothing was deleted; re-run with --apply to delete the rows above");
    }
    Ok(())
}
