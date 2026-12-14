use alloy_primitives::{Address, B256, U256};
use anyhow::Result;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use super::{addr, addr_opt, bytes_str, dec, opt_dec};
use crate::decode::{Standard, TokenHints};
use crate::rpc::RpcClient;
use crate::types::LogData;
use crate::util::*;

pub async fn token_hints(
    pool: &PgPool,
    instance_id: i64,
    logs: &[LogData],
) -> Result<TokenHints> {
    let mut hints = TokenHints::default();
    if logs.is_empty() {
        return Ok(hints);
    }
    let addresses: Vec<Vec<u8>> = logs.iter().map(|l| l.address.as_slice().to_vec()).collect();
    let rows = sqlx::query(
        "SELECT address, standard FROM token_contracts WHERE instance_id=$1 AND address = ANY($2)",
    )
    .bind(instance_id)
    .bind(&addresses)
    .fetch_all(pool)
    .await?;
    for row in rows {
        let a = Address::from_slice(&row.get::<Vec<u8>, _>("address"));
        let s: String = row.get("standard");
        let parsed = match s.as_str() {
            "erc20" => Standard::Erc20,
            "erc721" => Standard::Erc721,
            "erc1155" => Standard::Erc1155,
            "erc4626" => Standard::Erc4626,
            "wrapped_native" => Standard::WrappedNative,
            _ => Standard::Unknown,
        };
        hints.standards.entry(a).or_default().push(parsed);
        if parsed == Standard::WrappedNative {
            hints.wrapped_native.insert(a, Address::ZERO);
        }
    }
    let rows = sqlx::query(
        "SELECT address, entry_point_version FROM contracts
         WHERE instance_id=$1 AND entry_point_version IS NOT NULL AND address = ANY($2)",
    )
    .bind(instance_id)
    .bind(&addresses)
    .fetch_all(pool)
    .await?;
    for row in rows {
        let a = Address::from_slice(&row.get::<Vec<u8>, _>("address"));
        let v: String = row.get("entry_point_version");
        hints.entry_points.insert(a, v);
    }
    Ok(hints)
}

// Queue state describes one transaction. Capability describes the whole
// instance and cannot be inferred from a single failed collection attempt.
fn missing_trace(job: Option<&str>, coverage: Option<&str>, detail: Option<&str>) -> Value {
    let supported = match coverage {
        Some("supported") => Some(true),
        Some("unsupported") => Some(false),
        _ => None,
    };
    let (state, note) = match job {
        Some("pending" | "running") => ("pending", "Trace collection is queued or in progress."),
        Some("failed") => ("failed", "Trace collection failed for this transaction."),
        _ if supported == Some(false) => (
            "unsupported",
            detail.unwrap_or("Trace collection is unavailable for this network."),
        ),
        _ => ("unknown", "No trace is available for this transaction."),
    };
    json!({
        "supported": supported,
        "state": state,
        "complete": false,
        "note": note,
        "frames": [],
    })
}

pub async fn load_trace(
    pool: &PgPool,
    instance_id: i64,
    tx_hash: &B256,
    block_hash: &B256,
) -> Result<Value> {
    let rows = sqlx::query(
        "SELECT path, parent_path, depth, order_index, call_type, from_addr, to_addr, code_address,
                value, input, output, gas, gas_used, error, reverted, frame_success,
                committed_effect, created_address, precompile, top_level, decode_error
         FROM traces WHERE instance_id=$1 AND tx_hash=$2 AND block_hash=$3 AND canonical
         ORDER BY order_index",
    )
    .bind(instance_id)
    .bind(tx_hash.as_slice())
    .bind(block_hash.as_slice())
    .fetch_all(pool)
    .await?;

    if rows.is_empty() {
        // Always return one row, even before the first coverage refresh.
        let (job, coverage, detail): (Option<String>, Option<String>, Option<String>) =
            sqlx::query_as(
                "SELECT (SELECT status FROM index_jobs
                         WHERE instance_id=$1 AND kind='trace' AND tx_hash=$2 AND block_hash=$3
                         ORDER BY updated_at DESC, id DESC LIMIT 1),
                        c.supported, c.detail
                 FROM (VALUES ($1::bigint)) AS i(instance_id)
                 LEFT JOIN enrichment_coverage c ON c.instance_id=i.instance_id AND c.kind='trace'",
            )
            .bind(instance_id)
            .bind(tx_hash.as_slice())
            .bind(block_hash.as_slice())
            .fetch_one(pool)
            .await?;
        return Ok(missing_trace(job.as_deref(), coverage.as_deref(), detail.as_deref()));
    }

    let frames: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "path": r.get::<String, _>("path"),
                "parent_path": r.try_get::<Option<String>, _>("parent_path").ok().flatten(),
                "depth": r.get::<i32, _>("depth"),
                "call_type": r.get::<String, _>("call_type"),
                "from": addr_opt(r.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
                "to": addr_opt(r.try_get::<Option<Vec<u8>>, _>("to_addr").ok().flatten().as_deref()),
                "code_address": addr_opt(r.try_get::<Option<Vec<u8>>, _>("code_address").ok().flatten().as_deref()),
                "value": dec(opt_dec(r, "value").as_ref()),
                "input": bytes_str(r.try_get::<Option<Vec<u8>>, _>("input").ok().flatten().as_ref()),
                "output": bytes_str(r.try_get::<Option<Vec<u8>>, _>("output").ok().flatten().as_ref()),
                "gas": dec(opt_dec(r, "gas").as_ref()),
                "gas_used": dec(opt_dec(r, "gas_used").as_ref()),
                "error": r.try_get::<Option<String>, _>("error").ok().flatten(),
                "reverted": r.get::<bool, _>("reverted"),
                "frame_success": r.get::<bool, _>("frame_success"),
                "committed_effect": r.get::<bool, _>("committed_effect"),
                "created_address": addr_opt(r.try_get::<Option<Vec<u8>>, _>("created_address").ok().flatten().as_deref()),
                "precompile": r.get::<bool, _>("precompile"),
                "top_level": r.get::<bool, _>("top_level"),
                "decode_error": r.try_get::<Option<String>, _>("decode_error").ok().flatten(),
            })
        })
        .collect();

    let note: Option<String> = rows
        .iter()
        .find_map(|r| r.try_get::<Option<String>, _>("decode_error").ok().flatten());

    Ok(json!({
        "supported": true,
        "state": "collected",
        "complete": note.is_none(),
        "note": note,
        "frames": frames,
    }))
}

/// Read a native balance at a specific block and record the block hash it was
/// read at. A snapshot from a different block is never presented as current.
pub async fn native_balance(
    pool: &PgPool,
    rpc: Option<&RpcClient>,
    instance_id: i64,
    address: &Address,
    at_block: Option<u64>,
) -> Result<Value> {
    let target = match at_block {
        Some(n) => Some((n, crate::db::ingest::canonical_hash_at(pool, instance_id, n).await?)),
        None => {
            let head = crate::db::chain::active_instance(pool).await?;
            match head.and_then(|i| i.head_number) {
                Some(n) => Some((
                    n as u64,
                    crate::db::ingest::canonical_hash_at(pool, instance_id, n as u64).await?,
                )),
                None => None,
            }
        }
    };
    let Some((number, hash)) = target else {
        return Ok(json!({"balance": Value::Null, "block_number": Value::Null,
                          "block_hash": Value::Null, "source": "unknown"}));
    };

    if let Some(row) = sqlx::query(
        // The block hash is part of the lookup: a snapshot taken at another
        // block at the same height is another branch's balance, and must never
        // be labelled with the current canonical hash. `hash` is the canonical
        // hash we are about to label the answer with; when it is NULL there is
        // no block to attribute a cached read to, so nothing can hit.
        "SELECT balance FROM balance_snapshots
         WHERE instance_id=$1 AND address=$2 AND kind='native' AND token IS NULL
           AND token_id IS NULL AND block_number=$3 AND block_hash=$4",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(number as i64)
    .bind(hash.map(|h| h.as_slice().to_vec()))
    .fetch_optional(pool)
    .await?
    {
        return Ok(json!({
            "balance": dec(opt_dec(&row, "balance").as_ref()),
            "block_number": number,
            "block_hash": hash.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
            "source": "eth_getBalance (cached)",
        }));
    }

    let Some(rpc) = rpc else {
        return Ok(json!({"balance": Value::Null, "block_number": number,
                          "block_hash": hash.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
                          "source": "unavailable"}));
    };

    let value = rpc
        .call("eth_getBalance", json!([format!("0x{}", hex::encode(address.as_slice())),
                                        format!("0x{number:x}")]))
        .await;
    let Ok(value) = value else {
        return Ok(json!({"balance": Value::Null, "block_number": number,
                          "block_hash": hash.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
                          "source": "rpc error"}));
    };
    let balance = value.as_str().map(|s| U256::from_str_radix(s.trim_start_matches("0x"), 16));
    let balance = match balance {
        Some(Ok(b)) => b,
        _ => {
            return Ok(json!({"balance": Value::Null, "block_number": number,
                              "block_hash": Value::Null, "source": "malformed rpc answer"}))
        }
    };

    // Verify the block did not change while the balance was being read.
    let current = crate::db::ingest::canonical_hash_at(pool, instance_id, number).await?;
    if current != hash {
        return Ok(json!({
            "balance": Value::Null,
            "block_number": number,
            "block_hash": Value::Null,
            "source": "reorg during read",
            "note": "the block hash changed while reading the balance; retry",
        }));
    }

    // A snapshot can only be attributed to a stored block. When the height has
    // no canonical hash yet (the head columns can run ahead of indexing), the
    // read is still returned, but it is not cached under a NULL hash.
    if let Some(h) = hash {
        sqlx::query(
            "INSERT INTO balance_snapshots
             (instance_id, address, token, kind, token_id, balance, block_number, block_hash, source)
             VALUES ($1,$2,NULL,'native',NULL,$3::numeric,$4,$5,'eth_getBalance')
             ON CONFLICT (instance_id, address, kind, token, token_id) DO UPDATE SET
               balance = EXCLUDED.balance, block_number = EXCLUDED.block_number,
               block_hash = EXCLUDED.block_hash, checked_at = now()",
        )
        .bind(instance_id)
        .bind(address.as_slice())
        .bind(u256_to_dec(balance))
        .bind(number as i64)
        .bind(h.as_slice().to_vec())
        .execute(pool)
        .await?;
    }

    Ok(json!({
        "balance": crate::util::plain_dec(&u256_to_dec(balance)),
        "balance_hex": format!("0x{balance:x}"),
        "block_number": number,
        "block_hash": hash.map(|h| format!("0x{}", hex::encode(h.as_slice()))),
        "source": "eth_getBalance",
    }))
}

/// Read `balanceOf(address)` from a token contract at the indexed head. The
/// result is labelled as a verified read so it is never mixed with the balance
/// derived from logs.
pub async fn erc20_balance(
    pool: &PgPool,
    rpc: Option<&RpcClient>,
    _instance_id: i64,
    token: &Address,
    holder: &Address,
) -> Result<Value> {
    let Some(rpc) = rpc else {
        return Ok(json!({"balance": Value::Null, "source": "rpc unavailable"}));
    };
    let head = crate::db::chain::active_instance(pool).await?;
    let number = head.and_then(|i| i.head_number).unwrap_or(0);
    let data = format!(
        "0x70a08231{}",
        crate::util::hex::encode(&left_pad_32(holder.as_slice()))
    );
    let res = rpc
        .call(
            "eth_call",
            json!([{"to": format!("0x{}", hex::encode(token.as_slice())), "data": data},
                   format!("0x{:x}", number)]),
        )
        .await;
    match res {
        Ok(Value::String(s)) if s == "0x" || s.is_empty() => Ok(json!({
            "balance": Value::Null, "source": "eth_call balanceOf",
            "block_number": number,
            "note": "the contract returned empty data for balanceOf(address)",
        })),
        Ok(Value::String(s)) => {
            let raw = s.trim_start_matches("0x");
            if raw.len() < 64 {
                return Ok(json!({"balance": Value::Null, "source": "eth_call balanceOf",
                                 "block_number": number,
                                 "note": "short return data for balanceOf(address)"}));
            }
            match U256::from_str_radix(&raw[..64], 16) {
                Ok(v) => Ok(json!({
                    "balance": u256_to_dec(v).to_string(),
                    "balance_hex": format!("0x{v:x}"),
                    "source": "eth_call balanceOf",
                    "block_number": number,
                })),
                Err(_) => Ok(json!({"balance": Value::Null, "source": "eth_call balanceOf",
                                    "block_number": number, "note": "undecodable return data"})),
            }
        }
        _ => Ok(json!({"balance": Value::Null, "source": "eth_call balanceOf failed",
                       "block_number": number})),
    }
}

fn left_pad_32(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    let n = bytes.len().min(32);
    out[32 - n..].copy_from_slice(&bytes[bytes.len() - n..]);
    out
}

pub async fn address_detail(
    pool: &PgPool,
    rpc: Option<&RpcClient>,
    instance_id: i64,
    address: &Address,
    at_block: Option<u64>,
) -> Result<Option<Value>> {
    let row = sqlx::query(
        "SELECT address, is_contract, first_seen_block, last_seen_block, code_hash, code_len
         FROM addresses WHERE instance_id=$1 AND address=$2",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else {
        // An address that has no indexed row may still exist on chain (a
        // pre-funded account, an untouched contract). It is shown from a
        // direct read, labelled as not indexed, instead of a false 404.
        let Some(rpc) = rpc else { return Ok(None) };
        return on_demand_address(pool, rpc, instance_id, address, at_block).await;
    };

    let native = native_balance(pool, rpc, instance_id, address, at_block).await?;

    let counters = sqlx::query(
        "SELECT
          (SELECT count(*) FROM transactions
            WHERE instance_id=$1 AND canonical AND (from_addr=$2 OR to_addr=$2)) AS txs,
          (SELECT count(*) FROM traces
            WHERE instance_id=$1 AND canonical AND NOT top_level AND (from_addr=$2 OR to_addr=$2)) AS internal,
          (SELECT count(*) FROM token_transfers
            WHERE instance_id=$1 AND canonical AND (from_addr=$2 OR to_addr=$2)) AS transfers,
          (SELECT count(*) FROM logs WHERE instance_id=$1 AND canonical AND address=$2) AS logs,
          (SELECT count(*) FROM contracts
            WHERE instance_id=$1 AND (creator=$2 OR address=$2)) AS creations",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_one(pool)
    .await?;

    // The first inbound native transfer is the "funded by" relation.
    let funded = sqlx::query(
        "SELECT t.from_addr, t.block_number, b.timestamp
         FROM transactions t
         LEFT JOIN blocks b ON b.instance_id = t.instance_id AND b.hash = t.block_hash
         WHERE t.instance_id=$1 AND t.canonical AND t.to_addr=$2 AND t.value > 0
         ORDER BY t.block_number ASC, t.tx_index ASC LIMIT 1",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_optional(pool)
    .await?;
    let funded_by = match funded {
        Some(f) => {
            let ts: Option<i64> = f.try_get("timestamp").ok().flatten();
            json!({
                "address": addr_opt(f.try_get::<Option<Vec<u8>>, _>("from_addr").ok().flatten().as_deref()),
                "block_number": f.try_get::<Option<i64>, _>("block_number").ok().flatten(),
                "timestamp": ts,
                "iso": ts.map(ts_to_rfc3339),
            })
        }
        None => Value::Null,
    };

    let label: Option<String> =
        sqlx::query_scalar("SELECT label FROM address_labels WHERE address=$1")
            .bind(address.as_slice())
            .fetch_optional(pool)
            .await?
            .flatten();
    let activity = |block: Option<i64>| async move {
        match block {
            Some(number) => sqlx::query_scalar::<_, i64>(
                "SELECT timestamp FROM blocks
                 WHERE instance_id=$1 AND number=$2 AND canonical",
            )
            .bind(instance_id)
            .bind(number)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten(),
            None => None,
        }
    };
    let first_block: Option<i64> = r.try_get("first_seen_block").ok().flatten();
    let last_block: Option<i64> = r.try_get("last_seen_block").ok().flatten();
    let first_ts = activity(first_block).await;
    let last_ts = activity(last_block).await;

    let contract = contract_row(pool, instance_id, address).await?;
    let tokens = token_holdings(pool, instance_id, address).await?;
    let nfts = nft_holdings(pool, instance_id, address).await?;

    Ok(Some(json!({
        "address": {
            "address": addr(address.as_slice()),
            "is_contract": r.get::<bool, _>("is_contract"),
            "first_seen_block": r.try_get::<Option<i64>, _>("first_seen_block").ok().flatten(),
            "last_seen_block": r.try_get::<Option<i64>, _>("last_seen_block").ok().flatten(),
            "code_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("code_hash").ok().flatten().as_ref()),
            "code_len": r.try_get::<Option<i32>, _>("code_len").ok().flatten(),
            "label": label,
        },
        "first_activity": first_block.map(|b| json!({
            "block_number": b,
            "timestamp": first_ts,
            "iso": first_ts.map(ts_to_rfc3339),
        })).unwrap_or(Value::Null),
        "last_activity": last_block.map(|b| json!({
            "block_number": b,
            "timestamp": last_ts,
            "iso": last_ts.map(ts_to_rfc3339),
        })).unwrap_or(Value::Null),
        "native": native,
        "counters": {
            "transactions": counters.get::<i64, _>("txs"),
            "internal": counters.get::<i64, _>("internal"),
            "token_transfers": counters.get::<i64, _>("transfers"),
            "logs": counters.get::<i64, _>("logs"),
            "creations": counters.get::<i64, _>("creations"),
            "is_estimate": false,
        },
        "funded_by": funded_by,
        "contract": contract,
        "tokens": tokens,
        "nfts": nfts,
    })))
}

/// Build a minimal view for an address the indexer has not seen yet, from
/// direct on-chain reads only. Nothing is invented and the source is labelled.
async fn on_demand_address(
    pool: &PgPool,
    rpc: &RpcClient,
    instance_id: i64,
    address: &Address,
    at_block: Option<u64>,
) -> Result<Option<Value>> {
    let code = rpc
        .call(
            "eth_getCode",
            json!([format!("0x{}", crate::util::hex::encode(address.as_slice())), "latest"]),
        )
        .await
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .map(|s| s.trim_start_matches("0x").to_string())
        .unwrap_or_default();
    let is_contract = !code.is_empty() && code != "0x";
    let native = native_balance(pool, Some(rpc), instance_id, address, at_block).await?;
    let balance_zero = native
        .get("balance")
        .and_then(|b| b.as_str())
        .map(|b| b == "0")
        .unwrap_or(true);
    let nonce = rpc
        .call(
            "eth_getTransactionCount",
            json!([format!("0x{}", crate::util::hex::encode(address.as_slice())), "latest"]),
        )
        .await
        .ok()
        .and_then(|v| v.as_str().map(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()))
        .flatten()
        .unwrap_or(0);
    if !is_contract && balance_zero && nonce == 0 {
        return Ok(None);
    }
    let contract = if is_contract {
        contract_row(pool, instance_id, address).await?
    } else {
        Value::Null
    };
    Ok(Some(json!({
        "address": {
            "address": addr(address.as_slice()),
            "is_contract": is_contract,
            "first_seen_block": Value::Null,
            "last_seen_block": Value::Null,
            "code_hash": Value::Null,
            "code_len": if is_contract { code.len() as i64 / 2 } else { 0 },
            "indexed": false,
            "note": "not indexed yet; values come from direct node reads",
        },
        "native": native,
        "counters": {
            "transactions": 0, "internal": 0, "token_transfers": 0, "logs": 0, "creations": 0,
            "is_estimate": false, "indexed": false,
        },
        "contract": contract,
        "tokens": [],
        "nfts": [],
    })))
}

async fn contract_row(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
) -> Result<Value> {
    let row = sqlx::query(
        "SELECT address, creator, creation_tx_hash, creation_block, code_hash, verification,
                match_type, abi, source_name, proxy_kind, implementation, beacon,
                entry_point_version, bytecode
         FROM contracts WHERE instance_id=$1 AND address=$2",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_optional(pool)
    .await?;
    let Some(r) = row else { return Ok(Value::Null) };
    // EIP-7702: an account with 0xef0100 followed by an address delegates its
    // execution to that address. It is decoded, not guessed: exactly 23 bytes.
    let code: Vec<u8> = r.try_get::<Option<Vec<u8>>, _>("bytecode").ok().flatten().unwrap_or_default();
    let delegation = if code.len() == 23 && code[..3] == [0xef, 0x01, 0x00] {
        Some(Address::from_slice(&code[3..23]))
    } else {
        None
    };
    Ok(json!({
        "address": addr(address.as_slice()),
        "creator": addr_opt(r.try_get::<Option<Vec<u8>>, _>("creator").ok().flatten().as_deref()),
        "creation_tx_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("creation_tx_hash").ok().flatten().as_ref()),
        "creation_block": r.try_get::<Option<i64>, _>("creation_block").ok().flatten(),
        "code_hash": bytes_str(r.try_get::<Option<Vec<u8>>, _>("code_hash").ok().flatten().as_ref()),
        "verification": r.get::<String, _>("verification"),
        "match_type": r.try_get::<Option<String>, _>("match_type").ok().flatten(),
        "abi": r.try_get::<Option<Value>, _>("abi").ok().flatten(),
        "source_name": r.try_get::<Option<String>, _>("source_name").ok().flatten(),
        "proxy_kind": r.try_get::<Option<String>, _>("proxy_kind").ok().flatten(),
        "implementation": addr_opt(r.try_get::<Option<Vec<u8>>, _>("implementation").ok().flatten().as_deref()),
        "beacon": addr_opt(r.try_get::<Option<Vec<u8>>, _>("beacon").ok().flatten().as_deref()),
        "entry_point_version": r.try_get::<Option<String>, _>("entry_point_version").ok().flatten(),
        "delegation": addr_opt(delegation.as_ref().map(|a| a.as_slice())),
    }))
}

async fn token_holdings(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT t.address AS token, t.standard, t.symbol, t.decimals, t.metadata_state,
                COALESCE(SUM(CASE WHEN tt.to_addr = $2 THEN tt.amount ELSE -tt.amount END), 0) AS derived
         FROM token_transfers tt
         JOIN token_contracts t ON t.instance_id = tt.instance_id AND t.address = tt.token
         WHERE tt.instance_id=$1 AND tt.canonical AND (tt.to_addr=$2 OR tt.from_addr=$2)
         GROUP BY t.address, t.standard, t.symbol, t.decimals, t.metadata_state
         ORDER BY MAX(tt.block_number) DESC LIMIT 100",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            let derived = opt_dec(r, "derived").unwrap_or_default();
            json!({
                "token": addr(&r.get::<Vec<u8>, _>("token")),
                "standard": r.get::<String, _>("standard"),
                "symbol": r.try_get::<Option<String>, _>("symbol").ok().flatten(),
                "decimals": r.try_get::<Option<i32>, _>("decimals").ok().flatten(),
                "metadata_state": r.get::<String, _>("metadata_state"),
                "balance": crate::util::plain_dec(&derived),
                "source": "derived from logs",
            })
        })
        .collect())
}

async fn nft_holdings(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
) -> Result<Vec<Value>> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (token, token_id) token, token_id, standard, owner, amount,
                range_start, range_end, block_number
         FROM nft_ownership
         WHERE instance_id=$1 AND canonical AND owner=$2
         ORDER BY token, token_id, block_number DESC, log_index DESC",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "token": addr(&r.get::<Vec<u8>, _>("token")),
                "token_id": dec(opt_dec(r, "token_id").as_ref()),
                "standard": r.get::<String, _>("standard"),
                "owner": addr(&r.get::<Vec<u8>, _>("owner")),
                "amount": dec(opt_dec(r, "amount").as_ref()),
                "range_start": dec(opt_dec(r, "range_start").as_ref()),
                "range_end": dec(opt_dec(r, "range_end").as_ref()),
                "block_number": r.get::<i64, _>("block_number"),
            })
        })
        .collect())
}

#[cfg(test)]
mod trace_tests {
    use super::missing_trace;

    #[test]
    fn queue_status_does_not_decide_trace_support() {
        for (job, expected) in [
            ("pending", "pending"),
            ("running", "pending"),
            ("failed", "failed"),
        ] {
            let trace = missing_trace(Some(job), Some("supported"), None);
            assert_eq!(trace["state"], expected);
            assert_eq!(trace["supported"], true);
            assert_eq!(trace["complete"], false);
            assert!(trace["frames"].as_array().unwrap().is_empty());
            assert!(missing_trace(Some(job), None, None)["supported"].is_null());
        }
    }

    #[test]
    fn missing_or_finished_job_does_not_imply_an_empty_call_tree() {
        for job in [None, Some("done")] {
            let trace = missing_trace(job, None, None);
            assert_eq!(trace["state"], "unknown");
            assert!(trace["supported"].is_null());
            let disabled = missing_trace(job, Some("unsupported"), Some("Tracing disabled"));
            assert_eq!(disabled["state"], "unsupported");
            assert_eq!(disabled["supported"], false);
            assert_eq!(disabled["note"], "Tracing disabled");
        }
    }
}
