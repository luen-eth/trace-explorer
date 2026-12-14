//! Shared job claiming and source validation for the enrichment workers.
use alloy_primitives::B256;
use anyhow::Result;
use sqlx::{postgres::PgRow, PgConnection, PgPool};

pub async fn claim(
    pool: &PgPool,
    instance_id: i64,
    worker: &str,
    kind: &str,
) -> Result<Option<PgRow>> {
    // One statement also covers the idle path, without a BEGIN/COMMIT round trip.
    Ok(sqlx::query(
        "UPDATE index_jobs j
         SET status='running', locked_by=$2, locked_at=now(), updated_at=now()
         WHERE j.id=(
             SELECT id FROM index_jobs
             WHERE instance_id=$1 AND kind=$3 AND status='pending' AND available_at <= now()
             ORDER BY block_number, id LIMIT 1 FOR UPDATE SKIP LOCKED
         )
         RETURNING id, block_number, block_hash, tx_hash, payload, attempts, max_attempts",
    )
    .bind(instance_id)
    .bind(worker)
    .bind(kind)
    .fetch_optional(pool)
    .await?)
}

/// Pin the source until commit, after all external RPC work. A rollback
/// locks blocks before changing their derived rows, in the same order.
pub async fn lock_source(
    db: &mut PgConnection,
    instance_id: i64,
    number: i64,
    hash: &B256,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT canonical FROM blocks
         WHERE instance_id=$1 AND number=$2 AND hash=$3 FOR SHARE",
    )
    .bind(instance_id)
    .bind(number)
    .bind(hash.as_slice())
    .fetch_optional(db)
    .await?
    .unwrap_or(false))
}
