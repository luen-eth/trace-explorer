use std::time::Duration;

use anyhow::Result;
use sqlx::{PgPool, Row};
use tokio::sync::watch;

/// Recompute daily aggregates from canonical rows. Values are derived from
/// indexed data only; nothing is sampled from a price source.
pub async fn run(
    pool: PgPool,
    instance_id: i64,
    poll: Duration,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    loop {
        if *shutdown.borrow() {
            break;
        }
        if let Err(e) = recompute(&pool, instance_id).await {
            tracing::warn!(error = %e, "aggregate recompute failed");
        }
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = tokio::time::sleep(poll.max(Duration::from_secs(5)) * 6) => {}
        }
    }
    Ok(())
}

async fn recompute(pool: &PgPool, instance_id: i64) -> Result<()> {
    let rows = sqlx::query(
        "SELECT to_timestamp(timestamp)::date AS day,
                count(*) AS blocks,
                COALESCE(SUM(tx_count),0) AS txs,
                COALESCE(SUM(gas_used),0) AS gas_used
         FROM blocks WHERE instance_id=$1 AND canonical
         GROUP BY 1",
    )
    .bind(instance_id)
    .fetch_all(pool)
    .await?;
    for row in rows {
        let day: chrono::NaiveDate = row.get("day");
        let blocks: i64 = row.get("blocks");
        let txs: i64 = row.get("txs");
        let gas_used: bigdecimal::BigDecimal = row.get("gas_used");
        sqlx::query(
            "INSERT INTO daily_stats (instance_id, day, blocks, transactions, gas_used)
             VALUES ($1,$2,$3,$4,$5)
             ON CONFLICT (instance_id, day) DO UPDATE SET
               blocks = EXCLUDED.blocks, transactions = EXCLUDED.transactions,
               gas_used = EXCLUDED.gas_used",
        )
        .bind(instance_id)
        .bind(day)
        .bind(blocks)
        .bind(txs)
        .bind(&gas_used)
        .execute(pool)
        .await?;
    }
    Ok(())
}
