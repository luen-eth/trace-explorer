use alloy_primitives::{Address, B256, U256};
use anyhow::Result;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Postgres, Row, Transaction};

use crate::decode::{self, Approval, DecodedLog, Standard, TokenHints, Transfer};
use crate::types::{BlockData, ReceiptData, TxData};
use crate::util::{self, dec_to_u256, u256_to_dec};

pub struct BlockBundle {
    pub block: BlockData,
    pub txs: Vec<TxData>,
    pub receipts: Vec<ReceiptData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestOutcome {
    Inserted,
    Skipped,
    Reorged { from: u64 },
}

#[derive(Debug, Default)]
pub struct IngestStats {
    pub transactions: usize,
    pub logs: usize,
    pub transfers: usize,
    pub contracts: usize,
}

struct LogContext {
    block_number: u64,
    block_hash: B256,
    tx_index: u32,
    tx_hash: B256,
}

/// The stored block payload keeps the node's JSON but replaces the
/// transaction bodies with their hashes: the transactions table is the full
/// copy, and holding both made `raw` the bulk of a block's storage (roadmap
/// #10). Withdrawals and every other field stay verbatim; a transaction
/// entry without a hash — which the node never sends — degrades to null
/// rather than inventing one.
fn slim_block_raw(raw: &Value) -> Value {
    let Some(obj) = raw.as_object() else { return raw.clone() };
    // Avoid cloning the largest field just to discard its transaction bodies.
    Value::Object(obj.iter().map(|(key, value)| {
        let v = match (key.as_str(), value.as_array()) {
            ("transactions", Some(items)) => Value::Array(items.iter().map(|tx| {
                if tx.is_string() { tx.clone() } else { tx.get("hash").cloned().unwrap_or(Value::Null) }
            }).collect()),
            _ => value.clone(),
        };
        (key.clone(), v)
    }).collect())
}

/// Ingest one block atomically. The raw payloads are stored as the node sent
/// them — except that `blocks.raw` keeps transaction hashes instead of bodies
/// (see `slim_block_raw`) — and all derived rows are keyed by the event that
/// produced them, which makes a repeat of the same block a no-op and a
/// re-index of the same hash idempotent.
pub async fn ingest_block(
    pool: &PgPool,
    instance_id: i64,
    bundle: &BlockBundle,
    trace_jobs: bool,
) -> Result<(IngestOutcome, IngestStats)> {
    let mut tx = pool.begin().await?;

    let existing = sqlx::query(
        "SELECT canonical FROM blocks WHERE instance_id = $1 AND hash = $2",
    )
    .bind(instance_id)
    .bind(bundle.block.hash.as_slice())
    .fetch_optional(&mut *tx)
    .await?;

    if let Some(row) = &existing {
        let canonical: bool = row.get("canonical");
        if canonical {
            tx.commit().await?;
            return Ok((IngestOutcome::Skipped, IngestStats::default()));
        }
        // The same block returned to the canonical chain: re-apply its derived
        // rows (they are per-event, so replacing them is safe).
        sqlx::query(
            "DELETE FROM token_transfers WHERE instance_id = $1 AND block_hash = $2",
        )
        .bind(instance_id)
        .bind(bundle.block.hash.as_slice())
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM token_approvals WHERE instance_id = $1 AND block_hash = $2")
            .bind(instance_id)
            .bind(bundle.block.hash.as_slice())
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM nft_ownership WHERE instance_id = $1 AND block_hash = $2")
            .bind(instance_id)
            .bind(bundle.block.hash.as_slice())
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM user_operations WHERE instance_id = $1 AND block_hash = $2")
            .bind(instance_id)
            .bind(bundle.block.hash.as_slice())
            .execute(&mut *tx)
            .await?;
        tracing::info!(number = bundle.block.number, "re-canonicalising a previously orphaned block");
    }

    // Only one canonical block may exist per number.
    sqlx::query(
        "UPDATE blocks SET canonical = false, orphaned_at = now()
         WHERE instance_id = $1 AND number = $2
         AND hash <> $3 AND canonical",
    )
    .bind(instance_id)
    .bind(bundle.block.number as i64)
    .bind(bundle.block.hash.as_slice())
    .execute(&mut *tx)
    .await?;

    let b = &bundle.block;
    sqlx::query(
        "INSERT INTO blocks
         (instance_id, number, hash, parent_hash, timestamp, miner, gas_limit, gas_used, base_fee,
          difficulty, total_difficulty, size, state_root, transactions_root, receipts_root,
          logs_bloom, extra_data, mix_hash, block_nonce, sha3_uncles, blob_gas_used,
          excess_blob_gas, withdrawals_root, tx_count, canonical, raw)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,
                 $22,$23,$24,true,$25)
         ON CONFLICT (instance_id, number, hash) DO UPDATE SET
           parent_hash = EXCLUDED.parent_hash, timestamp = EXCLUDED.timestamp,
           miner = EXCLUDED.miner, gas_limit = EXCLUDED.gas_limit,
           gas_used = EXCLUDED.gas_used, base_fee = EXCLUDED.base_fee,
           tx_count = EXCLUDED.tx_count, canonical = true, raw = EXCLUDED.raw,
           received_at = now(),
           -- The block came back: its orphan age no longer applies.
           orphaned_at = NULL",
    )
    .bind(instance_id)
    .bind(b.number as i64)
    .bind(b.hash.as_slice())
    .bind(b.parent_hash.as_slice())
    .bind(b.timestamp as i64)
    .bind(util::addr_opt_hex(b.miner).map(|s| hex_bytes_from_str(&s)))
    .bind(u256_to_dec(b.gas_limit))
    .bind(u256_to_dec(b.gas_used))
    .bind(b.base_fee.map(u256_to_dec))
    .bind(b.difficulty.map(u256_to_dec))
    .bind(b.total_difficulty.map(u256_to_dec))
    .bind(b.size.map(u256_to_dec))
    .bind(b.state_root.map(|h| h.as_slice().to_vec()))
    .bind(b.transactions_root.map(|h| h.as_slice().to_vec()))
    .bind(b.receipts_root.map(|h| h.as_slice().to_vec()))
    .bind(b.logs_bloom.clone())
    .bind(b.extra_data.clone())
    .bind(b.mix_hash.map(|h| h.as_slice().to_vec()))
    .bind(b.block_nonce.clone())
    .bind(b.sha3_uncles.map(|h| h.as_slice().to_vec()))
    .bind(b.blob_gas_used.map(u256_to_dec))
    .bind(b.excess_blob_gas.map(u256_to_dec))
    .bind(b.withdrawals_root.map(|h| h.as_slice().to_vec()))
    .bind(b.tx_hashes.len() as i32)
    .bind(slim_block_raw(&b.raw))
    .execute(&mut *tx)
    .await?;

    // Replace the event tables for this block hash (idempotent re-index).
    sqlx::query("DELETE FROM logs WHERE instance_id = $1 AND block_hash = $2")
        .bind(instance_id)
        .bind(b.hash.as_slice())
        .execute(&mut *tx)
        .await?;

    let receipts_by_hash: std::collections::HashMap<B256, &ReceiptData> =
        bundle.receipts.iter().map(|r| (tx_hash_of(r), r)).collect();

    let mut stats = IngestStats { transactions: bundle.txs.len(), ..Default::default() };
    let mut hints = TokenHints::default();

    // Collect token-ish addresses from logs to resolve ERC-20/721 ambiguity.
    let log_addresses: Vec<Vec<u8>> = bundle
        .receipts
        .iter()
        .flat_map(|r| r.logs.iter().map(|l| l.address.as_slice().to_vec()))
        .collect();
    load_hints(&mut tx, instance_id, &log_addresses, &mut hints).await?;

    for t in &bundle.txs {
        let receipt = receipts_by_hash.get(&t.hash).copied();
        // A post-state root proves neither success nor failure of a transaction.
        let status = receipt.and_then(|r| r.status);
        let gas_used = receipt.and_then(|r| r.gas_used);
        let effective = receipt
            .and_then(|r| r.effective_gas_price)
            .or(t.gas_price); // A fee cap alone is not a price paid.
        let fee = match (gas_used, effective) {
            (Some(g), Some(p)) => Some(g.saturating_mul(p)),
            _ => None,
        };
        let created = receipt.and_then(|r| r.contract_address);
        let revert_data = receipt.and_then(|r| r.raw.get("revertReason"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let revert_reason = if status == Some(0) { revert_data } else { None };
        let selector = t.selector().map(|s| s.to_vec());

        sqlx::query(
            "INSERT INTO transactions
             (instance_id, hash, block_hash, block_number, tx_index, from_addr, to_addr,
              created_contract, tx_type, value, nonce, gas_limit, gas_used, gas_price,
              max_fee_per_gas, max_priority_fee_per_gas, effective_gas_price, fee, input,
              input_len, selector, status, access_list, signature, authorization_list,
              blob_versioned_hashes, blob_gas_used, blob_gas_price, canonical, reverted_reason, raw)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,
                     $21,$22,$23,$24,$25,$26,$27,$28,true,$29,$30)
             ON CONFLICT (instance_id, hash, block_hash, block_number) DO UPDATE SET
               tx_index = EXCLUDED.tx_index,
               gas_used = EXCLUDED.gas_used, effective_gas_price = EXCLUDED.effective_gas_price,
               fee = EXCLUDED.fee, status = EXCLUDED.status, canonical = true,
               created_contract = EXCLUDED.created_contract, raw = EXCLUDED.raw",
        )
        .bind(instance_id)
        .bind(t.hash.as_slice())
        .bind(t.block_hash.as_slice())
        .bind(t.block_number as i64)
        .bind(t.tx_index as i32)
        .bind(t.from.as_slice())
        .bind(t.to.map(|a| a.as_slice().to_vec()))
        .bind(created.map(|a| a.as_slice().to_vec()))
        .bind(t.tx_type.map(|v| v as i16))
        .bind(u256_to_dec(t.value))
        .bind(u256_to_dec(t.nonce))
        .bind(u256_to_dec(t.gas_limit))
        .bind(gas_used.map(u256_to_dec))
        .bind(t.gas_price.map(u256_to_dec))
        .bind(t.max_fee_per_gas.map(u256_to_dec))
        .bind(t.max_priority_fee_per_gas.map(u256_to_dec))
        .bind(effective.map(u256_to_dec))
        .bind(fee.map(u256_to_dec))
        .bind(&t.input)
        .bind(t.input.len() as i32)
        .bind(selector)
        .bind(status.map(|s| s as i16))
        .bind(&t.access_list)
        .bind(&t.signature)
        .bind(&t.authorization_list)
        .bind(&t.blob_versioned_hashes)
        .bind(receipt.and_then(|r| r.blob_gas_used).map(u256_to_dec))
        .bind(receipt.and_then(|r| r.blob_gas_price).map(u256_to_dec))
        .bind(revert_reason.as_deref())
        .bind(&t.raw)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO receipts
             (instance_id, tx_hash, block_hash, tx_index, status, cumulative_gas_used, gas_used,
              effective_gas_price, contract_address, logs_bloom, blob_gas_used, blob_gas_price,
              canonical, raw)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,true,$13)
             ON CONFLICT (instance_id, tx_hash, block_hash) DO UPDATE SET
               status = EXCLUDED.status, gas_used = EXCLUDED.gas_used,
               effective_gas_price = EXCLUDED.effective_gas_price, canonical = true,
               raw = EXCLUDED.raw",
        )
        .bind(instance_id)
        .bind(t.hash.as_slice())
        .bind(t.block_hash.as_slice())
        .bind(t.tx_index as i32)
        .bind(status.map(|s| s as i16))
        .bind(receipt.and_then(|r| r.cumulative_gas_used).map(u256_to_dec))
        .bind(gas_used.map(u256_to_dec))
        .bind(effective.map(u256_to_dec))
        .bind(created.map(|a| a.as_slice().to_vec()))
        .bind(receipt.and_then(|r| r.logs_bloom.clone()))
        .bind(receipt.and_then(|r| r.blob_gas_used).map(u256_to_dec))
        .bind(receipt.and_then(|r| r.blob_gas_price).map(u256_to_dec))
        .bind(receipt.map(|r| &r.raw).unwrap_or(&Value::Null))
        .execute(&mut *tx)
        .await?;

        upsert_address(&mut tx, instance_id, &t.from, b.number, None).await?;
        if let Some(to) = t.to {
            upsert_address(&mut tx, instance_id, &to, b.number, None).await?;
        }
        // A type-4 transaction gives its sender code (the 0xef0100
        // delegation designator), so the sender's code is read once, like a
        // created contract.
        if t.authorization_list.as_ref().map(|a| !a.is_null()).unwrap_or(false) {
            enqueue_job(
                &mut tx,
                instance_id,
                "token",
                b.number,
                &b.hash,
                Some(&t.hash),
                json!({"address": util::addr_opt_hex(Some(t.from))}),
            )
            .await?;
        }

        if let Some(created) = created {
            stats.contracts += 1;
            upsert_address(&mut tx, instance_id, &created, b.number, None).await?;
            upsert_contract_creation(
                &mut tx,
                instance_id,
                &created,
                Some(&t.from),
                &t.hash,
                b.number,
            )
            .await?;
            enqueue_job(
                &mut tx,
                instance_id,
                "token",
                b.number,
                &b.hash,
                Some(&t.hash),
                json!({"address": util::addr_opt_hex(Some(created))}),
            )
            .await?;
        }

        if trace_jobs {
            enqueue_job(
                &mut tx,
                instance_id,
                "trace",
                b.number,
                &b.hash,
                Some(&t.hash),
                json!({"tx": crate::trace::hash_hex(&t.hash)}),
            )
            .await?;
        }
    }

    // Logs + derived events.
    for receipt in &bundle.receipts {
        for log in &receipt.logs {
            let ctx = LogContext {
                block_number: b.number,
                block_hash: b.hash,
                tx_index: log.tx_index,
                tx_hash: log.tx_hash,
            };
            insert_log(&mut tx, instance_id, log, &ctx).await?;
            stats.logs += 1;

            let decoded = decode::decode_log(log, &hints);
            apply_decoded(&mut tx, instance_id, log, &ctx, &decoded, &mut stats).await?;

            upsert_address(&mut tx, instance_id, &log.address, b.number, None).await?;
            if let Some(t0) = log.topics.first() {
                let _ = t0;
            }
        }
    }

    if trace_jobs && !bundle.txs.is_empty() {
        // Trace coverage is advanced by the trace worker once the block's
        // trace jobs are done; nothing is claimed here.
    }

    // Checkpoint.
    sqlx::query(
        "INSERT INTO indexer_checkpoints (instance_id, name, block_number, block_hash, updated_at)
         VALUES ($1, 'head', $2, $3, now())
         ON CONFLICT (instance_id, name) DO UPDATE SET
           block_number = EXCLUDED.block_number, block_hash = EXCLUDED.block_hash,
           updated_at = now()",
    )
    .bind(instance_id)
    .bind(b.number as i64)
    .bind(b.hash.as_slice())
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok((IngestOutcome::Inserted, stats))
}

fn tx_hash_of(r: &ReceiptData) -> B256 {
    r.raw
        .get("transactionHash")
        .and_then(util::hex_b256)
        .unwrap_or(B256::ZERO)
}

pub fn hex_bytes_from_str(s: &str) -> Vec<u8> {
    util::hex::decode(s.trim_start_matches("0x")).unwrap_or_default()
}

async fn load_hints(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    addresses: &[Vec<u8>],
    hints: &mut TokenHints,
) -> Result<()> {
    if addresses.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query(
        "SELECT address, standard FROM token_contracts
         WHERE instance_id = $1 AND address = ANY($2)",
    )
    .bind(instance_id)
    .bind(addresses)
    .fetch_all(&mut **tx)
    .await?;
    for row in rows {
        let addr = Address::from_slice(&row.get::<Vec<u8>, _>("address"));
        let standard: String = row.get("standard");
        let parsed = match standard.as_str() {
            "erc20" => Standard::Erc20,
            "erc721" => Standard::Erc721,
            "erc1155" => Standard::Erc1155,
            "erc4626" => Standard::Erc4626,
            "wrapped_native" => Standard::WrappedNative,
            _ => Standard::Unknown,
        };
        hints.standards.entry(addr).or_default().push(parsed);
        if parsed == Standard::WrappedNative {
            hints.wrapped_native.insert(addr, Address::ZERO);
        }
    }

    let rows = sqlx::query(
        "SELECT address, entry_point_version FROM contracts
         WHERE instance_id = $1 AND entry_point_version IS NOT NULL AND address = ANY($2)",
    )
    .bind(instance_id)
    .bind(addresses)
    .fetch_all(&mut **tx)
    .await?;
    for row in rows {
        let addr = Address::from_slice(&row.get::<Vec<u8>, _>("address"));
        let version: String = row.get("entry_point_version");
        hints.entry_points.insert(addr, version);
    }
    Ok(())
}

async fn insert_log(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    log: &crate::types::LogData,
    ctx: &LogContext,
) -> Result<()> {
    let t = |i: usize| log.topics.get(i).map(|x| x.as_slice().to_vec());
    // logs.raw is gone: every field it duplicated already lives in the typed
    // columns below (roadmap #10), so the insert carries no payload copy.
    sqlx::query(
        "INSERT INTO logs
         (instance_id, block_number, block_hash, tx_hash, tx_index, log_index, address,
          topic0, topic1, topic2, topic3, topic_count, data, removed, canonical)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,true)
         ON CONFLICT (instance_id, block_number, block_hash, tx_hash, log_index) DO UPDATE SET
           data = EXCLUDED.data, address = EXCLUDED.address, canonical = true",
    )
    .bind(instance_id)
    .bind(ctx.block_number as i64)
    .bind(ctx.block_hash.as_slice())
    .bind(ctx.tx_hash.as_slice())
    .bind(ctx.tx_index as i32)
    .bind(log.log_index as i32)
    .bind(log.address.as_slice())
    .bind(t(0))
    .bind(t(1))
    .bind(t(2))
    .bind(t(3))
    .bind(log.topics.len() as i16)
    .bind(&log.data)
    .bind(log.removed)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn apply_decoded(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    log: &crate::types::LogData,
    ctx: &LogContext,
    decoded: &DecodedLog,
    stats: &mut IngestStats,
) -> Result<()> {
    for (i, transfer) in decoded.transfers.iter().enumerate() {
        // An ERC-4626 Deposit/Withdraw is context for a share movement that
        // the vault's own Transfer log already records; storing both would
        // count the same movement twice.
        if matches!(
            transfer.kind,
            crate::decode::TransferKind::VaultDeposit
                | crate::decode::TransferKind::VaultWithdraw
        ) {
            continue;
        }
        stats.transfers += 1;
        insert_transfer(tx, instance_id, log, ctx, transfer, i as i32).await?;
        if matches!(transfer.standard, Standard::Erc721) {
            insert_nft_ownership(
                tx,
                instance_id,
                log,
                ctx,
                transfer,
                i as i32,
                decoded.consecutive_range,
            )
            .await?;
        }
    }
    for approval in &decoded.approvals {
        insert_approval(tx, instance_id, log, ctx, approval).await?;
    }
    for op in &decoded.user_ops {
        sqlx::query(
            "INSERT INTO user_operations
             (instance_id, entry_point, user_op_hash, sender, nonce, paymaster, success,
              actual_gas_cost, actual_gas_used, bundle_tx, block_number, block_hash, log_index,
              canonical, raw)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,true,$14)
             ON CONFLICT (instance_id, entry_point, user_op_hash, block_hash) DO UPDATE SET
               canonical = true, success = EXCLUDED.success",
        )
        .bind(instance_id)
        .bind(op.entry_point.as_slice())
        .bind(op.user_op_hash.as_slice())
        .bind(op.sender.map(|a| a.as_slice().to_vec()))
        .bind(u256_to_dec(op.nonce))
        .bind(op.paymaster.map(|a| a.as_slice().to_vec()))
        .bind(op.success)
        .bind(u256_to_dec(op.actual_gas_cost))
        .bind(u256_to_dec(op.actual_gas_used))
        .bind(ctx.tx_hash.as_slice())
        .bind(ctx.block_number as i64)
        .bind(ctx.block_hash.as_slice())
        .bind(log.log_index as i32)
        .bind(&log.raw)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn insert_transfer(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    log: &crate::types::LogData,
    ctx: &LogContext,
    transfer: &Transfer,
    element: i32,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO token_transfers
         (instance_id, token, standard, from_addr, to_addr, amount, token_id, operator,
          batch_index, kind, tx_hash, block_hash, block_number, log_index, canonical)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,true)
         ON CONFLICT (instance_id, block_hash, tx_hash, log_index, batch_index) DO UPDATE SET
           amount = EXCLUDED.amount, standard = EXCLUDED.standard, canonical = true",
    )
    .bind(instance_id)
    .bind(transfer.token.as_slice())
    .bind(transfer.standard.as_str())
    .bind(transfer.from.map(|a| a.as_slice().to_vec()))
    .bind(transfer.to.map(|a| a.as_slice().to_vec()))
    .bind(u256_to_dec(transfer.amount))
    .bind(transfer.token_id.map(u256_to_dec))
    .bind(transfer.operator.map(|a| a.as_slice().to_vec()))
    .bind(element)
    .bind(transfer.kind.as_str())
    .bind(ctx.tx_hash.as_slice())
    .bind(ctx.block_hash.as_slice())
    .bind(ctx.block_number as i64)
    .bind(log.log_index as i32)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_approval(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    log: &crate::types::LogData,
    ctx: &LogContext,
    approval: &Approval,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO token_approvals
         (instance_id, token, standard, kind, owner, spender, operator, amount, approved,
          token_id, deadline, tx_hash, block_hash, block_number, log_index, canonical)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,true)
         ON CONFLICT DO NOTHING",
    )
    .bind(instance_id)
    .bind(approval.token.as_slice())
    .bind(approval.standard.as_str())
    .bind(approval.kind.as_str())
    .bind(approval.owner.map(|a| a.as_slice().to_vec()))
    .bind(approval.spender.map(|a| a.as_slice().to_vec()))
    .bind(approval.operator.map(|a| a.as_slice().to_vec()))
    .bind(approval.amount.map(u256_to_dec))
    .bind(approval.approved)
    .bind(approval.token_id.map(u256_to_dec))
    .bind(approval.deadline.map(u256_to_dec))
    .bind(ctx.tx_hash.as_slice())
    .bind(ctx.block_hash.as_slice())
    .bind(ctx.block_number as i64)
    .bind(log.log_index as i32)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_nft_ownership(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    log: &crate::types::LogData,
    ctx: &LogContext,
    transfer: &Transfer,
    element: i32,
    range: Option<(U256, U256)>,
) -> Result<()> {
    let Some(owner) = transfer.to.or(transfer.from) else { return Ok(()) };
    // Burn has no new owner: keep the event for the history, the token is
    // unowned after it.
    let owned = transfer.to.is_some();
    let (range_start, range_end) = match (&range, transfer.token_id) {
        (Some((a, b)), Some(id)) if *a == id => (*a, *b),
        (_, Some(id)) => (id, id),
        (_, None) => return Ok(()),
    };
    if !owned && range.is_some() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO nft_ownership
         (instance_id, token, token_id, standard, owner, amount, range_start, range_end,
          block_number, tx_index, log_index, batch_index, tx_hash, block_hash, canonical)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,true)
         ON CONFLICT (instance_id, block_hash, tx_hash, log_index, batch_index, token_id)
         DO UPDATE SET owner = EXCLUDED.owner, amount = EXCLUDED.amount, canonical = true",
    )
    .bind(instance_id)
    .bind(transfer.token.as_slice())
    .bind(u256_to_dec(range_start))
    .bind(transfer.standard.as_str())
    .bind(owner.as_slice())
    .bind(u256_to_dec(transfer.amount))
    .bind(u256_to_dec(range_start))
    .bind(u256_to_dec(range_end))
    .bind(ctx.block_number as i64)
    .bind(ctx.tx_index as i32)
    .bind(log.log_index as i32)
    .bind(element)
    .bind(ctx.tx_hash.as_slice())
    .bind(ctx.block_hash.as_slice())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn upsert_address(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    address: &Address,
    block: u64,
    code_hash: Option<&B256>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO addresses (instance_id, address, first_seen_block, last_seen_block, code_hash)
         VALUES ($1,$2,$3,$3,$4)
         ON CONFLICT (instance_id, address) DO UPDATE SET
           last_seen_block = GREATEST(addresses.last_seen_block, EXCLUDED.last_seen_block),
           first_seen_block = LEAST(
             COALESCE(addresses.first_seen_block, EXCLUDED.first_seen_block),
             EXCLUDED.first_seen_block),
           code_hash = COALESCE(EXCLUDED.code_hash, addresses.code_hash)",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(block as i64)
    .bind(code_hash.map(|h| h.as_slice().to_vec()))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn upsert_contract_creation(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    address: &Address,
    creator: Option<&Address>,
    tx_hash: &B256,
    block: u64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO contracts
         (instance_id, address, creator, creation_tx_hash, creation_block)
         VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (instance_id, address) DO UPDATE SET
           creator = COALESCE(contracts.creator, EXCLUDED.creator),
           creation_tx_hash = COALESCE(contracts.creation_tx_hash, EXCLUDED.creation_tx_hash),
           creation_block = COALESCE(contracts.creation_block, EXCLUDED.creation_block)",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(creator.map(|a| a.as_slice().to_vec()))
    .bind(tx_hash.as_slice())
    .bind(block as i64)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn enqueue_job(
    tx: &mut Transaction<'_, Postgres>,
    instance_id: i64,
    kind: &str,
    block_number: u64,
    block_hash: &B256,
    tx_hash: Option<&B256>,
    payload: Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO index_jobs (instance_id, kind, block_number, block_hash, tx_hash, payload)
         VALUES ($1,$2,$3,$4,$5,$6)
         ON CONFLICT (instance_id, kind, block_hash, tx_hash, payload) DO NOTHING",
    )
    .bind(instance_id)
    .bind(kind)
    .bind(block_number as i64)
    .bind(block_hash.as_slice())
    .bind(tx_hash.map(|h| h.as_slice().to_vec()))
    .bind(payload)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Every table that carries its block's `canonical` flag and its `block_hash`
/// key. `orphan_block`, `reconcile_canonical`, the rollback paths and
/// `db::cleanup` walk the same list, so they cannot drift apart.
pub(crate) const DERIVED_TABLES: [&str; 9] = [
    "transactions",
    "receipts",
    "logs",
    "traces",
    "token_transfers",
    "token_approvals",
    "nft_ownership",
    "user_operations",
    "creation_attempts",
];

/// Repair the invariant that a derived row is canonical only when its block
/// is canonical. The ingest path already maintains it; this sweep also heals
/// any row left behind by an interrupted or racing write, so a query can never
/// see a canonical transfer from an orphaned block.
pub async fn reconcile_canonical(pool: &PgPool, instance_id: i64) -> Result<u64> {
    let mut total = 0u64;
    for table in DERIVED_TABLES {
        sqlx::query(&format!(
            "UPDATE {table} t SET canonical = false
             FROM blocks b
             WHERE b.instance_id = t.instance_id AND b.hash = t.block_hash
               AND b.instance_id = $1 AND t.canonical AND NOT b.canonical"
        ))
        .bind(instance_id)
        .execute(pool)
        .await?;
        total += 1;
    }
    Ok(total)
}

/// Mark a block and everything derived from it as non-canonical. Rows are kept
/// (a reorg is not a reason to lose history); queries restrict to canonical.
pub async fn orphan_block(pool: &PgPool, instance_id: i64, hash: &B256) -> Result<u64> {
    let mut tx = pool.begin().await?;
    match orphan_block_in(&mut tx, instance_id, hash).await? {
        Some(number) => {
            tx.commit().await?;
            Ok(number as u64)
        }
        // Nothing to orphan (already gone, or never stored): the caller decides
        // what an unknown block means for its checkpoint, so this is not an
        // error but it is also not a silent success.
        None => {
            tx.rollback().await?;
            Ok(0)
        }
    }
}

/// The body of `orphan_block`, inside a caller-owned transaction, so a
/// single-block orphaning can commit or fail as a whole.
async fn orphan_block_in(
    conn: &mut PgConnection,
    instance_id: i64,
    hash: &B256,
) -> Result<Option<i64>> {
    let row = sqlx::query("SELECT number FROM blocks WHERE instance_id = $1 AND hash = $2")
        .bind(instance_id)
        .bind(hash.as_slice())
        .fetch_optional(&mut *conn)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let number: i64 = row.get("number");

    // `blocks` keys a block by `hash`, and is partitioned by `number`; both are
    // part of the key, so the update names both. It also records *when* it was
    // orphaned: the retention policy (db::cleanup) needs a provable age, and
    // only this transition is it. The stamp is written only on a
    // canonical-to-orphan transition: a repeated orphaning keeps the first
    // stamp (a retry cannot push the retention clock forward and extend an
    // episode), and a row that is already non-canonical with no stamp — one
    // orphaned before migration 0004 — keeps its NULL. Its age is unknown, so
    // retention must never be able to date it with the moment of a retry. A
    // block that came back had its stamp cleared and starts a new episode.
    sqlx::query(
        "UPDATE blocks SET canonical = false,
                orphaned_at = CASE WHEN canonical THEN now() ELSE orphaned_at END
         WHERE instance_id = $1 AND number = $2 AND hash = $3",
    )
    .bind(instance_id)
    .bind(number)
    .bind(hash.as_slice())
    .execute(&mut *conn)
    .await?;

    // Every derived table has its own `block_hash` column, which is the key its
    // rows are addressed by.
    for table in DERIVED_TABLES {
        sqlx::query(&format!(
            "UPDATE {table} SET canonical = false WHERE instance_id = $1 AND block_hash = $2"
        ))
        .bind(instance_id)
        .bind(hash.as_slice())
        .execute(&mut *conn)
        .await?;
    }
    // The block's durable queue goes with it; the caller moves the checkpoint.
    sqlx::query("DELETE FROM index_jobs WHERE instance_id = $1 AND block_hash = $2")
        .bind(instance_id)
        .bind(hash.as_slice())
        .execute(&mut *conn)
        .await?;

    Ok(Some(number))
}

/// Take the same block locks as the workers before changing derived rows.
/// A worker already committing finishes first. A later worker observes the
/// updated canonical flag. Count in SQL to keep the result size constant.
async fn lock_branch(conn: &mut PgConnection, instance_id: i64, above: i64) -> Result<()> {
    sqlx::query(
        "SELECT count(*) FROM (
           SELECT 1 FROM blocks WHERE instance_id=$1 AND number>$2 AND canonical FOR UPDATE
         ) AS branch",
    )
    .bind(instance_id)
    .bind(above)
    .execute(conn)
    .await?;
    Ok(())
}

/// The beyond-window fallback: no stored canonical block matches the node
/// inside the reorg window, so where the chains part is not provable. Every
/// canonical block becomes non-canonical, and only once that has succeeded is
/// the checkpoint dropped, so a failure here can never leave a checkpoint that
/// still claims the old branch. The caller re-indexes from the instance's start
/// block. Returns the number of blocks that were orphaned.
///
/// Everything is one set-based transaction: the previous per-block loop issued
/// a dozen statements per block, which is over a million statements for a
/// 100,000-block history. One statement per table, each scoped to this
/// instance, has the same effect and the same atomicity.
pub async fn restart_from_start_block(pool: &PgPool, instance_id: i64) -> Result<u64> {
    let mut tx = pool.begin().await?;
    lock_branch(&mut tx, instance_id, -1).await?;
    // Derived rows first, while the blocks they hang from are still canonical:
    // the join reads one state for the whole table.
    for table in DERIVED_TABLES {
        sqlx::query(&format!(
            "UPDATE {table} t SET canonical = false
             FROM blocks b
             WHERE b.instance_id = t.instance_id AND b.hash = t.block_hash
               AND b.instance_id = $1 AND b.canonical AND t.canonical"
        ))
        .bind(instance_id)
        .execute(&mut *tx)
        .await?;
    }
    // The block's durable queue belongs to the block, not to the height: it
    // goes with it. A cached balance is keyed by the block hash and is a hit
    // only for that hash, so it stays harmless and can be reused if the block
    // returns to the canonical chain.
    sqlx::query(
        "DELETE FROM index_jobs j USING blocks b
         WHERE b.instance_id = j.instance_id AND b.hash = j.block_hash
           AND b.instance_id = $1 AND b.canonical",
    )
    .bind(instance_id)
    .execute(&mut *tx)
    .await?;
    let orphaned = sqlx::query(
        "UPDATE blocks SET canonical = false,
                orphaned_at = CASE WHEN canonical THEN now() ELSE orphaned_at END
         WHERE instance_id = $1 AND canonical",
    )
    .bind(instance_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    sqlx::query("DELETE FROM indexer_checkpoints WHERE instance_id = $1")
        .bind(instance_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(orphaned)
}

/// Move the canonical chain back to `ancestor` in one transaction: every
/// canonical block above it becomes an orphan (with the same stamp rule as
/// `orphan_block`), its derived rows and queued jobs follow, and the durable
/// checkpoint is written to the ancestor before the transaction commits.
///
/// The whole rollback is one transaction on purpose. A per-block loop that
/// committed each orphaning separately could leave a checkpoint naming a block
/// that was already an orphan if it failed or was cancelled halfway; a restart
/// would then have to repair the mismatch. Here a failure rolls the branch and
/// the checkpoint back together, and the caller simply retries.
pub async fn rollback_above(pool: &PgPool, instance_id: i64, ancestor: u64) -> Result<u64> {
    let mut tx = pool.begin().await?;
    let ancestor_hash: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT hash FROM blocks WHERE instance_id = $1 AND number = $2 AND canonical",
    )
    .bind(instance_id)
    .bind(ancestor as i64)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(ancestor_hash) = ancestor_hash else {
        anyhow::bail!("common ancestor {ancestor} is not a stored canonical block");
    };

    lock_branch(&mut tx, instance_id, ancestor as i64).await?;
    for table in DERIVED_TABLES {
        sqlx::query(&format!(
            "UPDATE {table} t SET canonical = false
             FROM blocks b
             WHERE b.instance_id = t.instance_id AND b.hash = t.block_hash
               AND b.instance_id = $1 AND b.canonical AND b.number > $2 AND t.canonical"
        ))
        .bind(instance_id)
        .bind(ancestor as i64)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM index_jobs j USING blocks b
         WHERE b.instance_id = j.instance_id AND b.hash = j.block_hash
           AND b.instance_id = $1 AND b.canonical AND b.number > $2",
    )
    .bind(instance_id)
    .bind(ancestor as i64)
    .execute(&mut *tx)
    .await?;
    let orphaned = sqlx::query(
        "UPDATE blocks SET canonical = false,
                orphaned_at = CASE WHEN canonical THEN now() ELSE orphaned_at END
         WHERE instance_id = $1 AND canonical AND number > $2",
    )
    .bind(instance_id)
    .bind(ancestor as i64)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    sqlx::query(
        "INSERT INTO indexer_checkpoints (instance_id, name, block_number, block_hash, updated_at)
         VALUES ($1,'head',$2,$3,now())
         ON CONFLICT (instance_id, name) DO UPDATE SET
           block_number = EXCLUDED.block_number, block_hash = EXCLUDED.block_hash,
           updated_at = now()",
    )
    .bind(instance_id)
    .bind(ancestor as i64)
    .bind(&ancestor_hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(orphaned)
}

pub async fn set_checkpoint(
    pool: &PgPool,
    instance_id: i64,
    name: &str,
    number: u64,
    hash: &B256,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO indexer_checkpoints (instance_id, name, block_number, block_hash, updated_at)
         VALUES ($1,$2,$3,$4,now())
         ON CONFLICT (instance_id, name) DO UPDATE SET
           block_number = EXCLUDED.block_number, block_hash = EXCLUDED.block_hash,
           updated_at = now()",
    )
    .bind(instance_id)
    .bind(name)
    .bind(number as i64)
    .bind(hash.as_slice())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn checkpoint(pool: &PgPool, instance_id: i64, name: &str) -> Result<Option<(u64, B256)>> {
    let row = sqlx::query(
        "SELECT block_number, block_hash FROM indexer_checkpoints
         WHERE instance_id = $1 AND name = $2",
    )
    .bind(instance_id)
    .bind(name)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| {
        (
            r.get::<i64, _>("block_number") as u64,
            B256::from_slice(&r.get::<Vec<u8>, _>("block_hash")),
        )
    }))
}

/// Fetch the canonical hash of a stored block number, or None.
pub async fn canonical_hash_at(
    pool: &PgPool,
    instance_id: i64,
    number: u64,
) -> Result<Option<B256>> {
    let row = sqlx::query(
        "SELECT hash FROM blocks WHERE instance_id = $1 AND number = $2 AND canonical",
    )
    .bind(instance_id)
    .bind(number as i64)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| B256::from_slice(&r.get::<Vec<u8>, _>("hash"))))
}

/// Record an enrichment step. A job succeeds only if the source block is still
/// canonical; otherwise the result is dropped.
/// True when the block is stored but no longer canonical. A re-canonicalisation
/// of such a block must be confirmed against the node first.
pub async fn block_is_orphaned(
    pool: &PgPool,
    instance_id: i64,
    block_hash: &B256,
) -> Result<bool> {
    let row = sqlx::query(
        "SELECT canonical FROM blocks WHERE instance_id = $1 AND hash = $2",
    )
    .bind(instance_id)
    .bind(block_hash.as_slice())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| !r.get::<bool, _>("canonical")).unwrap_or(false))
}

pub async fn block_is_canonical(
    pool: &PgPool,
    instance_id: i64,
    block_hash: &B256,
) -> Result<bool> {
    let row = sqlx::query(
        "SELECT canonical FROM blocks WHERE instance_id = $1 AND hash = $2",
    )
    .bind(instance_id)
    .bind(block_hash.as_slice())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| r.get::<bool, _>("canonical")).unwrap_or(false))
}

pub async fn u256_from_dec_column(v: &bigdecimal::BigDecimal) -> U256 {
    dec_to_u256(v).unwrap_or(U256::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_raw_keeps_everything_but_the_transaction_bodies() {
        let raw = json!({
            "number": "0x10",
            "hash": "0xabc",
            "withdrawals": [{"index": "0x1", "amount": "0x0"}],
            "transactions": [
                {"hash": "0xtx1", "input": "0xdeadbeef", "from": "0xA"},
                {"hash": "0xtx2", "input": "0x", "from": "0xB"}
            ]
        });
        let slim = slim_block_raw(&raw);
        // The bodies are gone; only the hashes remain, in order.
        assert_eq!(
            slim["transactions"],
            json!(["0xtx1", "0xtx2"]),
            "transactions must degrade to their hashes, in order"
        );
        // Everything else is verbatim.
        assert_eq!(slim["withdrawals"], raw["withdrawals"]);
        assert_eq!(slim["number"], raw["number"]);
        assert_eq!(slim["hash"], raw["hash"]);
        // The input copy in memory is untouched: only storage is slimmed.
        assert_eq!(raw["transactions"][0]["input"], json!("0xdeadbeef"));
    }

    #[test]
    fn a_block_without_transactions_is_stored_verbatim() {
        let raw = json!({"number": "0x0", "hash": "0xgenesis"});
        assert_eq!(slim_block_raw(&raw), raw);
    }
}
