use anyhow::Result;
use serde::Serialize;
use sqlx::PgPool;

/// Tables whose rows belong to a block and are deleted together with it. The
/// list is shared with `ingest`, so the orphan, rollback and cleanup paths can
/// never drift apart.
use super::ingest::DERIVED_TABLES;

/// Tables that reference a block by `block_hash` but carry no `canonical`
/// flag, so orphaning cannot flip them. The cleanup must still not leave them
/// pointing at a block it deleted: `index_jobs` is the block's durable queue,
/// and `balance_snapshots` is a read cached at that block. A stale balance
/// would be served for the next canonical block at the same height, which is
/// an orphan's balance attributed to a live block.
const BLOCK_KEYED_TABLES: [&str; 2] = ["index_jobs", "balance_snapshots"];

/// The eligibility rule, in one place: a block is eligible when it is
/// non-canonical AND was orphaned at a provable time AND that time is older
/// than the retention window. Rows orphaned before migration 0004 have no
/// `orphaned_at`; their age is unknown, so they are never eligible — the
/// policy would have to guess, and guessing is not a policy.
const ELIGIBLE_WHERE: &str = "instance_id = $1 AND NOT canonical
       AND orphaned_at IS NOT NULL
       AND orphaned_at < now() - ($2 * interval '1 hour')";

#[derive(Debug, Clone, Serialize)]
pub struct TableCount {
    pub table: String,
    pub rows: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrphanReport {
    /// The retention window the report was computed with, in hours.
    pub retention_hours: i64,
    /// Blocks that are (or, when applied, were) deleted.
    pub blocks: i64,
    /// Height range of those blocks, when there are any.
    pub block_range: Option<[i64; 2]>,
    /// Rows deleted from each derived table, plus the block-keyed tables
    /// (`index_jobs`, `balance_snapshots`).
    pub per_table: Vec<TableCount>,
    /// `true` only when this call deleted the rows it reports. A preview
    /// reports what the next apply would delete at that instant.
    pub applied: bool,
}

/// Report — and, when `apply` is set, permanently delete — orphaned blocks
/// older than the retention window, together with every derived row that
/// belongs to them.
///
/// The report is computed before anything is deleted, and a call with
/// `apply = false` deletes nothing: the job's contract is that an operator
/// sees exactly what would go before it goes. There is no archive table; an
/// applied cleanup is a hard delete.
///
/// The whole call runs in one transaction. The eligible set is selected once,
/// and in apply mode its block rows are locked (`FOR UPDATE`): a concurrent
/// re-canonicalisation waits instead of committing between the derived deletes
/// and the block deletes, where it could otherwise leave a canonical block
/// with no transactions. The reported counts in apply mode are the rows the
/// deletes actually affected, so a chain change that narrows or widens
/// eligibility cannot make the report lie.
pub async fn cleanup_orphans(
    pool: &PgPool,
    instance_id: i64,
    retention_hours: i64,
    apply: bool,
) -> Result<OrphanReport> {
    let mut tx = pool.begin().await?;
    // Every count below must describe the same instant; under the default
    // READ COMMITTED they would each see a different snapshot.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;

    let select = if apply {
        format!("SELECT number, hash FROM blocks WHERE {ELIGIBLE_WHERE} ORDER BY number FOR UPDATE")
    } else {
        format!("SELECT number, hash FROM blocks WHERE {ELIGIBLE_WHERE} ORDER BY number")
    };
    let eligible: Vec<(i64, Vec<u8>)> = sqlx::query_as(&select)
        .bind(instance_id)
        .bind(retention_hours)
        .fetch_all(&mut *tx)
        .await?;
    // The selected set is pinned in Rust for the rest of the transaction: the
    // deletes name these rows, not a re-run of a rule that may have moved on.
    let numbers: Vec<i64> = eligible.iter().map(|(number, _)| *number).collect();
    let hashes: Vec<Vec<u8>> = eligible.iter().map(|(_, hash)| hash.clone()).collect();

    if hashes.is_empty() {
        // Nothing is eligible: no table needs to be touched, and the empty
        // plan is the honest report. A preview and an apply both report the
        // same nothing.
        tx.rollback().await?;
        let per_table: Vec<TableCount> = DERIVED_TABLES
            .iter()
            .chain(BLOCK_KEYED_TABLES.iter())
            .map(|table| TableCount {
                table: (*table).to_string(),
                rows: 0,
            })
            .collect();
        return Ok(OrphanReport {
            retention_hours,
            blocks: 0,
            block_range: None,
            per_table,
            applied: apply,
        });
    }

    let block_range = match (numbers.first(), numbers.last()) {
        (Some(lo), Some(hi)) => Some([*lo, *hi]),
        _ => None,
    };

    let mut per_table: Vec<TableCount> =
        Vec::with_capacity(DERIVED_TABLES.len() + BLOCK_KEYED_TABLES.len());
    for table in DERIVED_TABLES {
        let rows: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} WHERE instance_id = $1 AND block_hash = ANY($2)"
        ))
        .bind(instance_id)
        .bind(&hashes)
        .fetch_one(&mut *tx)
        .await?;
        per_table.push(TableCount {
            table: (*table).to_string(),
            rows,
        });
    }
    for table in BLOCK_KEYED_TABLES {
        let rows: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM {table} WHERE instance_id = $1 AND block_hash = ANY($2)"
        ))
        .bind(instance_id)
        .bind(&hashes)
        .fetch_one(&mut *tx)
        .await?;
        per_table.push(TableCount {
            table: (*table).to_string(),
            rows,
        });
    }

    let report = OrphanReport {
        retention_hours,
        blocks: numbers.len() as i64,
        block_range,
        per_table,
        applied: false,
    };

    if !apply {
        // The preview is the whole answer: end the transaction without
        // deleting anything.
        tx.rollback().await?;
        return Ok(report);
    }

    // Derived rows first, the blocks last: the eligibility rule reads
    // `blocks`, so deleting the blocks first would strand every child row
    // without the rule that selected it.
    let mut deleted: Vec<TableCount> =
        Vec::with_capacity(DERIVED_TABLES.len() + BLOCK_KEYED_TABLES.len());
    for table in DERIVED_TABLES {
        let result = sqlx::query(&format!(
            "DELETE FROM {table} WHERE instance_id = $1 AND block_hash = ANY($2)"
        ))
        .bind(instance_id)
        .bind(&hashes)
        .execute(&mut *tx)
        .await?;
        deleted.push(TableCount {
            table: (*table).to_string(),
            rows: result.rows_affected() as i64,
        });
    }
    for table in BLOCK_KEYED_TABLES {
        let result = sqlx::query(&format!(
            "DELETE FROM {table} WHERE instance_id = $1 AND block_hash = ANY($2)"
        ))
        .bind(instance_id)
        .bind(&hashes)
        .execute(&mut *tx)
        .await?;
        deleted.push(TableCount {
            table: (*table).to_string(),
            rows: result.rows_affected() as i64,
        });
    }
    let deleted_numbers: Vec<i64> = sqlx::query_scalar(&format!(
        "DELETE FROM blocks WHERE {ELIGIBLE_WHERE} RETURNING number"
    ))
    .bind(instance_id)
    .bind(retention_hours)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    let block_range = match (deleted_numbers.iter().min(), deleted_numbers.iter().max()) {
        (Some(lo), Some(hi)) => Some([*lo, *hi]),
        _ => None,
    };
    Ok(OrphanReport {
        blocks: deleted_numbers.len() as i64,
        block_range,
        per_table: deleted,
        applied: true,
        ..report
    })
}
