use std::sync::Arc;

use alloy_primitives::B256;
use anyhow::{Context, Result};
use explorer_core::config::Config;
use explorer_core::db::chain;
use explorer_core::db::ingest::{self, BlockBundle};
use explorer_core::rpc::{RpcClient, RpcError};
use explorer_core::types::{BlockData, ReceiptData, TxData};
use explorer_core::util::{hex_b256, hex_u64};
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::sync::watch;

pub async fn run(
    cfg: Arc<Config>,
    pool: PgPool,
    rpc: RpcClient,
    instance_id: i64,
    trace_enabled: bool,
    changes: watch::Sender<()>,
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

        let head_block = match node_head(&rpc).await {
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
        let head = head_block.number;
        chain::set_head(&pool, instance_id, head, &head_block.hash, head_block.timestamp).await?;

        // END_BLOCK caps the range so a demo can stop at a chosen height.
        let target = head
            .saturating_sub(cfg.confirmations)
            .min(cfg.end_block.unwrap_or(u64::MAX));

        // A completed bounded range can also be replaced by a fork.
        let mut rolled_back = false;
        if last_hash.is_some() {
            match resolve_reorg(&pool, &rpc, instance_id, start_block, cfg.reorg_depth, &head_block)
                .await
            {
                Ok(Some(new_next)) => {
                    rolled_back = true;
                    next = new_next;
                    last_hash = if next > start_block {
                        ingest::canonical_hash_at(&pool, instance_id, next - 1).await?
                    } else {
                        None
                    };
                }
                Ok(None) => {}
                Err(e) => {
                    // Never extend a chain after an inconclusive ancestor check.
                    tracing::warn!(error = %e, "reorg check failed, will retry");
                    tokio::select! {
                        _ = shutdown.changed() => break,
                        _ = tokio::time::sleep(cfg.poll_interval) => continue,
                    }
                }
            }
        }

        let mut indexed = 0;
        while next <= target {
            if *shutdown.borrow() {
                return Ok(());
            }
            let window_end = fetch_window_end(next, target, cfg.fetch_concurrency);
            let window: Vec<u64> = (next..=window_end).collect();

            match fetch_window(&rpc, &window).await {
                Ok(bundles) => {
                    // A short batch means the node lost a block during the
                    // fetch. Commit the valid prefix and re-check on the next poll.
                    let mut stop = bundles.len() < window.len();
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
                        if ingest::block_is_orphaned(&pool, instance_id, &b.hash).await?
                            && !matches!(node_block_hash(&rpc, b.number).await, Ok(hash) if hash == b.hash)
                        {
                            tracing::warn!(
                                number = b.number,
                                "could not confirm the fetched block is still canonical; stopping this window"
                            );
                            stop = true;
                            break;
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
                    changes.send_replace(());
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
        }
        if rolled_back {
            changes.send_replace(());
        }

        // The inner loop drains all available windows on success. On a
        // failed or short batch, give the node time to recover before retrying.
        tokio::select! {
            _ = shutdown.changed() => break,
            _ = tokio::time::sleep(cfg.poll_interval) => {}
        }
    }
    Ok(())
}

fn fetch_window_end(next: u64, target: u64, concurrency: usize) -> u64 {
    next.saturating_add(concurrency.saturating_sub(1) as u64).min(target)
}

/// Fetch height, hash and timestamp in the same RPC snapshot.
pub(super) async fn node_head(rpc: &RpcClient) -> Result<BlockData, RpcError> {
    let v = rpc.call("eth_getBlockByNumber", json!(["latest", false])).await?;
    BlockData::parse(&v).map_err(|e| RpcError::Malformed(format!("parsing node head: {e}")))
}

fn hash_at(v: &Value, number: u64) -> Result<B256, RpcError> {
    if v.get("number").and_then(hex_u64) != Some(number) {
        return Err(RpcError::Malformed(format!("missing or wrong block at height {number}")));
    }
    v.get("hash").and_then(hex_b256)
        .ok_or_else(|| RpcError::Malformed(format!("missing hash at height {number}")))
}

async fn node_block_hash(rpc: &RpcClient, number: u64) -> Result<B256, RpcError> {
    let v = rpc
        .call("eth_getBlockByNumber", json!([format!("0x{number:x}"), false]))
        .await?;
    hash_at(&v, number)
}

fn ancestor_heights(stored: u64, head: u64, start: u64, depth: u64) -> impl Iterator<Item = u64> {
    let highest = stored.min(head);
    // If the node has regressed below START_BLOCK, the range is empty.
    (highest.saturating_sub(depth).max(start)..=highest).rev()
}

/// Returns Some(new_next) when the canonical chain had to move back, None
/// when the stored checkpoint still matches the node.
///
/// The ancestor search handles a same-height fork, a head regression (a
/// snapshot revert) and a deep reorg with one code path: walk down from the
/// highest stored block the node also has, find the highest hash both agree
/// on, and orphan every stored block above it.
pub(super) async fn resolve_reorg(
    pool: &PgPool,
    rpc: &RpcClient,
    instance_id: i64,
    start_block: u64,
    depth: u64,
    head: &BlockData,
) -> Result<Option<u64>> {
    let Some((stored_head, stored_hash)) = ingest::checkpoint(pool, instance_id, "head").await?
    else {
        return Ok(None);
    };

    let node_head = head.number;
    let mut ancestor = None;
    for n in ancestor_heights(stored_head, node_head, start_block, depth) {
        let node_hash = if n == node_head { head.hash } else { node_block_hash(rpc, n).await? };
        if n == stored_head {
            // The usual case, even when the node has advanced. Avoid a
            // rollback transaction and nine derived-table scans on every poll.
            if stored_hash == node_hash {
                return Ok(None);
            }
        } else if ingest::canonical_hash_at(pool, instance_id, n).await? == Some(node_hash) {
            ancestor = Some(n);
            break;
        }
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
    let mut bundles = Vec::with_capacity(window.len());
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
        if block.number != window[i] {
            return Err(RpcError::Malformed(format!(
                "requested block {}, got {}", window[i], block.number
            )));
        }
        let items = value.get("transactions").and_then(Value::as_array)
            .ok_or_else(|| RpcError::Malformed(format!("block {} has no transactions array", block.number)))?;
        let mut txs = Vec::with_capacity(items.len());
        for item in items {
            let tx = TxData::parse(item).map_err(|e| {
                RpcError::Malformed(format!("parsing a transaction of block {}: {e}", block.number))
            })?;
            if tx.block_hash != block.hash || tx.block_number != block.number {
                return Err(RpcError::Malformed(format!("transaction does not belong to block {}", block.number)));
            }
            txs.push(tx);
        }
        let receipts = fetch_receipts(rpc, &block, &txs).await?;
        bundles.push(BlockBundle { block, txs, receipts });
    }
    Ok(bundles)
}

// A reorg can replace a block between the batch and the receipts request.
// The same transaction hash can occur in both branches.
fn receipt_matches(receipt: &Value, tx: &TxData) -> bool {
    receipt.get("blockHash").and_then(hex_b256) == Some(tx.block_hash)
        && receipt.get("transactionHash").and_then(hex_b256) == Some(tx.hash)
        && receipt.get("blockNumber").and_then(hex_u64) == Some(tx.block_number)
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
        if items.len() == txs.len() && items.iter().zip(txs).all(|(v, t)| receipt_matches(v, t)) {
            return items.iter().map(|item| {
                ReceiptData::parse(item)
                    .map_err(|e| RpcError::Malformed(format!("parsing a receipt: {e}")))
            }).collect();
        }
        if items.is_empty() {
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
                got = items.len(),
                "eth_getBlockReceipts returned an unexpected set; falling back to per-tx receipts"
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
    let mut out = Vec::with_capacity(txs.len());
    for (t, res) in txs.iter().zip(results) {
        let value = res?;
        if !receipt_matches(&value, t) {
            return Err(RpcError::Malformed(format!(
                "receipt for transaction 0x{} is missing or belongs to a different occurrence",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_window_always_includes_the_next_block() {
        assert_eq!(fetch_window_end(0, 10, 0), 0);
        assert_eq!(fetch_window_end(3, 10, 0), 3);
        assert_eq!(fetch_window_end(4, 10, 2), 5);
        assert_eq!(fetch_window_end(u64::MAX - 2, u64::MAX, 8), u64::MAX);
    }

    #[test]
    fn ancestor_search_respects_the_indexed_range_and_depth() {
        assert_eq!(ancestor_heights(10, 3, 5, 64).next(), None);
        assert_eq!(ancestor_heights(10, 7, 5, 64).collect::<Vec<_>>(), [7, 6, 5]);
        assert_eq!(ancestor_heights(10, 14, 0, 2).collect::<Vec<_>>(), [10, 9, 8]);
        assert_eq!(ancestor_heights(0, 0, 0, 64).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn invalid_rpc_data_is_not_evidence_of_a_fork() {
        let valid = json!({"number":"0x5", "hash":B256::ZERO});
        assert_eq!(hash_at(&valid, 5).unwrap(), B256::ZERO);
        assert!(hash_at(&valid, 6).is_err());
        assert!(hash_at(&json!({"number":"0x5","hash":"bad"}), 5).is_err());
        assert!(hash_at(&Value::Null, 5).is_err());
    }

    #[test]
    fn receipt_must_belong_to_the_same_transaction_occurrence() {
        let tx = TxData::parse(&json!({
            "hash": B256::repeat_byte(1),
            "blockNumber": "0x3",
            "blockHash": B256::repeat_byte(2),
            "from": "0x1111111111111111111111111111111111111111"
        })).unwrap();
        let mut receipt = json!({
            "transactionHash": tx.hash,
            "blockHash": tx.block_hash,
            "blockNumber": "0x3"
        });
        assert!(receipt_matches(&receipt, &tx));
        receipt["blockHash"] = json!(B256::ZERO);
        assert!(!receipt_matches(&receipt, &tx));
        receipt["blockHash"] = json!(tx.block_hash);
        receipt["transactionHash"] = json!(B256::ZERO);
        assert!(!receipt_matches(&receipt, &tx));
        assert!(!receipt_matches(&Value::Null, &tx));
    }
}
