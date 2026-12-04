use std::sync::Arc;
use std::time::Duration;

use alloy_primitives::{keccak256, Address, B256, U256};
use anyhow::Result;
use explorer_core::config::Config;
use explorer_core::db::{chain, ingest};
use explorer_core::decode::proxy;
use explorer_core::decode::signatures::selector_of;
use explorer_core::decode::{self, Standard};
use explorer_core::rpc::RpcClient;
use explorer_core::tokens;
use explorer_core::util;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tokio::sync::watch;

struct Job {
    id: i64,
    block_number: i64,
    block_hash: B256,
    payload: Value,
    attempts: i32,
    max_attempts: i32,
}

pub async fn run(
    cfg: Arc<Config>,
    pool: PgPool,
    rpc: RpcClient,
    instance_id: i64,
    worker: u32,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let name = format!("token-{worker}");
    tracing::info!(worker = %name, "token/proxy worker started");
    loop {
        if *shutdown.borrow() {
            break;
        }
        match claim(&pool, instance_id, &name).await {
            Ok(Some(job)) => {
                if let Err(e) = process(&cfg, &pool, &rpc, instance_id, &job).await {
                    tracing::warn!(job = job.id, error = %e, "token job failed");
                    let _ = fail(&pool, &job, &e.to_string()).await;
                }
            }
            Ok(None) => {
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = tokio::time::sleep(Duration::from_millis(700)) => {}
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot claim a token job");
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                }
            }
        }
    }
    Ok(())
}

async fn claim(pool: &PgPool, instance_id: i64, worker: &str) -> Result<Option<Job>> {
    let mut tx = pool.begin().await?;
    let row = sqlx::query(
        "SELECT id, block_number, block_hash, payload, attempts, max_attempts
         FROM index_jobs
         WHERE instance_id=$1 AND kind='token' AND status='pending' AND available_at <= now()
         ORDER BY block_number, id LIMIT 1 FOR UPDATE SKIP LOCKED",
    )
    .bind(instance_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(None);
    };
    let id: i64 = row.get("id");
    sqlx::query(
        "UPDATE index_jobs SET status='running', locked_by=$2, locked_at=now(), updated_at=now()
         WHERE id=$1",
    )
    .bind(id)
    .bind(worker)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(Job {
        id,
        block_number: row.get("block_number"),
        block_hash: B256::from_slice(&row.get::<Vec<u8>, _>("block_hash")),
        payload: row.get("payload"),
        attempts: row.get("attempts"),
        max_attempts: row.get("max_attempts"),
    }))
}

async fn fail(pool: &PgPool, job: &Job, error: &str) -> Result<()> {
    let attempts = job.attempts + 1;
    let status = if attempts >= job.max_attempts { "failed" } else { "pending" };
    let delay = 2i64.pow(attempts.min(6) as u32);
    sqlx::query(
        "UPDATE index_jobs SET status=$2, attempts=$3, last_error=$4,
           available_at = now() + make_interval(secs => $5), locked_by = NULL, updated_at = now()
         WHERE id=$1",
    )
    .bind(job.id)
    .bind(status)
    .bind(attempts)
    .bind(error)
    .bind(delay)
    .execute(pool)
    .await?;
    Ok(())
}

async fn complete(pool: &PgPool, job_id: i64, note: Option<&str>) -> Result<()> {
    // A note is not an error: last_error stays for real failures only.
    if let Some(note) = note {
        tracing::debug!(job = job_id, note, "token job completed with a note");
    }
    sqlx::query(
        "UPDATE index_jobs SET status='done', last_error=NULL, locked_by=NULL, updated_at=now()
         WHERE id=$1",
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

async fn process(
    cfg: &Config,
    pool: &PgPool,
    rpc: &RpcClient,
    instance_id: i64,
    job: &Job,
) -> Result<()> {
    let Some(address) = job
        .payload
        .get("address")
        .and_then(|a| a.as_str())
        .and_then(util::parse_address)
    else {
        complete(pool, job.id, Some("payload had no address")).await?;
        return Ok(());
    };

    let head = chain::active_instance(pool).await?;
    let head_number = head.and_then(|i| i.head_number).unwrap_or(0) as u64;

    let code_value = rpc
        .call(
            "eth_getCode",
            json!([format!("0x{}", util::hex::encode(address.as_slice())), "latest"]),
        )
        .await?;
    let code = code_value
        .as_str()
        .and_then(|s| util::hex::decode(s.strip_prefix("0x").unwrap_or(s)).ok())
        .unwrap_or_default();

    if code.is_empty() {
        // EIP-7702 delegation designator or just an empty account: it is not a
        // deployed contract. The address stays a plain account.
        complete(pool, job.id, Some("no code at this address")).await?;
        return Ok(());
    }

    let code_hash = keccak256(&code);
    let mut txdb = pool.begin().await?;

    ingest::upsert_address(&mut txdb, instance_id, &address, job.block_number as u64, Some(&code_hash))
        .await?;
    sqlx::query(
        "UPDATE addresses SET is_contract = true, code_len = $3, code_hash = $4
         WHERE instance_id=$1 AND address=$2",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(code.len() as i32)
    .bind(code_hash.as_slice())
    .execute(&mut *txdb)
    .await?;

    sqlx::query(
        "INSERT INTO contracts (instance_id, address, bytecode, code_hash)
         VALUES ($1,$2,$3,$4)
         ON CONFLICT (instance_id, address) DO UPDATE SET
           bytecode = EXCLUDED.bytecode, code_hash = EXCLUDED.code_hash",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(&code)
    .bind(code_hash.as_slice())
    .execute(&mut *txdb)
    .await?;

    txdb.commit().await?;

    // Real metadata reads. Unknown values stay unknown.
    let info = tokens::detect(rpc, &address, head_number, code.len()).await;

    // ERC-4337 EntryPoint shape: the UserOperationEvent topic and the
    // handleOps selector both appear in the runtime bytecode. This is a
    // candidate flag; a version is only claimed by a verified registry entry.
    let has_topic = code
        .windows(32)
        .any(|w| w == decode::TOPIC_USER_OPERATION.as_slice());
    let has_handle_ops = code
        .windows(4)
        .any(|w| w == selector_of("handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)"));
    if has_topic && has_handle_ops {
        sqlx::query(
            "INSERT INTO contract_flags (instance_id, address, flag, detail, detected_block)
             VALUES ($1,$2,'erc4337_candidate',$3,$4)
             ON CONFLICT (instance_id, address, flag) DO UPDATE SET
               detail = EXCLUDED.detail, detected_block = EXCLUDED.detected_block",
        )
        .bind(instance_id)
        .bind(address.as_slice())
        .bind(json!({"evidence": ["UserOperationEvent topic in bytecode", "handleOps selector in bytecode"]}))
        .bind(job.block_number)
        .execute(pool)
        .await?;
    }

    let proxy_probe = detect_proxy(rpc, &address, &code, head_number).await?;

    if info.standard != Standard::Unknown || info.name.is_some() || info.symbol.is_some() {
        sqlx::query(
            "INSERT INTO token_contracts
             (instance_id, address, standard, name, symbol, decimals, total_supply,
              metadata_state, detection, detection_block, decimals_source, confidence,
              first_seen_block)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
             ON CONFLICT (instance_id, address, standard) DO UPDATE SET
               name = COALESCE(EXCLUDED.name, token_contracts.name),
               symbol = COALESCE(EXCLUDED.symbol, token_contracts.symbol),
               decimals = COALESCE(EXCLUDED.decimals, token_contracts.decimals),
               total_supply = COALESCE(EXCLUDED.total_supply, token_contracts.total_supply),
               metadata_state = EXCLUDED.metadata_state,
               detection = EXCLUDED.detection, detection_block = EXCLUDED.detection_block,
               decimals_source = COALESCE(EXCLUDED.decimals_source, token_contracts.decimals_source),
               confidence = EXCLUDED.confidence,
               last_seen_block = EXCLUDED.first_seen_block",
        )
        .bind(instance_id)
        .bind(address.as_slice())
        .bind(info.standard.as_str())
        .bind(&info.name)
        .bind(&info.symbol)
        .bind(info.decimals.map(|d| d as i32))
        .bind(info.total_supply.map(util::u256_to_dec))
        .bind(&info.metadata_state)
        .bind(&info.detection)
        .bind(head_number as i64)
        .bind(&info.decimals_source)
        .bind(&info.confidence)
        .bind(job.block_number)
        .execute(pool)
        .await?;

        // If the shape shows a vault or wrapped native token, correct the
        // standard of transfers that were classified as plain ERC-20.
        if matches!(
            info.standard,
            Standard::Erc4626 | Standard::WrappedNative
        ) {
            sqlx::query(
                "UPDATE token_transfers SET standard=$3
                 WHERE instance_id=$1 AND token=$2 AND standard='erc20'",
            )
            .bind(instance_id)
            .bind(address.as_slice())
            .bind(info.standard.as_str())
            .execute(pool)
            .await?;
        }

        if info.standard == Standard::WrappedNative {
            sqlx::query(
                "INSERT INTO contract_flags (instance_id, address, flag, detail, detected_block)
                 VALUES ($1,$2,'wrapped_native',$3,$4)
                 ON CONFLICT (instance_id, address, flag) DO UPDATE SET
                   detail = EXCLUDED.detail,
                   detected_block = EXCLUDED.detected_block",
            )
            .bind(instance_id)
            .bind(address.as_slice())
            .bind(json!({"evidence": ["deposit()", "withdraw(uint256)", "totalSupply()"]}))
            .bind(job.block_number)
            .execute(pool)
            .await?;
        }
    }

    if let Some(probe) = proxy_probe {
        sqlx::query(
            "UPDATE contracts SET proxy_kind=$3, implementation=$4, beacon=$5,
               clone_of = CASE WHEN $3 = 'eip1167' THEN $4 ELSE clone_of END
             WHERE instance_id=$1 AND address=$2",
        )
        .bind(instance_id)
        .bind(address.as_slice())
        .bind(probe.kind.as_str())
        .bind(probe.implementation.map(|a| a.as_slice().to_vec()))
        .bind(probe.beacon.map(|a| a.as_slice().to_vec()))
        .execute(pool)
        .await?;

        // Keep a history row per implementation identity; a change produces a
        // new row instead of overwriting the past.
        let existing = sqlx::query(
            "SELECT first_seen_block, implementation FROM proxy_history
             WHERE instance_id=$1 AND address=$2 ORDER BY first_seen_block DESC LIMIT 1",
        )
        .bind(instance_id)
        .bind(address.as_slice())
        .fetch_optional(pool)
        .await?;
        let changed = match &existing {
            Some(row) => {
                let previous: Option<Vec<u8>> =
                    row.try_get::<Option<Vec<u8>>, _>("implementation").ok().flatten();
                previous != probe.implementation.map(|a| a.as_slice().to_vec())
            }
            None => true,
        };
        if changed {
            sqlx::query(
                "INSERT INTO proxy_history
                 (instance_id, address, kind, first_seen_block, implementation, beacon)
                 VALUES ($1,$2,$3,$4,$5,$6)
                 ON CONFLICT (instance_id, address, kind, first_seen_block) DO NOTHING",
            )
            .bind(instance_id)
            .bind(address.as_slice())
            .bind(probe.kind.as_str())
            .bind(job.block_number)
            .bind(probe.implementation.map(|a| a.as_slice().to_vec()))
            .bind(probe.beacon.map(|a| a.as_slice().to_vec()))
            .execute(pool)
            .await?;
        }
    }

    let _ = cfg;
    complete(pool, job.id, None).await?;
    let _ = super::backfill::refresh_coverage(pool, instance_id).await;
    Ok(())
}

async fn read_slot(rpc: &RpcClient, address: &Address, slot: &B256) -> Option<B256> {
    let res = rpc
        .call(
            "eth_getStorageAt",
            json!([
                format!("0x{}", util::hex::encode(address.as_slice())),
                format!("0x{}", util::hex::encode(slot.as_slice())),
                "latest"
            ]),
        )
        .await
        .ok()?;
    let s = res.as_str()?;
    let bytes = util::hex::decode(s.strip_prefix("0x").unwrap_or(s)).ok()?;
    if bytes.len() != 32 {
        return None;
    }
    Some(B256::from_slice(&bytes))
}

async fn detect_proxy(
    rpc: &RpcClient,
    address: &Address,
    code: &[u8],
    head: u64,
) -> Result<Option<proxy::ProxyProbe>> {
    let _ = head;
    if let Some(target) = proxy::minimal_proxy_target(code) {
        return Ok(Some(proxy::ProxyProbe {
            kind: proxy::ProxyKind::Eip1167,
            implementation: Some(target),
            beacon: None,
            admin: None,
            uups_candidate: false,
        }));
    }

    let impl_value = read_slot(rpc, address, &proxy::implementation_slot()).await;
    let beacon_value = read_slot(rpc, address, &proxy::beacon_slot()).await;
    let admin_value = read_slot(rpc, address, &proxy::admin_slot()).await;
    let mut probe = proxy::detect_with(code, impl_value, beacon_value, admin_value);

    // A beacon proxy exposes implementation() on the beacon contract.
    if let Some(beacon) = probe.as_ref().and_then(|p| p.beacon) {
        let data = format!("0x{}", util::hex::encode(&selector_of("implementation()")));
        if let Ok(Value::String(s)) = rpc
            .call(
                "eth_call",
                json!([
                    {"to": format!("0x{}", util::hex::encode(beacon.as_slice())), "data": data},
                    "latest"
                ]),
            )
            .await
        {
            let raw = s.strip_prefix("0x").unwrap_or(&s);
            if raw.len() >= 64 {
                if let Ok(bytes) = util::hex::decode(&raw[24..64]) {
                    let impl_addr = Address::from_slice(&bytes);
                    if impl_addr.as_slice().iter().any(|b| *b != 0) {
                        if let Some(p) = probe.as_mut() {
                            p.implementation = Some(impl_addr);
                        }
                    }
                }
            }
        }
    }
    Ok(probe)
}

#[allow(dead_code)]
fn wad(v: &U256) -> Value {
    Value::String(util::u256_to_dec(*v).to_string())
}
