use std::time::Duration;

use anyhow::Result;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::{interval, MissedTickBehavior};

/// Each send advances the watch version. A burst of completions costs one
/// refresh, and an idle network makes no additional coverage queries.
pub async fn run(
    pool: PgPool,
    instance_id: i64,
    poll: Duration,
    mut changes: watch::Receiver<()>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let mut refresh = interval(Duration::from_millis(500));
    let mut daily = interval(poll.max(Duration::from_secs(5)) * 6);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Skip);
    daily.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut retry = false;
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = refresh.tick() => {
                if retry || changes.has_changed().unwrap_or(false) {
                    // Consume only changes preceding this snapshot. A concurrent
                    // commit during the refresh stays dirty for the next tick.
                    changes.borrow_and_update();
                    retry = match refresh_coverage(&pool, instance_id).await {
                        Ok(()) => false,
                        Err(e) => {
                            tracing::warn!(error = %e, "coverage update failed, will retry");
                            true
                        }
                    };
                }
            }
            _ = daily.tick() => {
                if let Err(e) = recompute_daily(&pool, instance_id).await {
                    tracing::warn!(error = %e, "daily aggregate recompute failed");
                }
            }
        }
    }
    Ok(())
}

/// One snapshot for all queue frontiers and counts. Never overwrite an
/// explicit unsupported capability recorded at startup.
pub async fn refresh_coverage(pool: &PgPool, instance_id: i64) -> Result<()> {
    sqlx::query(
        "WITH tip AS (
            SELECT COALESCE(MAX(block_number),0) AS height FROM indexer_checkpoints
            WHERE instance_id=$1 AND name='head'
         ), outstanding AS (
            SELECT kind, MIN(block_number)-1 AS frontier,
                   count(*) FILTER (WHERE status IN ('pending','running')) AS pending,
                   count(*) FILTER (WHERE status='failed') AS failed
            FROM index_jobs WHERE instance_id=$1 AND status <> 'done'
            GROUP BY kind
         )
         INSERT INTO enrichment_coverage
             (instance_id, kind, as_of_block, complete_through, pending, failed, supported)
         SELECT $1, k.kind, tip.height, LEAST(tip.height,o.frontier),
                COALESCE(o.pending,0), COALESCE(o.failed,0), 'supported'
         FROM (VALUES ('trace'), ('token'), ('metadata')) AS k(kind)
         CROSS JOIN tip LEFT JOIN outstanding o ON o.kind=k.kind
         ON CONFLICT (instance_id, kind) DO UPDATE SET
             as_of_block=EXCLUDED.as_of_block, complete_through=EXCLUDED.complete_through,
             pending=EXCLUDED.pending, failed=EXCLUDED.failed, updated_at=now()",
    )
    .bind(instance_id)
    .execute(pool)
    .await?;

    sqlx::query(
        "INSERT INTO aggregate_stats
            (instance_id, bucket, total_blocks, total_transactions, total_transfers,
             total_contracts, total_addresses, total_tokens, is_estimate)
         SELECT $1, 'network',
            (SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical),
            (SELECT count(*) FROM transactions WHERE instance_id=$1 AND canonical),
            (SELECT count(*) FROM token_transfers WHERE instance_id=$1 AND canonical),
            (SELECT count(*) FROM contracts WHERE instance_id=$1 AND creation_block IS NOT NULL),
            (SELECT count(*) FROM addresses WHERE instance_id=$1),
            (SELECT count(*) FROM token_contracts WHERE instance_id=$1), true
         ON CONFLICT (instance_id, bucket) DO UPDATE SET
             total_blocks=EXCLUDED.total_blocks, total_transactions=EXCLUDED.total_transactions,
             total_transfers=EXCLUDED.total_transfers, total_contracts=EXCLUDED.total_contracts,
             total_addresses=EXCLUDED.total_addresses, total_tokens=EXCLUDED.total_tokens,
             is_estimate=true, updated_at=now()",
    )
    .bind(instance_id)
    .execute(pool)
    .await?;
    Ok(())
}

async fn recompute_daily(pool: &PgPool, instance_id: i64) -> Result<()> {
    // Use UTC on every host. Prune days that disappeared after a reorg
    // and leave unchanged aggregates untouched.
    sqlx::query(
        "WITH days AS (
            SELECT (to_timestamp(timestamp) AT TIME ZONE 'UTC')::date AS day,
                   count(*) AS blocks, COALESCE(sum(tx_count),0) AS txs,
                   COALESCE(sum(gas_used),0) AS gas
            FROM blocks WHERE instance_id=$1 AND canonical GROUP BY 1
         ), stale AS (
            DELETE FROM daily_stats d WHERE instance_id=$1
              AND NOT EXISTS (SELECT 1 FROM days WHERE day=d.day)
         )
         INSERT INTO daily_stats AS d (instance_id, day, blocks, transactions, gas_used)
         SELECT $1, day, blocks, txs, gas FROM days
         ON CONFLICT (instance_id, day) DO UPDATE SET
             blocks=EXCLUDED.blocks, transactions=EXCLUDED.transactions, gas_used=EXCLUDED.gas_used
         WHERE (d.blocks,d.transactions,d.gas_used) IS DISTINCT FROM
               (EXCLUDED.blocks,EXCLUDED.transactions,EXCLUDED.gas_used)",
    )
    .bind(instance_id)
    .execute(pool)
    .await?;
    Ok(())
}
