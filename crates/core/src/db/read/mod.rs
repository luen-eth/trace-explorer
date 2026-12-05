use alloy_primitives::{Address, B256};
use anyhow::Result;
use bigdecimal::BigDecimal;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use crate::db::{chain, ingest};
use crate::util::*;

pub mod address;
pub mod tokens;

pub(crate) fn addr(b: &[u8]) -> Value {
    util_addr(b)
}

pub(crate) fn util_addr(b: &[u8]) -> Value {
    if b.len() == 20 {
        Value::String(alloy_primitives::Address::from_slice(b).to_checksum(None))
    } else {
        Value::Null
    }
}

pub(crate) fn hashv(b: &[u8]) -> Value {
    if b.len() == 32 {
        Value::String(format!("0x{}", hex::encode(b)))
    } else {
        Value::Null
    }
}

pub(crate) fn hashv_opt(b: Option<&[u8]>) -> Value {
    b.map(hashv).unwrap_or(Value::Null)
}

pub(crate) fn addr_opt(b: Option<&[u8]>) -> Value {
    b.map(util_addr).unwrap_or(Value::Null)
}

pub(crate) fn dec(v: Option<&BigDecimal>) -> Value {
    match v {
        Some(d) => Value::String(crate::util::plain_dec(d)),
        None => Value::Null,
    }
}

pub(crate) fn dec_hex(v: Option<&BigDecimal>) -> Value {
    match v.and_then(|d| dec_to_u256(d).ok()) {
        Some(u) => Value::String(format!("0x{u:x}")),
        None => Value::Null,
    }
}

pub(crate) fn bytes_str(v: Option<&Vec<u8>>) -> Value {
    match v {
        Some(b) => Value::String(format!("0x{}", hex::encode(b))),
        None => Value::Null,
    }
}

fn opt_dec(row: &sqlx::postgres::PgRow, column: &str) -> Option<BigDecimal> {
    row.try_get::<Option<BigDecimal>, _>(column).ok().flatten()
}

pub fn cursor_of(block: i64, index: i64) -> String {
    format!("{block}:{index}")
}

pub fn parse_cursor(cursor: &str) -> Option<(i64, i64)> {
    let (a, b) = cursor.split_once(':')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

pub async fn list_blocks(
    pool: &PgPool,
    instance_id: i64,
    limit: i64,
    cursor: Option<i64>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT number, hash, parent_hash, timestamp, tx_count, gas_used, gas_limit, base_fee, miner, canonical
         FROM blocks
         WHERE instance_id = $1 AND canonical AND ($2::bigint IS NULL OR number < $2)
         ORDER BY number DESC LIMIT $3",
    )
    .bind(instance_id)
    .bind(cursor)
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;

    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|r| {
            let ts: i64 = r.get("timestamp");
            json!({
                "number": r.get::<i64, _>("number"),
                "hash": hashv(&r.get::<Vec<u8>, _>("hash")),
                "parent_hash": hashv_opt(r.try_get::<Option<Vec<u8>>, _>("parent_hash").ok().flatten().as_deref()),
                "timestamp": ts,
                "iso": ts_to_rfc3339(ts),
                "tx_count": r.get::<i32, _>("tx_count"),
                "gas_used": dec(opt_dec(r, "gas_used").as_ref()),
                "gas_limit": dec(opt_dec(r, "gas_limit").as_ref()),
                "base_fee": dec(opt_dec(r, "base_fee").as_ref()),
                "miner": addr_opt(r.try_get::<Option<Vec<u8>>, _>("miner").ok().flatten().as_deref()),
                "canonical": r.get::<bool, _>("canonical"),
            })
        })
        .collect();

    let next_cursor = items.last().and_then(|v| v.get("number")).and_then(|n| n.as_i64());
    Ok(json!({
        "items": items,
        "next_cursor": next_cursor.map(|n| n.to_string()).filter(|_| has_more),
        "has_more": has_more,
    }))
}

pub async fn block_detail(
    pool: &PgPool,
    instance_id: i64,
    number: Option<i64>,
    hash: Option<&B256>,
) -> Result<Option<Value>> {
    let row = sqlx::query(
        "SELECT * FROM blocks WHERE instance_id = $1 AND canonical
         AND (($2::bigint IS NOT NULL AND number = $2) OR ($3::bytea IS NOT NULL AND hash = $3))
         LIMIT 1",
    )
    .bind(instance_id)
    .bind(number)
    .bind(hash.map(|h| h.as_slice().to_vec()))
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };

    let ts: i64 = r.get("timestamp");
    let n: i64 = r.get("number");
    let base_fee = opt_dec(&r, "base_fee");
    let gas_used = opt_dec(&r, "gas_used");
    // Burnt fee = gasUsed × baseFee; tips = Σ gasUsed × (effective − base).
    let burnt_fees = match (&gas_used, &base_fee) {
        (Some(g), Some(b)) => Some(g * b),
        _ => None,
    };
    let tips = match &base_fee {
        Some(base) => sqlx::query_scalar::<_, Option<BigDecimal>>(
            "SELECT SUM(t.gas_used * GREATEST(t.effective_gas_price - $3, 0))
             FROM transactions t
             WHERE t.instance_id=$1 AND t.block_number=$2 AND t.canonical
               AND t.gas_used IS NOT NULL AND t.effective_gas_price IS NOT NULL",
        )
        .bind(instance_id)
        .bind(n)
        .bind(base)
        .fetch_optional(pool)
        .await?
        .flatten(),
        None => None,
    };
    // Withdrawals are only in post-Shanghai blocks; they are read from the
    // verbatim block payload, so no re-index is needed for them.
    let withdrawals = r
        .get::<Value, _>("raw")
        .get("withdrawals")
        .and_then(|w| w.as_array())
        .cloned()
        .unwrap_or_default();
    let withdrawal_count = withdrawals.len() as i64;
    let withdrawal_total: BigDecimal = withdrawals.iter().fold(BigDecimal::from(0), |acc, w| {
        let amount = w.get("amount").and_then(crate::util::hex_u256).unwrap_or(alloy_primitives::U256::ZERO);
        acc + crate::util::u256_to_dec(amount)
    });
    let total_fees = match (&tips, &burnt_fees) {
        (Some(t), Some(b)) => Some(t + b),
        _ => None,
    };
    let internal_tx_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM traces WHERE instance_id=$1 AND block_number=$2
         AND canonical AND NOT top_level",
    )
    .bind(instance_id)
    .bind(n)
    .fetch_one(pool)
    .await?;
    let miner_label: Option<String> = match r.try_get::<Option<Vec<u8>>, _>("miner").ok().flatten() {
        Some(m) => sqlx::query_scalar("SELECT label FROM address_labels WHERE address=$1")
            .bind(m)
            .fetch_optional(pool)
            .await?
            .flatten(),
        None => None,
    };
    let approval_counts = sqlx::query(
        "SELECT tx_hash, count(*) AS n FROM token_approvals
         WHERE instance_id=$1 AND block_hash=$2 AND canonical GROUP BY tx_hash",
    )
    .bind(instance_id)
    .bind(r.get::<Vec<u8>, _>("hash"))
    .fetch_all(pool)
    .await?;
    let mut approvals_by_tx: std::collections::HashMap<Vec<u8>, i64> = Default::default();
    for row in &approval_counts {
        approvals_by_tx.insert(row.get::<Vec<u8>, _>("tx_hash"), row.get::<i64, _>("n"));
    }
    let gas_used_pct = match (&gas_used, &opt_dec(&r, "gas_limit")) {
        (Some(g), Some(l)) if l > &BigDecimal::from(0) => Some(g / l * BigDecimal::from(100)),
        _ => None,
    };
    let gas_target_pct = match (&gas_used, &opt_dec(&r, "gas_limit")) {
        (Some(g), Some(l)) if l > &BigDecimal::from(0) => {
            Some(g / (l / BigDecimal::from(2)) * BigDecimal::from(100))
        }
        _ => None,
    };
    let action_row = sqlx::query(
        "SELECT
           count(*) FILTER (WHERE created_contract IS NOT NULL) AS creations,
           count(*) FILTER (WHERE value > 0) AS eth_transfers,
           count(*) FILTER (WHERE status = 0) AS failed
         FROM transactions WHERE instance_id=$1 AND block_number=$2 AND canonical",
    )
    .bind(instance_id)
    .bind(n)
    .fetch_one(pool)
    .await?;
    let token_transfer_count: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT tx_hash) FROM token_transfers
         WHERE instance_id=$1 AND block_hash=$2 AND canonical",
    )
    .bind(instance_id)
    .bind(r.get::<Vec<u8>, _>("hash"))
    .fetch_one(pool)
    .await?;
    let approval_count: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT tx_hash) FROM token_approvals
         WHERE instance_id=$1 AND block_hash=$2 AND canonical",
    )
    .bind(instance_id)
    .bind(r.get::<Vec<u8>, _>("hash"))
    .fetch_one(pool)
    .await?;

    let block = json!({
        "number": r.get::<i64, _>("number"),
        "hash": hashv(&r.get::<Vec<u8>, _>("hash")),
        "parent_hash": hashv(&r.get::<Vec<u8>, _>("parent_hash")),
        "timestamp": ts,
        "iso": ts_to_rfc3339(ts),
        "miner": addr_opt(r.try_get::<Option<Vec<u8>>, _>("miner").ok().flatten().as_deref()),
        "gas_limit": dec(opt_dec(&r, "gas_limit").as_ref()),
        "gas_used": dec(opt_dec(&r, "gas_used").as_ref()),
        "base_fee": dec(opt_dec(&r, "base_fee").as_ref()),
        "difficulty": dec(opt_dec(&r, "difficulty").as_ref()),
        "total_difficulty": dec(opt_dec(&r, "total_difficulty").as_ref()),
        "size": dec(opt_dec(&r, "size").as_ref()),
        "state_root": bytes_str(r.try_get::<Option<Vec<u8>>, _>("state_root").ok().flatten().as_ref()),
        "transactions_root": bytes_str(r.try_get::<Option<Vec<u8>>, _>("transactions_root").ok().flatten().as_ref()),
        "receipts_root": bytes_str(r.try_get::<Option<Vec<u8>>, _>("receipts_root").ok().flatten().as_ref()),
        "logs_bloom": bytes_str(r.try_get::<Option<Vec<u8>>, _>("logs_bloom").ok().flatten().as_ref()),
        "extra_data": bytes_str(r.try_get::<Option<Vec<u8>>, _>("extra_data").ok().flatten().as_ref()),
        "mix_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("mix_hash").ok().flatten().as_ref()),
        "nonce": bytes_str(r.try_get::<Option<Vec<u8>>, _>("block_nonce").ok().flatten().as_ref()),
        "sha3_uncles": bytes_str(r.try_get::<Option<Vec<u8>>, _>("sha3_uncles").ok().flatten().as_ref()),
        "blob_gas_used": dec(opt_dec(&r, "blob_gas_used").as_ref()),
        "excess_blob_gas": dec(opt_dec(&r, "excess_blob_gas").as_ref()),
        "withdrawals_root": bytes_str(r.try_get::<Option<Vec<u8>>, _>("withdrawals_root").ok().flatten().as_ref()),
        "tx_count": r.get::<i32, _>("tx_count"),
        "miner_label": miner_label,
        "gas_used_pct": dec(gas_used_pct.as_ref()),
        "gas_target_pct": dec(gas_target_pct.as_ref()),
        "canonical": r.get::<bool, _>("canonical"),
        "burnt_fees": dec(burnt_fees.as_ref()),
        "tips": dec(tips.as_ref()),
        "total_fees": dec(total_fees.as_ref()),
        "withdrawal_count": withdrawal_count,
        "withdrawal_total": dec(Some(&withdrawal_total)),
        "internal_tx_count": internal_tx_count,
        "actions": {
            "eth_transfer": action_row.get::<i64, _>("eth_transfers"),
            "token_transfer": token_transfer_count,
            "token_approval": approval_count,
            "contract_creation": action_row.get::<i64, _>("creations"),
            "failed": action_row.get::<i64, _>("failed"),
        },
        "finality": {
            "status": "not_available",
            "reason": "the node does not expose safe/finalized as real finality; no finalized badge is shown",
        },
        "raw": r.get::<Value, _>("raw"),
    });

    let txs = sqlx::query(
        "SELECT hash, from_addr, to_addr, value, tx_type, status, fee, tx_index,
                created_contract, selector, input_len
         FROM transactions WHERE instance_id = $1 AND block_number = $2 AND canonical
         ORDER BY tx_index",
    )
    .bind(instance_id)
    .bind(r.get::<i64, _>("number"))
    .fetch_all(pool)
    .await?;
    let transfer_counts = sqlx::query(
        "SELECT tx_hash, count(*) AS n FROM token_transfers
         WHERE instance_id=$1 AND block_hash=$2 AND canonical GROUP BY tx_hash",
    )
    .bind(instance_id)
    .bind(r.get::<Vec<u8>, _>("hash"))
    .fetch_all(pool)
    .await?;
    let mut transfer_counts_by_tx: std::collections::HashMap<Vec<u8>, i64> = Default::default();
    for row in &transfer_counts {
        transfer_counts_by_tx.insert(row.get::<Vec<u8>, _>("tx_hash"), row.get::<i64, _>("n"));
    }

    let txs: Vec<Value> = txs
        .iter()
        .map(|t| {
            json!({
                "hash": hashv(&t.get::<Vec<u8>, _>("hash")),
                "from": addr(&t.get::<Vec<u8>, _>("from_addr")),
                "to": addr_opt(t.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "created_contract": addr_opt(t.try_get::<Option<Vec<u8>>, _>("created_contract").ok().flatten().as_deref()),
                "value": dec(opt_dec(t, "value").as_ref()),
                "type": t.try_get::<Option<i16>, _>("tx_type").ok().flatten(),
                "status": t.try_get::<Option<i16>, _>("status").ok().flatten(),
                "fee": dec(opt_dec(t, "fee").as_ref()),
                "tx_index": t.get::<i32, _>("tx_index"),
                // An empty input is a plain value transfer; anything else is
                // only named when its selector is known, never guessed.
                "method": if t.try_get::<i32, _>("input_len").unwrap_or(0) == 0 {
                    Some("transfer")
                } else {
                    t.try_get::<Option<Vec<u8>>, _>("selector").ok().flatten()
                        .filter(|s| s.len() == 4)
                        .and_then(|s| crate::decode::signatures::describe_selector([s[0], s[1], s[2], s[3]]))
                        .map(|e| e.name)
                },
                "action": action_of(t, &transfer_counts_by_tx, &approvals_by_tx),
                "token_transfer_count": transfer_counts_by_tx
                    .get(&t.get::<Vec<u8>, _>("hash"))
                    .copied()
                    .unwrap_or(0),
            })
        })
        .collect();

    let n: i64 = r.get("number");
    let prev = sqlx::query(
        "SELECT number, hash FROM blocks WHERE instance_id = $1 AND canonical AND number = $2",
    )
    .bind(instance_id)
    .bind(n - 1)
    .fetch_optional(pool)
    .await?;
    let next = sqlx::query(
        "SELECT number, hash FROM blocks WHERE instance_id = $1 AND canonical AND number = $2",
    )
    .bind(instance_id)
    .bind(n + 1)
    .fetch_optional(pool)
    .await?;
    let neighbor = |row: Option<sqlx::postgres::PgRow>| {
        row.map(|r| {
            json!({"number": r.get::<i64, _>("number"), "hash": hashv(&r.get::<Vec<u8>, _>("hash"))})
        })
        .unwrap_or(Value::Null)
    };

    Ok(Some(json!({
        "block": block,
        "transactions": txs,
        "neighbors": {"prev": neighbor(prev), "next": neighbor(next)},
    })))
}

pub async fn list_transactions(
    pool: &PgPool,
    instance_id: i64,
    limit: i64,
    cursor: Option<(i64, i64)>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT t.hash, t.block_number, t.block_hash, t.tx_index, t.from_addr, t.to_addr,
                t.created_contract, t.value, t.tx_type, t.status, t.fee, t.canonical,
                b.timestamp AS block_timestamp
         FROM transactions t
         LEFT JOIN blocks b
           ON b.instance_id = t.instance_id AND b.hash = t.block_hash
         WHERE t.instance_id = $1 AND t.canonical
           AND ($2::bigint IS NULL OR (block_number, tx_index) < ($2, $3))
         ORDER BY block_number DESC, tx_index DESC LIMIT $4",
    )
    .bind(instance_id)
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|t| {
            json!({
                "hash": hashv(&t.get::<Vec<u8>, _>("hash")),
                "block_number": t.get::<i64, _>("block_number"),
                "block_hash": hashv(&t.get::<Vec<u8>, _>("block_hash")),
                "tx_index": t.get::<i32, _>("tx_index"),
                "from": addr(&t.get::<Vec<u8>, _>("from_addr")),
                "to": addr_opt(t.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "created_contract": addr_opt(t.try_get::<Option<Vec<u8>>, _>("created_contract").ok().flatten().as_deref()),
                "value": dec(opt_dec(t, "value").as_ref()),
                "type": t.try_get::<Option<i16>, _>("tx_type").ok().flatten(),
                "status": t.try_get::<Option<i16>, _>("status").ok().flatten(),
                "fee": dec(opt_dec(t, "fee").as_ref()),
                "timestamp": t.try_get::<Option<i64>, _>("block_timestamp").ok().flatten(),
                "iso": t.try_get::<Option<i64>, _>("block_timestamp").ok().flatten().map(ts_to_rfc3339),
            })
        })
        .collect();
    let next_cursor = if has_more {
        items.last().map(|v| {
            cursor_of(
                v.get("block_number").and_then(|n| n.as_i64()).unwrap_or(0),
                v.get("tx_index").and_then(|n| n.as_i64()).unwrap_or(0),
            )
        })
    } else {
        None
    };
    Ok(json!({"items": items, "next_cursor": next_cursor, "has_more": has_more}))
}

pub async fn tx_detail(pool: &PgPool, instance_id: i64, hash: &B256) -> Result<Option<Value>> {
    let row = sqlx::query(
        "SELECT * FROM transactions WHERE instance_id = $1 AND hash = $2
         ORDER BY canonical DESC, block_number DESC LIMIT 1",
    )
    .bind(instance_id)
    .bind(hash.as_slice())
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let method = r
        .try_get::<Option<Vec<u8>>, _>("selector")
        .ok()
        .flatten()
        .filter(|s| s.len() == 4)
        .and_then(|s| crate::decode::signatures::describe_selector([s[0], s[1], s[2], s[3]]))
        .map(|e| {
            json!({
                "name": e.name,
                "signature": e.signature,
                "note": e.note,
            })
        })
        .unwrap_or(Value::Null);
    let block_number: i64 = r.get("block_number");
    let block_hash: Vec<u8> = r.get("block_hash");

    let receipt = sqlx::query(
        "SELECT status, gas_used, effective_gas_price, contract_address, logs_bloom, raw
         FROM receipts WHERE instance_id = $1 AND tx_hash = $2 AND block_hash = $3",
    )
    .bind(instance_id)
    .bind(hash.as_slice())
    .bind(&block_hash)
    .fetch_optional(pool)
    .await?;

    let occurrence_rows = sqlx::query(
        "SELECT block_number, block_hash, canonical FROM transactions
         WHERE instance_id = $1 AND hash = $2 ORDER BY block_number DESC",
    )
    .bind(instance_id)
    .bind(hash.as_slice())
    .fetch_all(pool)
    .await?;
    let occurrences: Vec<Value> = occurrence_rows
        .iter()
        .map(|o| {
            json!({
                "block_number": o.get::<i64, _>("block_number"),
                "block_hash": hashv(&o.get::<Vec<u8>, _>("block_hash")),
                "canonical": o.get::<bool, _>("canonical"),
            })
        })
        .collect();

    // logs.raw is gone (roadmap #10): the LogData this view needs is rebuilt
    // from the typed columns, which hold every field the payload had — four
    // topic slots are the Solidity cap (topic0 plus three indexed
    // parameters), and topic_count says if a log ever exceeded them.
    let log_rows = sqlx::query(
        "SELECT log_index, tx_index, address, topic0, topic1, topic2, topic3, topic_count, data,
                tx_hash, block_hash, block_number, removed
         FROM logs WHERE instance_id = $1 AND tx_hash = $2 AND block_hash = $3
         ORDER BY log_index",
    )
    .bind(instance_id)
    .bind(hash.as_slice())
    .bind(&block_hash)
    .fetch_all(pool)
    .await?;

    let topic_of = |l: &sqlx::postgres::PgRow, name: &str| -> Option<B256> {
        l.try_get::<Option<Vec<u8>>, _>(name)
            .ok()
            .flatten()
            .and_then(|t| B256::try_from(t.as_slice()).ok())
    };
    let log_values: Vec<crate::types::LogData> = log_rows
        .iter()
        .map(|l| crate::types::LogData {
            address: Address::from_slice(&l.get::<Vec<u8>, _>("address")),
            topics: ["topic0", "topic1", "topic2", "topic3"]
                .iter()
                .filter_map(|name| topic_of(l, name))
                .collect(),
            data: l.get::<Vec<u8>, _>("data"),
            log_index: l.get::<i32, _>("log_index") as u32,
            tx_index: l.get::<i32, _>("tx_index") as u32,
            tx_hash: B256::from_slice(&l.get::<Vec<u8>, _>("tx_hash")),
            block_hash: B256::from_slice(&l.get::<Vec<u8>, _>("block_hash")),
            block_number: l.get::<i64, _>("block_number") as u64,
            removed: l.get::<bool, _>("removed"),
            raw: Value::Null,
        })
        .collect();
    let hints = address::token_hints(pool, instance_id, &log_values).await?;
    let decoded_logs: Vec<Value> = log_values
        .iter()
        .map(|l| {
            let d = crate::decode::decode_log(l, &hints);
            let mut entry = json!({
                "log_index": l.log_index,
                "address": util_addr(l.address.as_slice()),
                "topics": l.topics.iter().map(|t| format!("0x{}", hex::encode(t.as_slice()))).collect::<Vec<_>>(),
                "data": format!("0x{}", hex::encode(&l.data)),
                "summary": d.summary,
                "standard": d.standard.map(|s| s.as_str()),
            });
            // A UserOperationEvent belongs to the registered entry point that
            // emitted it; the bundle tx is the link between the two.
            if !d.user_ops.is_empty() {
                entry["user_ops"] = Value::Array(
                    d.user_ops
                        .iter()
                        .map(|u| {
                            json!({
                                "entry_point": util_addr(u.entry_point.as_slice()),
                                "user_op_hash": format!("0x{}", hex::encode(u.user_op_hash.as_slice())),
                                "sender": u.sender.map(|s| util_addr(s.as_slice())),
                                "paymaster": u.paymaster.map(|p| util_addr(p.as_slice())),
                                "nonce": u.nonce.to_string(),
                                "success": u.success,
                                "actual_gas_cost": u.actual_gas_cost.to_string(),
                                "actual_gas_used": u.actual_gas_used.to_string(),
                            })
                        })
                        .collect(),
                );
            }
            entry
        })
        .collect();

    let trace_result = crate::db::read::address::load_trace(
        pool,
        instance_id,
        hash,
        &B256::from_slice(&block_hash),
    )
    .await?;

    let transfer_rows = sqlx::query(
        "SELECT tt.standard, tt.kind, tt.token, tt.from_addr, tt.to_addr, tt.amount,
                tt.token_id, tt.operator, tt.batch_index, tt.log_index,
                tm.symbol, tm.name, tm.decimals
         FROM token_transfers tt
         LEFT JOIN LATERAL (
           SELECT t.symbol, t.name, t.decimals
           FROM token_contracts t
           WHERE t.instance_id = tt.instance_id AND t.address = tt.token
           ORDER BY (t.standard = tt.standard) DESC, t.decimals NULLS LAST,
                    t.detection_block DESC NULLS LAST
           LIMIT 1
         ) tm ON true
         WHERE tt.instance_id = $1 AND tt.tx_hash = $2 AND tt.block_hash = $3
         ORDER BY tt.log_index, tt.batch_index",
    )
    .bind(instance_id)
    .bind(hash.as_slice())
    .bind(&block_hash)
    .fetch_all(pool)
    .await?;
    let transfers: Vec<Value> = transfer_rows
        .iter()
        .map(|t| {
            json!({
                "standard": t.get::<String, _>("standard"),
                "kind": t.get::<String, _>("kind"),
                "token": addr(&t.get::<Vec<u8>, _>("token")),
                "from": addr_opt(t.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
                "to": addr_opt(t.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "amount": dec(opt_dec(t, "amount").as_ref()),
                "token_id": dec(opt_dec(t, "token_id").as_ref()),
                "operator": addr_opt(t.try_get::<Option<Vec<u8>>, _>("operator").ok().flatten().as_deref()),
                "batch_index": t.get::<i32, _>("batch_index"),
                "symbol": t.try_get::<Option<String>, _>("symbol").ok().flatten(),
                "name": t.try_get::<Option<String>, _>("name").ok().flatten(),
                "decimals": t.try_get::<Option<i32>, _>("decimals").ok().flatten(),
            })
        })
        .collect();

    // A log summary should read like the transfer row: the token's own unit,
    // not the raw base units. The row is the source of that metadata.
    let mut log_summaries: std::collections::HashMap<i32, String> = Default::default();
    for t in &transfer_rows {
        let idx: i32 = t.get("log_index");
        let amount: Option<BigDecimal> = opt_dec(t, "amount");
        let decimals: Option<i32> = t.try_get("decimals").ok().flatten();
        let symbol: Option<String> = t.try_get::<Option<String>, _>("symbol").ok().flatten();
        let name: Option<String> = t.try_get::<Option<String>, _>("name").ok().flatten();
        let standard: String = t.get("standard");
        if let (Some(amount), Some(decimals)) = (amount, decimals) {
            let unit = symbol.or(name).unwrap_or(standard);
            let side = |col: &str| -> String {
                t.try_get::<Option<Vec<u8>>, _>(col)
                    .ok()
                    .flatten()
                    .and_then(|a| crate::util::addr_opt_hex(Some(alloy_primitives::Address::from_slice(&a))))
                    .map(|a| format!("{}…{}", &a[..10], &a[a.len() - 4..]))
                    .unwrap_or_else(|| "—".to_string())
            };
            log_summaries.insert(
                idx,
                format!(
                    "{} {} {unit} {} → {}",
                    t.get::<String, _>("kind"),
                    crate::util::format_units(&amount, decimals as u32),
                    side("from_addr"),
                    side("to_addr")
                ),
            );
        }
    }
    let mut decoded_logs = decoded_logs;
    for row in decoded_logs.iter_mut() {
        if let Some(idx) = row.get("log_index").and_then(|v| v.as_i64()) {
            if let Some(summary) = log_summaries.get(&(idx as i32)) {
                if let Some(obj) = row.as_object_mut() {
                    obj.insert("summary".to_string(), Value::String(summary.clone()));
                }
            }
        }
    }

    let from_label = label_of(pool, Some(r.get::<Vec<u8>, _>("from_addr"))).await?;
    let to_label = label_of(
        pool,
        r.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten(),
    )
    .await?;

    let receipt_value = match &receipt {
        Some(r) => json!({
            "status": r.try_get::<Option<i16>, _>("status").ok().flatten(),
            "gas_used": dec(opt_dec(r, "gas_used").as_ref()),
            "effective_gas_price": dec(opt_dec(r, "effective_gas_price").as_ref()),
            "contract_address": addr_opt(r.try_get::<Option<Vec<u8>>, _>("contract_address").ok().flatten().as_deref()),
            "logs_count": log_values.len(),
            "raw": r.get::<Value, _>("raw"),
        }),
        None => Value::Null,
    };

    let gas_used = opt_dec(&r, "gas_used");
    let effective = opt_dec(&r, "effective_gas_price");
    let status = r.try_get::<Option<i16>, _>("status").ok().flatten();
    let head = chain::active_instance(pool).await?;
    let head_number = head.as_ref().and_then(|i| i.head_number).unwrap_or(block_number);
    let confirmations = (head_number - block_number).max(0);

    Ok(Some(json!({
        "transaction": {
            "hash": hashv(&r.get::<Vec<u8>, _>("hash")),
            "block_number": block_number,
            "block_hash": hashv(&block_hash),
            "tx_index": r.get::<i32, _>("tx_index"),
            "from": addr(&r.get::<Vec<u8>, _>("from_addr")),
            "to": addr_opt(r.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
            "from_label": from_label,
            "to_label": to_label,
            "created_contract": addr_opt(r.try_get::<Option<Vec<u8>>, _>("created_contract").ok().flatten().as_deref()),
            "value": dec(opt_dec(&r, "value").as_ref()),
            "value_hex": dec_hex(opt_dec(&r, "value").as_ref()),
            "nonce": dec(opt_dec(&r, "nonce").as_ref()),
            "type": r.try_get::<Option<i16>, _>("tx_type").ok().flatten(),
            "gas_limit": dec(opt_dec(&r, "gas_limit").as_ref()),
            "gas_used": dec(gas_used.as_ref()),
            "gas_price": dec(opt_dec(&r, "gas_price").as_ref()),
            "max_fee_per_gas": dec(opt_dec(&r, "max_fee_per_gas").as_ref()),
            "max_priority_fee_per_gas": dec(opt_dec(&r, "max_priority_fee_per_gas").as_ref()),
            "effective_gas_price": dec(effective.as_ref()),
            "fee": dec(opt_dec(&r, "fee").as_ref()),
            "fee_breakdown": {
                "gas_used": dec(gas_used.as_ref()),
                "effective_gas_price": dec(effective.as_ref()),
                "formula": "gasUsed × effectiveGasPrice",
                "blob_fee": dec(opt_dec(&r, "blob_gas_price").as_ref()),
            },
            "input": bytes_str(Some(&r.get::<Vec<u8>, _>("input"))),
            "input_len": r.get::<i32, _>("input_len"),
            "selector": bytes_str(r.try_get::<Option<Vec<u8>>, _>("selector").ok().flatten().as_ref()),
            "method": method,
            "status": status,
            "confirmations": confirmations,
            "canonical": r.get::<bool, _>("canonical"),
            "access_list": r.try_get::<Option<Value>, _>("access_list").ok().flatten(),
            "signature": r.try_get::<Option<Value>, _>("signature").ok().flatten(),
            "authorization_list": r.try_get::<Option<Value>, _>("authorization_list").ok().flatten(),
            "blob_versioned_hashes": r.try_get::<Option<Value>, _>("blob_versioned_hashes").ok().flatten(),
            "reverted_reason": r.try_get::<Option<String>, _>("reverted_reason").ok().flatten(),
            "raw": r.get::<Value, _>("raw"),
        },
        "receipt": receipt_value,
        "occurrences": occurrences,
        "logs": decoded_logs,
        "trace": trace_result,
        "token_transfers": transfers,
    })))
}

pub async fn search(pool: &PgPool, instance_id: i64, q: &str) -> Result<Value> {
    let q = q.trim();
    if q.is_empty() {
        return Ok(json!({"query": q, "kind": "empty", "results": []}));
    }
    let mut results: Vec<Value> = Vec::new();

    if is_address_string(q) {
        if let Some(a) = parse_address(q) {
            let row = sqlx::query("SELECT is_contract FROM addresses WHERE instance_id=$1 AND address=$2")
                .bind(instance_id)
                .bind(a.as_slice())
                .fetch_optional(pool)
                .await?;
            results.push(json!({
                "type": "address",
                "address": util_addr(a.as_slice()),
                "is_contract": row.map(|r| r.get::<bool, _>("is_contract")).unwrap_or(false),
            }));
        }
    }

    if is_hash_string(q) {
        if let Some(h) = parse_b256(q) {
            let tx = sqlx::query(
                "SELECT block_number FROM transactions WHERE instance_id=$1 AND hash=$2
                 ORDER BY canonical DESC, block_number DESC LIMIT 1",
            )
            .bind(instance_id)
            .bind(h.as_slice())
            .fetch_optional(pool)
            .await?;
            if let Some(t) = tx {
                results.push(json!({
                    "type": "transaction",
                    "hash": format!("0x{}", hex::encode(h.as_slice())),
                    "block_number": t.get::<i64, _>("block_number"),
                }));
            }
            let block = sqlx::query(
                "SELECT number FROM blocks WHERE instance_id=$1 AND hash=$2 AND canonical LIMIT 1",
            )
            .bind(instance_id)
            .bind(h.as_slice())
            .fetch_optional(pool)
            .await?;
            if let Some(b) = block {
                results.push(json!({
                    "type": "block",
                    "number": b.get::<i64, _>("number"),
                    "hash": format!("0x{}", hex::encode(h.as_slice())),
                }));
            }
        }
    }

    if let Some(n) = parse_block_id(q) {
        let block = sqlx::query(
            "SELECT number, hash FROM blocks WHERE instance_id=$1 AND number=$2 AND canonical LIMIT 1",
        )
        .bind(instance_id)
        .bind(n as i64)
        .fetch_optional(pool)
        .await?;
        if let Some(b) = block {
            results.push(json!({
                "type": "block",
                "number": b.get::<i64, _>("number"),
                "hash": hashv(&b.get::<Vec<u8>, _>("hash")),
            }));
        }
    }

    if q.len() >= 2 && q.len() <= 64 {
        let tokens = sqlx::query(
            "SELECT address, standard, name, symbol FROM token_contracts
             WHERE instance_id=$1 AND (lower(symbol) = lower($2) OR lower(name) = lower($2))
             ORDER BY address LIMIT 10",
        )
        .bind(instance_id)
        .bind(q)
        .fetch_all(pool)
        .await?;
        for t in tokens {
            results.push(json!({
                "type": "token",
                "address": addr(&t.get::<Vec<u8>, _>("address")),
                "symbol": t.try_get::<Option<String>, _>("symbol").ok().flatten(),
                "name": t.try_get::<Option<String>, _>("name").ok().flatten(),
                "standard": t.get::<String, _>("standard"),
            }));
        }
    }

    let kind = if results.len() == 1 {
        results[0].get("type").and_then(|v| v.as_str()).unwrap_or("unknown")
    } else if results.is_empty() {
        "none"
    } else {
        "ambiguous"
    };
    Ok(json!({"query": q, "kind": kind, "results": results}))
}

/// Aggregate counters are marked as estimates because they are maintained from
/// indexed data, not from a chain-wide scan of every address.
pub async fn stats(pool: &PgPool, instance_id: i64) -> Result<Value> {
    let blocks: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    let txs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM transactions WHERE instance_id=$1 AND canonical",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    let transfers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM token_transfers WHERE instance_id=$1 AND canonical",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    let contracts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contracts WHERE instance_id=$1 AND creation_block IS NOT NULL",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    let addresses: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM addresses WHERE instance_id=$1",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    let tokens: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM token_contracts WHERE instance_id=$1",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    Ok(json!({
        "blocks": blocks,
        "transactions": txs,
        "transfers": transfers,
        "contracts": contracts,
        "addresses": addresses,
        "tokens": tokens,
        "is_estimate": true,
        "note": "counts cover indexed canonical data, not a full chain scan",
    }))
}

pub async fn queues(pool: &PgPool, instance_id: i64) -> Result<Value> {
    let row = sqlx::query(
        "SELECT
           count(*) FILTER (WHERE status = 'pending') AS pending,
           count(*) FILTER (WHERE status = 'failed') AS failed,
           count(*) FILTER (WHERE status = 'running') AS running,
           count(*) FILTER (WHERE status = 'done') AS done
         FROM index_jobs WHERE instance_id=$1",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?;
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM index_jobs WHERE instance_id=$1 AND last_error IS NOT NULL
         ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(instance_id)
    .fetch_optional(pool)
    .await?
    .flatten();
    Ok(json!({
        "jobs_pending": row.get::<i64, _>("pending"),
        "jobs_failed": row.get::<i64, _>("failed"),
        "jobs_running": row.get::<i64, _>("running"),
        "jobs_done": row.get::<i64, _>("done"),
        "last_error": last_error,
    }))
}

pub async fn capabilities(pool: &PgPool, instance_id: i64) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT method, variant, status, detail, probed_at FROM rpc_capabilities
         WHERE instance_id=$1 ORDER BY method, variant",
    )
    .bind(instance_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "method": r.get::<String, _>("method"),
                "variant": r.get::<String, _>("variant"),
                "status": r.get::<String, _>("status"),
                "detail": r.try_get::<Option<String>, _>("detail").ok().flatten(),
                "probed_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("probed_at")
                    .map(|d| d.to_rfc3339())
                    .ok(),
            })
        })
        .collect())
}

pub async fn coverage(pool: &PgPool, instance_id: i64) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT kind, as_of_block, complete_through, pending, failed, supported, detail, updated_at
         FROM enrichment_coverage WHERE instance_id=$1 ORDER BY kind",
    )
    .bind(instance_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "kind": r.get::<String, _>("kind"),
                "as_of_block": r.get::<i64, _>("as_of_block"),
                "complete_through": r.get::<i64, _>("complete_through"),
                "pending": r.get::<i64, _>("pending"),
                "failed": r.get::<i64, _>("failed"),
                "supported": r.get::<String, _>("supported"),
                "detail": r.try_get::<Option<String>, _>("detail").ok().flatten(),
            })
        })
        .collect())
}

pub async fn status(pool: &PgPool, instance_id: i64) -> Result<Value> {
    let inst = chain::load_instance(pool, instance_id).await?;
    let head = inst
        .head_number
        .map(|n| (n as u64, inst.head_hash.clone().map(|h| B256::from_slice(&h))))
        .unwrap_or((0, None));
    let checkpoint = ingest::checkpoint(pool, instance_id, "head").await?;
    let indexed_number = checkpoint.map(|c| c.0).unwrap_or(0);
    let indexed_hash = checkpoint.map(|c| c.1);

    let head_timestamp = tokens::head_timestamp(pool, instance_id, indexed_number as i64)
        .await?
        .unwrap_or(0);

    let stats = stats(pool, instance_id).await?;
    let queues = queues(pool, instance_id).await?;
    let capabilities = capabilities(pool, instance_id).await?;
    let coverage = coverage(pool, instance_id).await?;

    let start = inst.start_block.max(0) as u64;
    let target = inst
        .end_block
        .map(|end| head.0.min(end as u64))
        .unwrap_or(head.0)
        .max(start);
    let done = (indexed_number.saturating_sub(start) + 1).min(head.0.saturating_sub(start) + 1);
    let total = (target - start) + 1;
    let progress = if total == 0 {
        100.0
    } else {
        (done as f64 / total as f64 * 100.0).min(100.0)
    };
    let synced = indexed_number >= head.0;

    let supported = capabilities.iter().filter(|c| c["status"] == "supported").count();
    let unsupported = capabilities.iter().filter(|c| c["status"] == "unsupported").count();
    let unknown = capabilities.iter().filter(|c| c["status"] == "unknown").count();

    Ok(json!({
        "chain": {
            "label": inst.label,
            "chain_id": inst.chain_id,
            "network_id": inst.network_id,
            "genesis_hash": format!("0x{}", hex::encode(inst.genesis_hash.as_slice())),
            "client_version": inst.client_version,
            "instance_id": inst.id,
            "reset_count": inst.reset_count,
            "epoch": inst.epoch,
        },
        "head": {
            "number": head.0,
            "hash": head.1.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
            "timestamp": head_timestamp,
            "iso": ts_to_rfc3339(head_timestamp),
        },
        "indexed": {
            "number": indexed_number,
            "hash": indexed_hash.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
            "synced": synced,
            "lag": head.0.saturating_sub(indexed_number),
        },
        "canonical": {
            "number": indexed_number,
            "hash": indexed_hash.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
        },
        "sync": {
            "mode": if inst.end_block.is_some() && indexed_number >= inst.end_block.unwrap_or(0) as u64 {
                "complete"
            } else if synced {
                "live"
            } else {
                "backfill"
            },
            "backfill_from": start,
            "backfill_to": target,
            "progress_pct": progress,
        },
        "coverage": coverage,
        "capabilities": {
            "supported": supported,
            "unsupported": unsupported,
            "unknown": unknown,
            "items": capabilities,
            "probed": !capabilities.is_empty(),
            "note": if capabilities.is_empty() {
                "capability probing was disabled for this run (PROBE_CAPABILITIES=false)"
            } else {
                ""
            },
        },
        "stats": stats,
        "queues": queues,
        "confirmation": {"confirmations": 0, "safe": Value::Null, "finalized": Value::Null},
    }))
}

pub async fn meta(pool: &PgPool, instance_id: i64) -> Result<Value> {
    let inst = chain::load_instance(pool, instance_id).await?;
    let caps = capabilities(pool, instance_id).await?;
    Ok(json!({
        "chain_label": inst.label,
        "chain_id": inst.chain_id,
        "capabilities": caps,
    }))
}

/// One exclusive action per transaction, derived from calldata and logs.
/// A failed transaction is counted separately by status, like Etherscan.
fn action_of(
    row: &sqlx::postgres::PgRow,
    transfers: &std::collections::HashMap<Vec<u8>, i64>,
    approvals: &std::collections::HashMap<Vec<u8>, i64>,
) -> &'static str {
    let hash = row.get::<Vec<u8>, _>("hash");
    if row
        .try_get::<Option<Vec<u8>>, _>("created_contract")
        .ok()
        .flatten()
        .is_some()
    {
        return "contract_creation";
    }
    let input_len: i32 = row.try_get("input_len").ok().flatten().unwrap_or(0);
    if input_len == 0 {
        return "eth_transfer";
    }
    let name = row
        .try_get::<Option<Vec<u8>>, _>("selector")
        .ok()
        .flatten()
        .filter(|s| s.len() == 4)
        .and_then(|s| crate::decode::signatures::describe_selector([s[0], s[1], s[2], s[3]]))
        .map(|e| e.name)
        .unwrap_or("");
    if matches!(
        name,
        "swapExactTokensForTokens"
            | "swapTokensForExactTokens"
            | "swapExactETHForTokens"
            | "swapExactTokensForETH"
            | "exactInputSingle"
            | "exactInput"
    ) {
        return "swap";
    }
    if approvals.get(&hash).copied().unwrap_or(0) > 0 {
        return "token_approval";
    }
    if transfers.get(&hash).copied().unwrap_or(0) > 0 {
        return "token_transfer";
    }
    "contract_call"
}

/// A curated label for an address, if the local label table has one.
pub(crate) async fn label_of(pool: &PgPool, address: Option<Vec<u8>>) -> Result<Option<String>> {
    let Some(address) = address else { return Ok(None) };
    let label: Option<String> =
        sqlx::query_scalar("SELECT label FROM address_labels WHERE address=$1")
            .bind(address)
            .fetch_optional(pool)
            .await?
            .flatten();
    Ok(label)
}
