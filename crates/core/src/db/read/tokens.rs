use alloy_primitives::{Address, B256, U256};
use anyhow::Result;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use super::{addr, addr_opt, bytes_str, cursor_of, dec, hashv, opt_dec, parse_cursor};
use crate::db::ingest::canonical_hash_at;
use crate::decode::Standard;
use crate::util::*;

pub async fn address_transactions(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
    limit: i64,
    cursor: Option<(i64, i64)>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT hash, block_number, block_hash, tx_index, from_addr, to_addr, created_contract,
                value, tx_type, status, fee, selector, input_len
         FROM transactions
         WHERE instance_id=$1 AND canonical AND (from_addr=$2 OR to_addr=$2)
           AND ($3::bigint IS NULL OR (block_number, tx_index) < ($3, $4))
         ORDER BY block_number DESC, tx_index DESC LIMIT $5",
    )
    .bind(instance_id)
    .bind(address.as_slice())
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
                "direction": if addr_opt(t.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref())
                    == addr(address.as_slice()) { "out" } else { "in" },
                "method": if t.try_get::<i32, _>("input_len").unwrap_or(0) == 0 {
                    Some("transfer")
                } else {
                    t.try_get::<Option<Vec<u8>>, _>("selector").ok().flatten()
                        .filter(|s| s.len() == 4)
                        .and_then(|s| crate::decode::signatures::describe_selector([s[0], s[1], s[2], s[3]]))
                        .map(|e| e.name)
                },
            })
        })
        .collect();
    Ok(json!({"items": items, "next_cursor": next_cursor(&items, has_more), "has_more": has_more}))
}

fn next_cursor(items: &[Value], has_more: bool) -> Option<String> {
    if !has_more {
        return None;
    }
    items.last().map(|v| {
        cursor_of(
            v.get("block_number").and_then(|n| n.as_i64()).unwrap_or(0),
            v.get("tx_index").and_then(|n| n.as_i64()).unwrap_or(0),
        )
    })
}

pub async fn address_internal(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
    limit: i64,
    cursor: Option<(i64, i64)>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT id, tx_hash, block_number, block_hash, path, call_type, from_addr, to_addr,
                value, error, reverted, committed_effect, created_address
         FROM traces
         WHERE instance_id=$1 AND canonical AND NOT top_level AND (from_addr=$2 OR to_addr=$2)
           AND ($3::bigint IS NULL OR (block_number, id) < ($3, $4))
         ORDER BY block_number DESC, id DESC LIMIT $5",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|r| {
            json!({
                "tx_hash": hashv(&r.get::<Vec<u8>, _>("tx_hash")),
                "block_number": r.get::<i64, _>("block_number"),
                "block_hash": hashv(&r.get::<Vec<u8>, _>("block_hash")),
                "path": r.get::<String, _>("path"),
                "call_type": r.get::<String, _>("call_type"),
                "from": addr_opt(r.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
                "to": addr_opt(r.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "value": dec(opt_dec(r, "value").as_ref()),
                "error": r.try_get::<Option<String>, _>("error").ok().flatten(),
                "reverted": r.get::<bool, _>("reverted"),
                "committed_effect": r.get::<bool, _>("committed_effect"),
                "created_address": addr_opt(r.try_get::<Option<Vec<u8>>, _>("created_address").ok().flatten().as_deref()),
            })
        })
        .collect();
    let next = rows.get(items.len().saturating_sub(1)).filter(|_| has_more).map(|row| {
        cursor_of(row.get("block_number"), row.get("id"))
    });
    Ok(json!({"items": items, "next_cursor": next, "has_more": has_more}))
}

/// The cursor must identify a single transfer, including siblings emitted
/// by one ERC-1155 TransferBatch log.
pub type TransferCursor = (i64, i32, i32);

pub fn parse_transfer_cursor(cursor: &str) -> Option<TransferCursor> {
    let mut fields = cursor.split(':');
    let block = fields.next()?.parse().ok()?;
    let log = fields.next()?.parse().ok()?;
    // A legacy block:log cursor has already consumed the entire log.
    let batch = fields.next().unwrap_or("0").parse().ok()?;
    fields.next().is_none().then_some((block, log, batch))
}

fn transfer_cursor(items: &[Value], has_more: bool) -> Option<String> {
    let last = items.last().filter(|_| has_more)?;
    let block = last.get("block_number")?.as_i64()?;
    let log = last.get("log_index")?.as_i64()?;
    let batch = last.get("batch_index")?.as_i64()?;
    Some(format!("{block}:{log}:{batch}"))
}

fn transfer_page(rows: Vec<sqlx::postgres::PgRow>, limit: i64) -> Value {
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|t| {
            json!({
                "standard": t.get::<String, _>("standard"),
                "kind": t.get::<String, _>("kind"),
                "token": addr(&t.get::<Vec<u8>, _>("token")),
                "from": addr_opt(t.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
                "to": addr_opt(t.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "amount": dec(opt_dec(t, "amount").as_ref()),
                "token_id": dec(opt_dec(t, "token_id").as_ref()),
                "batch_index": t.get::<i32, _>("batch_index"),
                "symbol": t.try_get::<Option<String>, _>("symbol").ok().flatten(),
                "name": t.try_get::<Option<String>, _>("name").ok().flatten(),
                "decimals": t.try_get::<Option<i32>, _>("decimals").ok().flatten(),
                "tx_hash": hashv(&t.get::<Vec<u8>, _>("tx_hash")),
                "block_number": t.get::<i64, _>("block_number"),
                "block_hash": hashv(&t.get::<Vec<u8>, _>("block_hash")),
                "log_index": t.get::<i32, _>("log_index"),
            })
        })
        .collect();
    let next = transfer_cursor(&items, has_more);
    let mut page = json!({"next_cursor": next, "has_more": has_more});
    page["items"] = Value::Array(items);
    page
}

pub async fn address_token_transfers(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
    limit: i64,
    cursor: Option<TransferCursor>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT tt.standard, tt.kind, tt.token, tt.from_addr, tt.to_addr, tt.amount,
                tt.token_id, tt.batch_index, tt.tx_hash, tt.block_number, tt.block_hash,
                tt.log_index, tm.symbol, tm.name, tm.decimals
         FROM token_transfers tt
         LEFT JOIN LATERAL (
           SELECT t.symbol, t.name, t.decimals
           FROM token_contracts t
           WHERE t.instance_id = tt.instance_id AND t.address = tt.token
           ORDER BY (t.standard = tt.standard) DESC, t.decimals NULLS LAST,
                    t.detection_block DESC NULLS LAST, t.standard
           LIMIT 1
         ) tm ON true
         WHERE tt.instance_id=$1 AND tt.canonical AND (tt.from_addr=$2 OR tt.to_addr=$2)
           AND ($3::bigint IS NULL OR (tt.block_number, tt.log_index, tt.batch_index) < ($3, $4, $5))
         ORDER BY tt.block_number DESC, tt.log_index DESC, tt.batch_index DESC LIMIT $6",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(cursor.map(|c| c.2))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    Ok(transfer_page(rows, limit))
}

pub async fn address_logs(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
    limit: i64,
    cursor: Option<(i64, i64)>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT block_number, block_hash, tx_hash, tx_index, log_index, topic0, topic1, topic2,
                topic3, topic_count, data, address
         FROM logs WHERE instance_id=$1 AND canonical AND address=$2
           AND ($3::bigint IS NULL OR (block_number, log_index) < ($3, $4))
         ORDER BY block_number DESC, log_index DESC LIMIT $5",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(log_row_value)
        .collect::<Result<Vec<_>>>()?;
    let cursor = if has_more {
        items.last().map(|v| {
            cursor_of(
                v.get("block_number").and_then(|n| n.as_i64()).unwrap_or(0),
                v.get("log_index").and_then(|n| n.as_i64()).unwrap_or(0),
            )
        })
    } else {
        None
    };
    Ok(json!({"items": items, "next_cursor": cursor, "has_more": has_more}))
}

pub fn log_row_value(r: &sqlx::postgres::PgRow) -> Result<Value> {
    let topics: Vec<Value> = (0..4)
        .filter_map(|i| {
            let key = format!("topic{i}");
            r.try_get::<Option<Vec<u8>>, _>(key.as_str())
                .ok()
                .flatten()
                .map(|t| bytes_str(Some(&t)))
        })
        .collect();
    Ok(json!({
        "block_number": r.get::<i64, _>("block_number"),
        "block_hash": hashv(&r.get::<Vec<u8>, _>("block_hash")),
        "tx_hash": hashv(&r.get::<Vec<u8>, _>("tx_hash")),
        "tx_index": r.get::<i32, _>("tx_index"),
        "log_index": r.get::<i32, _>("log_index"),
        "address": addr(&r.get::<Vec<u8>, _>("address")),
        "topics": topics,
        "data": bytes_str(r.try_get::<Option<Vec<u8>>, _>("data").ok().flatten().as_ref()),
        "canonical": true,
    }))
}

pub async fn address_creations(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
    limit: i64,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT address, creator, creation_tx_hash, creation_block, code_hash, verification,
                is_deployment
         FROM contracts WHERE instance_id=$1 AND (creator=$2 OR address=$2)
         ORDER BY creation_block DESC NULLS LAST LIMIT $3",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let attempts = sqlx::query(
        "SELECT tx_hash, block_number, block_hash, trace_path, creator, factory, succeeded,
                predicted_address, error
         FROM creation_attempts
         WHERE instance_id=$1 AND canonical AND (creator=$2 OR factory=$2)
         ORDER BY block_number DESC LIMIT $3",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let mut items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "address": addr(&r.get::<Vec<u8>, _>("address")),
                "creator": addr_opt(r.try_get::<Option<Vec<u8>>, _>("creator").ok().flatten().as_deref()),
                "tx_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("creation_tx_hash").ok().flatten().as_ref()),
                "block_number": r.try_get::<Option<i64>, _>("creation_block").ok().flatten(),
                "code_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("code_hash").ok().flatten().as_ref()),
                "verification": r.get::<String, _>("verification"),
                "succeeded": r.get::<bool, _>("is_deployment"),
                "kind": "deployment",
            })
        })
        .collect();
    for r in &attempts {
        items.push(json!({
            "address": addr_opt(r.try_get::<Option<Vec<u8>>, _>("predicted_address").ok().flatten().as_deref()),
            "creator": addr_opt(r.try_get::<Option<Vec<u8>>, _>("creator").ok().flatten().as_deref()),
            "factory": addr_opt(r.try_get::<Option<Vec<u8>>, _>("factory").ok().flatten().as_deref()),
            "tx_hash": hashv(&r.get::<Vec<u8>, _>("tx_hash")),
            "block_number": r.try_get::<Option<i64>, _>("block_number").ok().flatten(),
            "trace_path": r.get::<String, _>("trace_path"),
            "succeeded": r.get::<bool, _>("succeeded"),
            "error": r.try_get::<Option<String>, _>("error").ok().flatten(),
            "kind": "attempt",
        }));
    }
    Ok(json!({"items": items, "next_cursor": Value::Null, "has_more": false}))
}

fn parse_token_cursor(cursor: &str) -> Option<(Address, Option<&str>)> {
    match cursor.split_once(':') {
        Some((address, standard)) => Some((parse_address(address)?, Some(standard))),
        // Older responses used the first unseen address as their cursor.
        None => Some((parse_address(cursor)?, None)),
    }
}

fn token_cursor(items: &[Value], has_more: bool) -> Option<String> {
    let last = items.last().filter(|_| has_more)?;
    let address = last.get("address")?.as_str()?;
    let standard = last.get("standard")?.as_str()?;
    Some(format!("{address}:{standard}"))
}

pub async fn list_tokens(
    pool: &PgPool,
    instance_id: i64,
    limit: i64,
    cursor: Option<String>,
) -> Result<Value> {
    let key = cursor.as_deref().and_then(parse_token_cursor);
    let rows = sqlx::query(
        "SELECT address, standard, name, symbol, decimals, total_supply, metadata_state,
                confidence, first_seen_block
         FROM token_contracts
         WHERE instance_id=$1
           AND ($2::bytea IS NULL OR ($3::text IS NULL AND address >= $2)
                OR (address, standard) > ($2, $3))
         ORDER BY address, standard LIMIT $4",
    )
    .bind(instance_id)
    .bind(key.as_ref().map(|(address, _)| address.as_slice()))
    .bind(key.and_then(|(_, standard)| standard))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|r| {
            json!({
                "address": addr(&r.get::<Vec<u8>, _>("address")),
                "standard": r.get::<String, _>("standard"),
                "name": r.try_get::<Option<String>, _>("name").ok().flatten(),
                "symbol": r.try_get::<Option<String>, _>("symbol").ok().flatten(),
                "decimals": r.try_get::<Option<i32>, _>("decimals").ok().flatten(),
                "total_supply": dec(opt_dec(r, "total_supply").as_ref()),
                "metadata_state": r.get::<String, _>("metadata_state"),
                "confidence": r.get::<String, _>("confidence"),
                "first_seen_block": r.try_get::<Option<i64>, _>("first_seen_block").ok().flatten(),
            })
        })
        .collect();
    let next = token_cursor(&items, has_more);
    Ok(json!({"items": items, "next_cursor": next, "has_more": has_more}))
}

pub async fn token_detail(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
) -> Result<Option<Value>> {
    let row = sqlx::query(
        "SELECT address, standard, name, symbol, decimals, total_supply, metadata_state,
                detection, detection_block, decimals_source, confidence, first_seen_block,
                last_seen_block
         FROM token_contracts WHERE instance_id=$1 AND address=$2 LIMIT 1",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };

    let transfers_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM token_transfers WHERE instance_id=$1 AND token=$2 AND canonical",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_one(pool)
    .await?;
    // Derived from indexed transfers only; labelled as derived in the response.
    let holder_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (
           SELECT owner FROM (
             SELECT to_addr AS owner, amount AS delta FROM token_transfers
               WHERE instance_id=$1 AND token=$2 AND canonical AND to_addr IS NOT NULL
             UNION ALL
             SELECT from_addr AS owner, -amount AS delta FROM token_transfers
               WHERE instance_id=$1 AND token=$2 AND canonical AND from_addr IS NOT NULL
           ) x GROUP BY owner HAVING SUM(delta) > 0
         ) y",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_one(pool)
    .await?;
    let transfers_24h: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM token_transfers tt
         JOIN blocks b ON b.instance_id = tt.instance_id AND b.hash = tt.block_hash
         WHERE tt.instance_id=$1 AND tt.token=$2 AND tt.canonical
           AND b.timestamp >= (
             SELECT MAX(timestamp) FROM blocks WHERE instance_id=$1 AND canonical
           ) - 86400",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_one(pool)
    .await?;

    let holders = if matches!(r.get::<String, _>("standard").as_str(), "erc20" | "erc4626" | "wrapped_native") {
        erc20_holders(pool, instance_id, address, 25).await?
    } else {
        Vec::new()
    };

    Ok(Some(json!({
        "token": {
            "address": addr(address.as_slice()),
            "standard": r.get::<String, _>("standard"),
            "name": r.try_get::<Option<String>, _>("name").ok().flatten(),
            "symbol": r.try_get::<Option<String>, _>("symbol").ok().flatten(),
            "decimals": r.try_get::<Option<i32>, _>("decimals").ok().flatten(),
            "decimals_source": r.try_get::<Option<String>, _>("decimals_source").ok().flatten(),
            "total_supply": dec(opt_dec(&r, "total_supply").as_ref()),
            "metadata_state": r.get::<String, _>("metadata_state"),
            "detection": r.get::<Value, _>("detection"),
            "detection_block": r.try_get::<Option<i64>, _>("detection_block").ok().flatten(),
            "confidence": r.get::<String, _>("confidence"),
            "first_seen_block": r.try_get::<Option<i64>, _>("first_seen_block").ok().flatten(),
            "last_seen_block": r.try_get::<Option<i64>, _>("last_seen_block").ok().flatten(),
        },
        "holders": holders,
        "supply": {
            "value": dec(opt_dec(&r, "total_supply").as_ref()),
            "source": "totalSupply() at detection block",
            "block_number": r.try_get::<Option<i64>, _>("detection_block").ok().flatten(),
            "is_estimate": r.try_get::<Option<i32>, _>("decimals").ok().flatten().is_none(),
        },
        "transfers_count": transfers_count,
        "holder_count": holder_count,
        "transfers_24h": transfers_24h,
        "analytics": {
            "source": "derived from indexed transfers",
            "note": "holder count and 24h transfers cover indexed canonical transfers only",
        },
    })))
}

pub async fn erc20_holders(
    pool: &PgPool,
    instance_id: i64,
    token: &Address,
    limit: i64,
) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT owner, SUM(delta) AS balance FROM (
           SELECT to_addr AS owner, amount AS delta FROM token_transfers
             WHERE instance_id=$1 AND token=$2 AND canonical AND to_addr IS NOT NULL
           UNION ALL
           SELECT from_addr AS owner, -amount AS delta FROM token_transfers
             WHERE instance_id=$1 AND token=$2 AND canonical AND from_addr IS NOT NULL
         ) x GROUP BY owner HAVING SUM(delta) > 0
          ORDER BY SUM(delta) DESC, owner LIMIT $3",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "address": addr(&r.get::<Vec<u8>, _>("owner")),
                "balance": dec(opt_dec(r, "balance").as_ref()),
                "source": "derived from logs",
                "block_number": Value::Null,
            })
        })
        .collect())
}

pub async fn token_transfers(
    pool: &PgPool,
    instance_id: i64,
    token: &Address,
    limit: i64,
    cursor: Option<TransferCursor>,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT tt.standard, tt.kind, tt.token, tt.from_addr, tt.to_addr, tt.amount,
                tt.token_id, tt.batch_index, tt.tx_hash, tt.block_number, tt.block_hash,
                tt.log_index, tm.symbol, tm.name, tm.decimals
         FROM token_transfers tt
         LEFT JOIN LATERAL (
           SELECT t.symbol, t.name, t.decimals
           FROM token_contracts t
           WHERE t.instance_id = tt.instance_id AND t.address = tt.token
           ORDER BY (t.standard = tt.standard) DESC, t.decimals NULLS LAST,
                    t.detection_block DESC NULLS LAST, t.standard
           LIMIT 1
         ) tm ON true
         WHERE tt.instance_id=$1 AND tt.token=$2 AND tt.canonical
           AND ($3::bigint IS NULL OR (tt.block_number, tt.log_index, tt.batch_index) < ($3, $4, $5))
         ORDER BY tt.block_number DESC, tt.log_index DESC, tt.batch_index DESC LIMIT $6",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(cursor.map(|c| c.0))
    .bind(cursor.map(|c| c.1))
    .bind(cursor.map(|c| c.2))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    Ok(transfer_page(rows, limit))
}

/// DEX activity for one token, gated on the known-router registry: a transfer
/// is only listed when the transaction that carried it targeted an address in
/// `decode::routers`. No trade is inferred from amounts, pairs or patterns —
/// on a chain without a known router this simply returns nothing.
pub async fn token_dex_activity(
    pool: &PgPool,
    instance_id: i64,
    token: &Address,
    limit: i64,
) -> Result<Value> {
    let routers = crate::decode::routers::address_bytes();
    let rows = sqlx::query(
        "SELECT tx.hash, tx.block_number, tx.tx_index, tx.to_addr AS router, tx.selector,
                tt.kind, tt.from_addr, tt.to_addr, tt.amount, tt.token_id,
                tt.log_index, tt.batch_index
         FROM token_transfers tt
         JOIN transactions tx
           ON tx.instance_id = tt.instance_id AND tx.hash = tt.tx_hash
         WHERE tt.instance_id=$1 AND tt.token=$2 AND tt.canonical AND tx.canonical
           AND tx.to_addr = ANY($3::bytea[])
         ORDER BY tx.block_number DESC, tx.tx_index DESC, tt.log_index DESC, tt.batch_index DESC
         LIMIT $4",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(&routers)
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|t| {
            let router_bytes = t.get::<Vec<u8>, _>("router");
            let router = crate::decode::routers::by_address(
                &alloy_primitives::Address::from_slice(&router_bytes),
            );
            let method = t
                .try_get::<Option<Vec<u8>>, _>("selector")
                .ok()
                .flatten()
                .filter(|s| s.len() == 4)
                .and_then(|s| crate::decode::signatures::describe_selector([s[0], s[1], s[2], s[3]]));
            json!({
                "tx_hash": hashv(&t.get::<Vec<u8>, _>("hash")),
                "block_number": t.get::<i64, _>("block_number"),
                "tx_index": t.get::<i32, _>("tx_index"),
                "router": {
                    "address": addr(&router_bytes),
                    "name": router.map(|r| Value::String(r.name.to_string())).unwrap_or(Value::Null),
                },
                "method": method.map(|m| Value::String(m.name.to_string())).unwrap_or(Value::Null),
                "method_signature": method.map(|m| Value::String(m.signature.to_string())).unwrap_or(Value::Null),
                "kind": t.get::<String, _>("kind"),
                "from": addr_opt(t.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
                "to": addr_opt(t.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "amount": dec(opt_dec(t, "amount").as_ref()),
                "token_id": dec(opt_dec(t, "token_id").as_ref()),
                "log_index": t.get::<i32, _>("log_index"),
                "batch_index": t.get::<i32, _>("batch_index"),
            })
        })
        .collect();
    Ok(json!({
        "items": items,
        "has_more": has_more,
        "known_routers": crate::decode::routers::all().iter().map(|r| json!({
            "address": addr(r.address.as_slice()),
            "name": r.name,
            "protocol": r.protocol,
        })).collect::<Vec<_>>(),
        "note": "listed only when the transaction that carried a transfer targeted a known router; no trade is inferred from amounts or patterns",
    }))
}

pub async fn nft_collection(
    pool: &PgPool,
    instance_id: i64,
    token: &Address,
    limit: i64,
) -> Result<Value> {
    let row = sqlx::query(
        "SELECT name, symbol, standard, metadata_state FROM token_contracts
         WHERE instance_id=$1 AND address=$2 LIMIT 1",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .fetch_optional(pool)
    .await?;
    let tokens = sqlx::query(
        "SELECT DISTINCT ON (token_id) token_id, owner, block_number, range_start, range_end
         FROM nft_ownership WHERE instance_id=$1 AND token=$2 AND canonical
         ORDER BY token_id, block_number DESC, log_index DESC LIMIT $3",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(json!({
        "collection": {
            "address": addr(token.as_slice()),
            "name": row.as_ref().and_then(|r| r.try_get::<Option<String>, _>("name").ok().flatten()),
            "symbol": row.as_ref().and_then(|r| r.try_get::<Option<String>, _>("symbol").ok().flatten()),
            "standard": row.as_ref().map(|r| r.get::<String, _>("standard")),
            "metadata_state": row.as_ref().map(|r| r.get::<String, _>("metadata_state")),
        },
        "items": tokens.iter().map(|t| json!({
            "token_id": dec(opt_dec(t, "token_id").as_ref()),
            "owner": addr(&t.get::<Vec<u8>, _>("owner")),
            "block_number": t.get::<i64, _>("block_number"),
            "range_start": dec(opt_dec(t, "range_start").as_ref()),
            "range_end": dec(opt_dec(t, "range_end").as_ref()),
        })).collect::<Vec<_>>(),
        "next_cursor": Value::Null,
        "has_more": false,
        "clamped": false,
        "note": "ERC-2309 ranges are stored as ranges; a token list shows range starts",
    }))
}

pub async fn nft_token(
    pool: &PgPool,
    instance_id: i64,
    token: &Address,
    token_id: &U256,
) -> Result<Option<Value>> {
    // Latest ownership row for this id, including ERC-2309 ranges. The range
    // lookup is bounded by the id itself, not by expanding the range.
    let row = sqlx::query(
        "SELECT owner, standard, block_number, range_start, range_end, amount, tx_hash
         FROM nft_ownership
         WHERE instance_id=$1 AND token=$2 AND canonical
           AND (token_id = $3 OR (range_start <= $3 AND range_end >= $3))
         ORDER BY block_number DESC, log_index DESC, batch_index DESC LIMIT 1",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(u256_to_dec(*token_id))
    .fetch_optional(pool)
    .await?;

    let uri = sqlx::query(
        "SELECT uri, state FROM token_metadata_requests
         WHERE instance_id=$1 AND address=$2 LIMIT 1",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .fetch_optional(pool)
    .await?;

    let Some(r) = row else {
        return Ok(Some(json!({
            "nft": {
                "token": addr(token.as_slice()),
                "token_id": token_id.to_string(),
                "standard": Value::Null,
                "owner": Value::Null,
                "owned_since_block": Value::Null,
                "ownership": "unknown",
                "token_uri": Value::Null,
                "metadata_state": "unknown",
                "metadata": Value::Null,
            },
            "transfers": [],
        })));
    };

    let transfers = sqlx::query(
        "SELECT from_addr, to_addr, amount, tx_hash, block_number, kind
         FROM token_transfers WHERE instance_id=$1 AND token=$2 AND token_id=$3 AND canonical
         ORDER BY block_number DESC LIMIT 50",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(u256_to_dec(*token_id))
    .fetch_all(pool)
    .await?;

    Ok(Some(json!({
        "nft": {
            "token": addr(token.as_slice()),
            "token_id": token_id.to_string(),
            "standard": r.get::<String, _>("standard"),
            "owner": addr(&r.get::<Vec<u8>, _>("owner")),
            "owned_since_block": r.get::<i64, _>("block_number"),
            "ownership": "derived from logs",
            "range_start": dec(opt_dec(&r, "range_start").as_ref()),
            "range_end": dec(opt_dec(&r, "range_end").as_ref()),
            "amount": dec(opt_dec(&r, "amount").as_ref()),
            "tx_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("tx_hash").ok().flatten().as_ref()),
            "token_uri": uri.as_ref().and_then(|u| u.try_get::<Option<String>, _>("uri").ok().flatten()),
            "metadata_state": uri.as_ref().map(|u| u.get::<String, _>("state")).unwrap_or_else(|| "unknown".to_string()),
            "metadata": Value::Null,
        },
        "transfers": transfers.iter().map(|t| json!({
            "from": addr_opt(t.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
            "to": addr_opt(t.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
            "amount": dec(opt_dec(t, "amount").as_ref()),
            "kind": t.get::<String, _>("kind"),
            "tx_hash": hashv(&t.get::<Vec<u8>, _>("tx_hash")),
            "block_number": t.get::<i64, _>("block_number"),
        })).collect::<Vec<_>>(),
    })))
}

pub fn parse_contract_cursor(cursor: &str) -> Option<(i64, Address)> {
    match cursor.split_once(':') {
        Some((block, address)) => Some((block.parse().ok()?, parse_address(address)?)),
        // The original cursor excluded every address in the given block.
        None => Some((cursor.parse().ok()?, Address::ZERO)),
    }
}

pub async fn list_contracts(
    pool: &PgPool,
    instance_id: i64,
    tab: &str,
    limit: i64,
    cursor: Option<(i64, Address)>,
) -> Result<Value> {
    let verified_filter = match tab {
        "verified" => "AND verification <> 'unverified'",
        _ => "",
    };
    let query = format!(
        "SELECT address, creator, creation_tx_hash, creation_block, code_hash, verification,
                proxy_kind, implementation
         FROM contracts
         WHERE instance_id=$1 AND creation_block IS NOT NULL {verified_filter}
           AND ($2::bigint IS NULL OR (creation_block, address) < ($2, $3))
         ORDER BY creation_block DESC, address DESC LIMIT $4"
    );
    let rows = sqlx::query(&query)
        .bind(instance_id)
        .bind(cursor.map(|c| c.0))
        .bind(cursor.as_ref().map(|c| c.1.as_slice()))
        .bind(limit + 1)
        .fetch_all(pool)
        .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(|r| {
            json!({
                "address": addr(&r.get::<Vec<u8>, _>("address")),
                "creator": addr_opt(r.try_get::<Option<Vec<u8>>, _>("creator").ok().flatten().as_deref()),
                "creation_tx_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("creation_tx_hash").ok().flatten().as_ref()),
                "creation_block": r.try_get::<Option<i64>, _>("creation_block").ok().flatten(),
                "code_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("code_hash").ok().flatten().as_ref()),
                "verification": r.get::<String, _>("verification"),
                "proxy_kind": r.try_get::<Option<String>, _>("proxy_kind").ok().flatten(),
                "implementation": addr_opt(r.try_get::<Option<Vec<u8>>, _>("implementation").ok().flatten().as_deref()),
            })
        })
        .collect();
    let next = items.last().filter(|_| has_more).and_then(|item| {
        let block = item.get("creation_block")?.as_i64()?;
        let address = item.get("address")?.as_str()?;
        Some(format!("{block}:{address}"))
    });
    Ok(json!({"items": items, "next_cursor": next, "has_more": has_more}))
}

pub async fn contract_detail(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
) -> Result<Option<Value>> {
    let row = sqlx::query(
        "SELECT address, creator, creation_tx_hash, creation_block, bytecode, code_hash,
                verification, match_type, abi, source_name, source_code, compiler_version,
                compiler_settings, library_links, immutable_refs, verified_at, proxy_kind,
                implementation, beacon, clone_of, is_deployment, entry_point_version
         FROM contracts WHERE instance_id=$1 AND address=$2",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(None) };

    let history = sqlx::query(
        "SELECT kind, first_seen_block, last_seen_block, implementation, beacon FROM proxy_history
         WHERE instance_id=$1 AND address=$2 ORDER BY first_seen_block DESC",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_all(pool)
    .await?;

    // The ABI a caller of this contract is really interacting with: when it is
    // a proxy, every call is delegated to the implementation, so that
    // implementation's ABI is the meaningful one. It is returned next to the
    // implementation address and never presented as this contract's own
    // source — an unverified implementation yields null, not a guess.
    let implementation_abi = match r
        .try_get::<Option<Vec<u8>>, _>("implementation")
        .ok()
        .flatten()
        .as_deref()
    {
        Some(impl_addr) => {
            sqlx::query(
                "SELECT abi, verification FROM contracts WHERE instance_id=$1 AND address=$2",
            )
            .bind(instance_id)
            .bind(impl_addr)
            .fetch_optional(pool)
            .await?
            .map(|ir| {
                json!({
                    "address": addr(impl_addr),
                    "abi": ir.try_get::<Option<Value>, _>("abi").ok().flatten(),
                    "verification": ir.try_get::<Option<String>, _>("verification").ok().flatten(),
                })
            })
        }
        None => None,
    };

    let creations = sqlx::query(
        "SELECT tx_hash, block_number, trace_path, factory, succeeded, error FROM creation_attempts
         WHERE instance_id=$1 AND canonical AND predicted_address=$2 ORDER BY block_number DESC LIMIT 50",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_all(pool)
    .await?;

    let is_token: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM token_contracts WHERE instance_id=$1 AND address=$2)",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_one(pool)
    .await?;

    Ok(Some(json!({
        "contract": {
            "address": addr(address.as_slice()),
            "creator": addr_opt(r.try_get::<Option<Vec<u8>>, _>("creator").ok().flatten().as_deref()),
            "creation_tx_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("creation_tx_hash").ok().flatten().as_ref()),
            "creation_block": r.try_get::<Option<i64>, _>("creation_block").ok().flatten(),
            "bytecode": bytes_str(r.try_get::<Option<Vec<u8>>, _>("bytecode").ok().flatten().as_ref()),
            "code_len": r.try_get::<Option<Vec<u8>>, _>("bytecode").ok().flatten().map(|b| b.len()).unwrap_or(0),
            "code_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("code_hash").ok().flatten().as_ref()),
            "verification": r.get::<String, _>("verification"),
            "match_type": r.try_get::<Option<String>, _>("match_type").ok().flatten(),
            "abi": r.try_get::<Option<Value>, _>("abi").ok().flatten(),
            "source_name": r.try_get::<Option<String>, _>("source_name").ok().flatten(),
            "source_code": r.try_get::<Option<String>, _>("source_code").ok().flatten(),
            "compiler_version": r.try_get::<Option<String>, _>("compiler_version").ok().flatten(),
            "compiler_settings": r.try_get::<Option<Value>, _>("compiler_settings").ok().flatten(),
            "library_links": r.try_get::<Option<Value>, _>("library_links").ok().flatten(),
            "immutable_refs": r.try_get::<Option<Value>, _>("immutable_refs").ok().flatten(),
            "verified_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("verified_at")
                .ok().flatten().map(|d| d.to_rfc3339()),
            "entry_point_version": r.try_get::<Option<String>, _>("entry_point_version").ok().flatten(),
        },
        "proxy": {
            "kind": r.try_get::<Option<String>, _>("proxy_kind").ok().flatten(),
            "implementation": addr_opt(r.try_get::<Option<Vec<u8>>, _>("implementation").ok().flatten().as_deref()),
            "beacon": addr_opt(r.try_get::<Option<Vec<u8>>, _>("beacon").ok().flatten().as_deref()),
            "admin": Value::Null,
            "clone_of": addr_opt(r.try_get::<Option<Vec<u8>>, _>("clone_of").ok().flatten().as_deref()),
            "implementation_abi": implementation_abi,
            "history": history.iter().map(|h| json!({
                "kind": h.get::<String, _>("kind"),
                "first_seen_block": h.get::<i64, _>("first_seen_block"),
                "last_seen_block": h.try_get::<Option<i64>, _>("last_seen_block").ok().flatten(),
                "implementation": addr_opt(h.try_get::<Option<Vec<u8>>, _>("implementation").ok().flatten().as_deref()),
                "beacon": addr_opt(h.try_get::<Option<Vec<u8>>, _>("beacon").ok().flatten().as_deref()),
            })).collect::<Vec<_>>(),
        },
        "creations": creations.iter().map(|c| json!({
            "tx_hash": hashv(&c.get::<Vec<u8>, _>("tx_hash")),
            "block_number": c.get::<i64, _>("block_number"),
            "trace_path": c.get::<String, _>("trace_path"),
            "factory": addr_opt(c.try_get::<Option<Vec<u8>>, _>("factory").ok().flatten().as_deref()),
            "succeeded": c.get::<bool, _>("succeeded"),
            "error": c.try_get::<Option<String>, _>("error").ok().flatten(),
        })).collect::<Vec<_>>(),
        "is_token": is_token,
        "is_deployment": r.get::<bool, _>("is_deployment"),
    })))
}

pub async fn list_logs(
    pool: &PgPool,
    instance_id: i64,
    filter: &LogFilter,
    limit: i64,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT block_number, block_hash, tx_hash, tx_index, log_index, address, topic0, topic1,
                topic2, topic3, data
         FROM logs
         WHERE instance_id=$1 AND canonical
           AND ($2::bytea IS NULL OR address = $2)
           AND ($3::bytea IS NULL OR topic0 = $3)
           AND ($4::bytea IS NULL OR topic1 = $4)
           AND ($5::bytea IS NULL OR topic2 = $5)
           AND ($6::bytea IS NULL OR topic3 = $6)
           AND ($7::bigint IS NULL OR block_number >= $7)
           AND ($8::bigint IS NULL OR block_number <= $8)
           AND ($9::bigint IS NULL OR (block_number, log_index) < ($9, $10))
         ORDER BY block_number DESC, log_index DESC LIMIT $11",
    )
    .bind(instance_id)
    .bind(filter.address.as_ref().map(|a| a.as_slice().to_vec()))
    .bind(filter.topic0.as_ref().map(|t| t.as_slice().to_vec()))
    .bind(filter.topic1.as_ref().map(|t| t.as_slice().to_vec()))
    .bind(filter.topic2.as_ref().map(|t| t.as_slice().to_vec()))
    .bind(filter.topic3.as_ref().map(|t| t.as_slice().to_vec()))
    .bind(filter.from_block.map(|b| b as i64))
    .bind(filter.to_block.map(|b| b as i64))
    .bind(filter.cursor.map(|c| c.0))
    .bind(filter.cursor.map(|c| c.1).unwrap_or(0))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let items: Vec<Value> = rows
        .iter()
        .take(limit as usize)
        .map(log_row_value)
        .collect::<Result<Vec<_>>>()?;
    let cursor = if has_more {
        items.last().map(|v| {
            cursor_of(
                v.get("block_number").and_then(|n| n.as_i64()).unwrap_or(0),
                v.get("log_index").and_then(|n| n.as_i64()).unwrap_or(0),
            )
        })
    } else {
        None
    };
    Ok(json!({"items": items, "next_cursor": cursor, "has_more": has_more}))
}

/// Fetch NFT metadata for one token id, with a bounded, cached fetch. A
/// failure is stored as an error state so a broken URI is not retried in a loop.
pub async fn ensure_nft_metadata(
    pool: &PgPool,
    rpc: &crate::rpc::RpcClient,
    instance_id: i64,
    token: &Address,
    token_id: &U256,
    standard: &str,
) -> Result<(Value, String, Option<String>)> {
    let row = sqlx::query(
        "SELECT uri, state, payload, attempts FROM token_metadata_requests
         WHERE instance_id=$1 AND address=$2 AND token_id=$3 AND standard=$4",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(u256_to_dec(*token_id))
    .bind(standard)
    .fetch_optional(pool)
    .await?;

    if let Some(row) = &row {
        let state: String = row.get("state");
        let payload: Option<Value> = row.try_get("payload").ok().flatten();
        let uri: Option<String> = row.try_get("uri").ok().flatten();
        if state == "ok" {
            if let Some(payload) = payload {
                return Ok((payload, state, uri));
            }
        }
        let attempts: i32 = row.get("attempts");
        if state == "error" && attempts >= 3 {
            return Ok((Value::Null, state, uri));
        }
    }

    let head = crate::db::chain::active_instance(pool).await?;
    let block = head.and_then(|i| i.head_number).unwrap_or(0) as u64;
    let std = match standard {
        "erc1155" => Standard::Erc1155,
        _ => Standard::Erc721,
    };
    let uri = match crate::tokens::token_uri(rpc, token, token_id, block, std).await {
        Some(uri) => uri,
        None => {
            let attempts = row.as_ref().map(|r| r.get::<i32, _>("attempts") + 1).unwrap_or(1);
            sqlx::query(
                "INSERT INTO token_metadata_requests
                 (instance_id, address, token_id, standard, state, attempts, last_error, fetched_at)
                 VALUES ($1,$2,$3,$4,'unknown',$5,'no tokenURI/uri value',now())
                 ON CONFLICT (instance_id, address, token_id, standard) DO UPDATE SET
                   state = 'unknown', attempts = EXCLUDED.attempts, last_error = EXCLUDED.last_error,
                   fetched_at = now()",
            )
            .bind(instance_id)
            .bind(token.as_slice())
            .bind(u256_to_dec(*token_id))
            .bind(standard)
            .bind(attempts)
            .execute(pool)
            .await?;
            return Ok((Value::Null, "unknown".to_string(), None));
        }
    };

    let client = crate::metadata::metadata_client()?;
    let fetched = crate::metadata::fetch(&uri, &client).await;
    let attempts = row.as_ref().map(|r| r.get::<i32, _>("attempts") + 1).unwrap_or(1);
    sqlx::query(
        "INSERT INTO token_metadata_requests
         (instance_id, address, token_id, standard, uri, state, attempts, last_error, fetched_at,
          payload)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,now(),$9)
         ON CONFLICT (instance_id, address, token_id, standard) DO UPDATE SET
           uri = EXCLUDED.uri, state = EXCLUDED.state, attempts = EXCLUDED.attempts,
           last_error = EXCLUDED.last_error, fetched_at = now(), payload = EXCLUDED.payload",
    )
    .bind(instance_id)
    .bind(token.as_slice())
    .bind(u256_to_dec(*token_id))
    .bind(standard)
    .bind(&fetched.uri)
    .bind(&fetched.state)
    .bind(attempts)
    .bind(&fetched.error)
    .bind(&fetched.payload)
    .execute(pool)
    .await?;

    Ok((fetched.payload.unwrap_or(Value::Null), fetched.state, Some(uri)))
}

#[derive(Default)]
pub struct LogFilter {
    pub address: Option<Address>,
    pub topic0: Option<B256>,
    pub topic1: Option<B256>,
    pub topic2: Option<B256>,
    pub topic3: Option<B256>,
    pub from_block: Option<u64>,
    pub to_block: Option<u64>,
    pub cursor: Option<(i64, i64)>,
}

pub fn parse_log_filter(query: &std::collections::HashMap<String, String>) -> LogFilter {
    let get_hash = |key: &str| -> Option<B256> {
        query.get(key).and_then(|v| crate::util::parse_b256(v))
    };
    LogFilter {
        address: query.get("address").and_then(|v| crate::util::parse_address(v)),
        topic0: get_hash("topic0"),
        topic1: get_hash("topic1"),
        topic2: get_hash("topic2"),
        topic3: get_hash("topic3"),
        from_block: query.get("from_block").and_then(|v| crate::util::parse_block_id(v)),
        to_block: query.get("to_block").and_then(|v| crate::util::parse_block_id(v)),
        cursor: query.get("cursor").and_then(|v| parse_cursor(v)),
    }
}

pub async fn head_timestamp(pool: &PgPool, instance_id: i64, number: i64) -> Result<Option<i64>> {
    let ts: Option<i64> = sqlx::query_scalar(
        "SELECT timestamp FROM blocks WHERE instance_id=$1 AND number=$2 AND canonical",
    )
    .bind(instance_id)
    .bind(number)
    .fetch_optional(pool)
    .await?;
    Ok(ts)
}

pub async fn canonical_block(pool: &PgPool, instance_id: i64, number: i64) -> Result<Option<Value>> {
    let hash = canonical_hash_at(pool, instance_id, number as u64).await?;
    Ok(hash.map(|h| json!({
        "number": number,
        "hash": format!("0x{}", crate::util::hex::encode(h.as_slice())),
    })))
}

#[cfg(test)]
mod pagination_tests {
    use super::*;

    #[test]
    fn transfer_page_break_preserves_batch_siblings() {
        let items = [json!({"block_number": 12, "log_index": 4, "batch_index": 2})];
        let cursor = transfer_cursor(&items, true).unwrap();
        let key = parse_transfer_cursor(&cursor).unwrap();
        assert_eq!(key, (12, 4, 2));
        assert!((12, 4, 1) < key);
        assert!((12, 4, 0) < key);
        assert_eq!(parse_transfer_cursor("12:4"), Some((12, 4, 0)));
        assert_eq!(parse_transfer_cursor("12:4:2:1"), None);
        assert_eq!(parse_transfer_cursor("12:4:"), None);
        assert_eq!(transfer_cursor(&items, false), None);
        assert_eq!(transfer_cursor(&[], true), None);
    }

    #[test]
    fn token_cursor_uses_the_last_visible_address_and_standard() {
        let address = Address::repeat_byte(9);
        let page = [
            json!({"address": address, "standard": "erc20"}),
            json!({"address": address, "standard": "erc721"}),
        ];
        let first = token_cursor(&page[..1], true).unwrap();
        let second = token_cursor(&page, true).unwrap();
        assert_eq!(parse_token_cursor(&first), Some((address, Some("erc20"))));
        assert_eq!(parse_token_cursor(&second), Some((address, Some("erc721"))));
        let legacy = crate::util::hex::encode(address.as_slice());
        assert_eq!(parse_token_cursor(&legacy), Some((address, None)));
        assert_eq!(token_cursor(&page, false), None);
    }

    #[test]
    fn contract_cursor_distinguishes_deployments_in_one_block() {
        let address = Address::repeat_byte(4);
        let encoded = format!("15:{}", address.to_checksum(None));
        assert_eq!(parse_contract_cursor(&encoded), Some((15, address)));
        assert_eq!(parse_contract_cursor("15"), Some((15, Address::ZERO)));
        assert_eq!(parse_contract_cursor("15:0xbad"), None);
    }
}
