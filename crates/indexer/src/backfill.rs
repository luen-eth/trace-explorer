use std::sync::Arc;

use alloy_primitives::B256;
use anyhow::{Context, Result};
use explorer_core::config::Config;
use explorer_core::db::chain;
use explorer_core::db::ingest::{self, BlockBundle};
use explorer_core::rpc::{RpcClient, RpcError};
use explorer_core::types::{BlockData, ReceiptData, TxData};
use explorer_core::util::hex_b256;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tokio::sync::watch;

pub async fn run(
    cfg: Arc<Config>,
    pool: PgPool,
    rpc: RpcClient,
    instance_id: i64,
    trace_enabled: bool,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let instance = chain::load_instance(&pool, instance_id).await?;
    let start_block = instance.start_block.max(0) as u64;

    let checkpoint = ingest::checkpoint(&pool, instance_id, "head").await?;
    let mut next = match checkpoint {
        Some((n, _)) => n + 1,
        None => start_block,
    };
    let mut last_hash: Option<B256> = checkpoint.map(|c| c.1);
    tracing::info!(start_block, next, "indexer sync loop starting");

    loop {
        if *shutdown.borrow() {
            break;
        }

        let head = match node_block_number(&rpc).await {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!(error = %e, "cannot read the node head, will retry");
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = tokio::time::sleep(cfg.poll_interval) => continue,
                }
            }
        };

        // Keep the head columns current even when nothing new is indexed.
        if let Ok(Some(head_block)) = node_block(&rpc, head).await {
            chain::set_head(&pool, instance_id, head_block.number, &head_block.hash, head_block.timestamp)
                .await?;
        }

        // END_BLOCK caps the range so a demo can stop at a chosen height.
        let target = head
            .saturating_sub(cfg.confirmations)
            .min(cfg.end_block.unwrap_or(u64::MAX));
        if let Some(end) = cfg.end_block {
            if next > end {
                // Nothing left to index; keep the head columns current and wait.
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = tokio::time::sleep(cfg.poll_interval) => continue,
                }
            }
        }

        // Reorg / head-regression check before extending the chain.
        let mut reorg_failed = false;
        if last_hash.is_some() {
            match resolve_reorg(&pool, &rpc, instance_id, start_block, cfg.reorg_depth).await {
                Ok(resolution) => {
                    if let Some(new_next) = resolution {
                        if new_next < next {
                            tracing::warn!(
                                old_next = next,
                                new_next,
                                "reorg detected; rolling canonical state back"
                            );
                        }
                        next = new_next;
                        last_hash = if next > start_block {
                            ingest::canonical_hash_at(&pool, instance_id, next - 1).await?
                        } else {
                            None
                        };
                    } else if next > 0 && next - 1 > head {
                        // The node head went backwards without a fork: a
                        // snapshot revert. Follow the node's head.
                        tracing::warn!(old_next = next, head, "node head regressed");
                        next = head.saturating_add(1).max(start_block);
                        last_hash = ingest::canonical_hash_at(&pool, instance_id, head).await?;
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "reorg check failed, will retry");
                    reorg_failed = true;
                }
            }
        }

        if reorg_failed {
            // The stored branch and the checkpoint may need a rollback that did
            // not complete. Ingesting now would extend a chain on top of a
            // checkpoint that may still name the old branch, so skip this pass
            // and retry the check through the same shutdown-aware poll as the
            // rest of the loop.
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = tokio::time::sleep(cfg.poll_interval) => {}
            }
            continue;
        }

        let mut indexed = 0;
        while next <= target {
            if *shutdown.borrow() {
                return Ok(());
            }
            let window_end = (next + cfg.fetch_concurrency as u64 - 1).min(target);
            let window: Vec<u64> = (next..=window_end).collect();

            match fetch_window(&rpc, &window).await {
                Ok(bundles) => {
                    let mut stop = false;
                    for bundle in bundles {
                        let b = &bundle.block;
                        if let Some(parent) = last_hash {
                            if b.parent_hash != parent {
                                tracing::warn!(
                                    number = b.number,
                                    expected_parent = %explorer_core::util::hex::encode(parent.as_slice()),
                                    actual_parent = %explorer_core::util::hex::encode(b.parent_hash.as_slice()),
                                    "parent hash mismatch; a reorg happened while fetching"
                                );
                                // Leave `next` where it is so the next loop
                                // iteration resolves the fork.
                                stop = true;
                                break;
                            }
                        }
                        // A window may be fetched just before a fork. If this
                        // hash was orphaned, the node must still report it at
                        // this height before it can become canonical again.
                        if ingest::block_is_orphaned(&pool, instance_id, &b.hash).await? {
                            if node_block_hash(&rpc, b.number).await != Some(b.hash) {
                                tracing::warn!(
                                    number = b.number,
                                    "fetched block is no longer canonical on the node; stopping this window"
                                );
                                stop = true;
                                break;
                            }
                        }
                        match ingest::ingest_block(&pool, instance_id, &bundle, trace_enabled).await {
                            Ok((outcome, stats)) => {
                                tracing::debug!(
                                    number = b.number,
                                    txs = stats.transactions,
                                    logs = stats.logs,
                                    outcome = ?outcome,
                                    "block ingested"
                                );
                                next = b.number + 1;
                                last_hash = Some(b.hash);
                                indexed += 1;
                            }
                            Err(e) => {
                                tracing::error!(number = b.number, error = %e, "block ingest failed");
                                stop = true;
                                break;
                            }
                        }
                    }
                    if stop {
                        break;
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, from = next, to = window_end, "fetch failed");
                    break;
                }
            }
        }

        if indexed > 0 {
            let _ = ingest::reconcile_canonical(&pool, instance_id).await;
            tracing::info!(indexed, next, head, "indexed blocks");
            let _ = refresh_coverage(&pool, instance_id).await;
        }

        // Wait for the next poll unless there is more work right away.
        if next > target {
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = tokio::time::sleep(cfg.poll_interval) => {}
            }
        } else {
            tokio::task::yield_now().await;
        }
    }
    Ok(())
}

async fn node_block_number(rpc: &RpcClient) -> Result<u64, RpcError> {
    let v = rpc.call("eth_blockNumber", json!([])).await?;
    v.as_str()
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .ok_or_else(|| RpcError::Malformed(format!("eth_blockNumber returned {v:?}")))
}

async fn node_block(rpc: &RpcClient, number: u64) -> Result<Option<BlockData>, RpcError> {
    let v = rpc
        .call("eth_getBlockByNumber", json!([format!("0x{number:x}"), false]))
        .await?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(BlockData::parse(&v).ok())
}

async fn node_block_hash(rpc: &RpcClient, number: u64) -> Option<B256> {
    let v = rpc
        .call("eth_getBlockByNumber", json!([format!("0x{number:x}"), false]))
        .await
        .ok()?;
    v.get("hash").and_then(hex_b256)
}

/// Returns Some(new_next) when the canonical chain had to move back, None
/// when the stored checkpoint still matches the node.
///
/// The ancestor search handles a same-height fork, a head regression (a
/// snapshot revert) and a deep reorg with one code path: walk down from the
/// highest stored block the node also has, find the highest hash both agree
/// on, and orphan every stored block above it.
async fn resolve_reorg(
    pool: &PgPool,
    rpc: &RpcClient,
    instance_id: i64,
    start_block: u64,
    depth: u64,
) -> Result<Option<u64>> {
    let Some((stored_head, stored_hash)) = ingest::checkpoint(pool, instance_id, "head").await?
    else {
        return Ok(None);
    };

    // The node's current head decides where the comparison starts.
    let node_head = match node_block_number(rpc).await {
        Ok(h) => h,
        Err(_) => return Ok(None),
    };

    if node_head == stored_head {
        if node_block_hash(rpc, stored_head).await == Some(stored_hash) {
            return Ok(None);
        }
    }

    let probe_from = stored_head.min(node_head);
    let lowest = probe_from.saturating_sub(depth).max(start_block);
    let mut ancestor: Option<u64> = None;
    let mut n = probe_from;
    loop {
        let stored = ingest::canonical_hash_at(pool, instance_id, n).await?;
        if let (Some(stored), Some(node)) = (stored, node_block_hash(rpc, n).await) {
            if stored == node {
                ancestor = Some(n);
                break;
            }
        }
        if n == lowest {
            break;
        }
        n -= 1;
    }

    let Some(ancestor) = ancestor else {
        tracing::error!(
            stored_head,
            node_head,
            depth,
            "no common ancestor within the reorg window; marking every indexed block non-canonical"
        );
        // The fallback, in one transaction: if it fails, the old branch and the
        // checkpoint stay as they were and the next poll retries. It never
        // returns a checkpoint that still claims a branch that is gone.
        let orphaned = ingest::restart_from_start_block(pool, instance_id)
            .await
            .context("restarting after an exhausted reorg window")?;
        tracing::warn!(orphaned, "canonical chain restarted from START_BLOCK");
        return Ok(Some(start_block));
    };

    // Orphan every stored block above the common ancestor and move the
    // checkpoint, in one transaction: a failure leaves both the old branch and
    // the checkpoint as they were, so the next poll can retry from a state that
    // is still self-consistent.
    let orphaned = ingest::rollback_above(pool, instance_id, ancestor)
        .await
        .with_context(|| format!("rolling the canonical chain back to block {ancestor}"))?;
    if orphaned > 0 {
        tracing::warn!(ancestor, orphaned, "orphaned blocks above the common ancestor");
    }

    let _ = ingest::reconcile_canonical(pool, instance_id).await;
    if ancestor < stored_head {
        tracing::warn!(stored_head, node_head, ancestor, "canonical chain moved back");
    }
    Ok(Some(ancestor + 1))
}

/// Fetch a window of blocks (block + full transactions + receipts).
async fn fetch_window(rpc: &RpcClient, window: &[u64]) -> Result<Vec<BlockBundle>, RpcError> {
    let calls: Vec<(String, Value)> = window
        .iter()
        .map(|n| {
            (
                "eth_getBlockByNumber".to_string(),
                json!([format!("0x{n:x}"), true]),
            )
        })
        .collect();
    let results = rpc.batch(calls).await;
    let mut bundles = Vec::new();
    for (i, res) in results.into_iter().enumerate() {
        let value = match res {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(number = window[i], error = %e, "block fetch failed");
                return Err(e);
            }
        };
        if value.is_null() {
            // The node no longer has this block: stop the window and let the
            // sync loop re-check the canonical chain.
            return Ok(bundles);
        }
        let block = BlockData::parse(&value)
            .with_context(|| format!("parsing block {}", window[i]))
            .map_err(|e| RpcError::Malformed(e.to_string()))?;
        let mut txs: Vec<TxData> = Vec::new();
        if let Some(items) = value.get("transactions").and_then(|t| t.as_array()) {
            for item in items {
                match TxData::parse(item) {
                    Ok(t) => txs.push(t),
                    Err(e) => {
                        return Err(RpcError::Malformed(format!(
                            "parsing a transaction of block {}: {e}",
                            block.number
                        )))
                    }
                }
            }
        }
        let receipts = fetch_receipts(rpc, &block, &txs).await?;
        bundles.push(BlockBundle { block, txs, receipts });
    }
    Ok(bundles)
}

async fn fetch_receipts(
    rpc: &RpcClient,
    block: &BlockData,
    txs: &[TxData],
) -> Result<Vec<ReceiptData>, RpcError> {
    if txs.is_empty() {
        return Ok(Vec::new());
    }
    let by_number = rpc
        .call("eth_getBlockReceipts", json!([format!("0x{:x}", block.number)]))
        .await;
    if let Ok(Value::Array(items)) = by_number {
        let mut out = Vec::new();
        for item in items {
            out.push(
                ReceiptData::parse(&item)
                    .map_err(|e| RpcError::Malformed(format!("parsing a receipt: {e}")))?,
            );
        }
        if out.len() == txs.len() {
            return Ok(out);
        }
        if out.is_empty() {
            // Nodes that keep only recent receipts answer with an empty array
            // for old blocks. Per-transaction receipts are still served.
            tracing::debug!(
                number = block.number,
                "eth_getBlockReceipts has no receipts for this block; using per-tx receipts"
            );
        } else {
            tracing::warn!(
                number = block.number,
                expected = txs.len(),
                got = out.len(),
                "eth_getBlockReceipts returned an unexpected count; falling back to per-tx receipts"
            );
        }
    }

    let calls: Vec<(String, Value)> = txs
        .iter()
        .map(|t| {
            (
                "eth_getTransactionReceipt".to_string(),
                json!([format!("0x{}", explorer_core::util::hex::encode(t.hash.as_slice()))]),
            )
        })
        .collect();
    let results = rpc.batch(calls).await;
    let mut out = Vec::new();
    for (t, res) in txs.iter().zip(results) {
        let value = res?;
        if value.is_null() {
            return Err(RpcError::Malformed(format!(
                "receipt for transaction 0x{} is missing",
                explorer_core::util::hex::encode(t.hash.as_slice())
            )));
        }
        out.push(
            ReceiptData::parse(&value)
                .map_err(|e| RpcError::Malformed(format!("parsing a receipt: {e}")))?,
        );
    }
    Ok(out)
}

/// Recompute the enrichment coverage rows from durable job state. A block with
/// a pending or failed enrichment is never reported as complete.
pub async fn refresh_coverage(pool: &PgPool, instance_id: i64) -> Result<()> {
    let as_of: Option<i64> = sqlx::query_scalar(
        "SELECT block_number FROM indexer_checkpoints WHERE instance_id=$1 AND name='head'",
    )
    .bind(instance_id)
    .fetch_optional(pool)
    .await?;
    let as_of = as_of.unwrap_or(0);

    for kind in ["trace", "token", "metadata"] {
        // MIN() over an empty set is NULL, so the scalar itself is optional.
        let frontier: Option<Option<i64>> = sqlx::query_scalar(
            "SELECT MIN(block_number) - 1 FROM index_jobs
             WHERE instance_id=$1 AND kind=$2 AND status <> 'done'",
        )
        .bind(instance_id)
        .bind(kind)
        .fetch_optional(pool)
        .await?;
        let frontier = frontier.flatten();
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM index_jobs WHERE instance_id=$1 AND kind=$2
             AND status IN ('pending','running')",
        )
        .bind(instance_id)
        .bind(kind)
        .fetch_one(pool)
        .await?;
        let failed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM index_jobs WHERE instance_id=$1 AND kind=$2 AND status='failed'",
        )
        .bind(instance_id)
        .bind(kind)
        .fetch_one(pool)
        .await?;
        let complete_through = frontier.unwrap_or(as_of);
        sqlx::query(
            "INSERT INTO enrichment_coverage
               (instance_id, kind, as_of_block, complete_through, pending, failed, supported,
                updated_at)
             VALUES ($1,$2,$3,$4,$5,$6,'supported',now())
             ON CONFLICT (instance_id, kind) DO UPDATE SET
               as_of_block = EXCLUDED.as_of_block,
               complete_through = EXCLUDED.complete_through,
               pending = EXCLUDED.pending, failed = EXCLUDED.failed,
               -- an unsupported capability stays unsupported
               supported = CASE WHEN enrichment_coverage.supported = 'unsupported'
                                THEN 'unsupported' ELSE EXCLUDED.supported END,
               updated_at = now()",
        )
        .bind(instance_id)
        .bind(kind)
        .bind(as_of)
        .bind(if kind == "trace" && frontier.is_none() { as_of } else { complete_through })
        .bind(pending)
        .bind(failed)
        .execute(pool)
        .await?;
    }

    // Totals as an estimate for the dashboard.
    let counts = sqlx::query(
        "SELECT
           (SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical) AS blocks,
           (SELECT count(*) FROM transactions WHERE instance_id=$1 AND canonical) AS txs,
           (SELECT count(*) FROM token_transfers WHERE instance_id=$1 AND canonical) AS transfers,
           (SELECT count(*) FROM contracts WHERE instance_id=$1 AND creation_block IS NOT NULL) AS contracts,
           (SELECT count(*) FROM addresses WHERE instance_id=$1) AS addresses,
           (SELECT count(*) FROM token_contracts WHERE instance_id=$1) AS tokens",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    sqlx::query(
        "INSERT INTO aggregate_stats
           (instance_id, bucket, total_blocks, total_transactions, total_transfers,
            total_contracts, total_addresses, total_tokens, is_estimate, updated_at)
         VALUES ($1,'network',$2,$3,$4,$5,$6,$7,true,now())
         ON CONFLICT (instance_id, bucket) DO UPDATE SET
           total_blocks = EXCLUDED.total_blocks,
           total_transactions = EXCLUDED.total_transactions,
           total_transfers = EXCLUDED.total_transfers,
           total_contracts = EXCLUDED.total_contracts,
           total_addresses = EXCLUDED.total_addresses,
           total_tokens = EXCLUDED.total_tokens,
           is_estimate = true, updated_at = now()",
    )
    .bind(instance_id)
    .bind(counts.get::<i64, _>("blocks"))
    .bind(counts.get::<i64, _>("txs"))
    .bind(counts.get::<i64, _>("transfers"))
    .bind(counts.get::<i64, _>("contracts"))
    .bind(counts.get::<i64, _>("addresses"))
    .bind(counts.get::<i64, _>("tokens"))
    .execute(pool)
    .await?;
    Ok(())
}
