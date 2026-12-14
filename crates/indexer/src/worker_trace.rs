use std::time::Duration;

use alloy_primitives::{Address, B256, U256};
use anyhow::Result;
use explorer_core::db::ingest;
use explorer_core::rpc::RpcClient;
use explorer_core::trace::{self, RootContext};
use explorer_core::types::TxData;
use explorer_core::util;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tokio::sync::watch;

const MAX_STEPS: usize = 250_000;

struct Job {
    id: i64,
    block_number: i64,
    block_hash: B256,
    tx_hash: B256,
    attempts: i32,
    max_attempts: i32,
}

pub async fn run(
    pool: PgPool,
    rpc: RpcClient,
    instance_id: i64,
    worker: u32,
    changes: watch::Sender<()>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let worker_name = format!("trace-{worker}");
    tracing::info!(worker = %worker_name, "trace worker started");
    loop {
        if *shutdown.borrow() {
            break;
        }
        match claim(&pool, instance_id, &worker_name).await {
            Ok(Some(job)) => {
                if let Err(e) = process(&pool, &rpc, instance_id, &job).await {
                    tracing::warn!(job = job.id, error = %e, "trace job failed");
                    let _ = fail(&pool, &job, &e.to_string()).await;
                }
                changes.send_replace(());
            }
            Ok(None) => {
                tokio::select! {
                    _ = shutdown.changed() => break,
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {}
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot claim a trace job");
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
    let Some(row) = super::jobs::claim(pool, instance_id, worker, "trace").await? else {
        return Ok(None);
    };
    Ok(Some(Job {
        id: row.get("id"),
        block_number: row.get("block_number"),
        block_hash: B256::from_slice(&row.get::<Vec<u8>, _>("block_hash")),
        tx_hash: B256::from_slice(&row.get::<Vec<u8>, _>("tx_hash")),
        attempts: row.get("attempts"),
        max_attempts: row.get("max_attempts"),
    }))
}

async fn fail(pool: &PgPool, job: &Job, error: &str) -> Result<()> {
    let attempts = job.attempts + 1;
    let status = if attempts >= job.max_attempts {
        "failed"
    } else {
        "pending"
    };
    let delay = 2i64.pow(attempts.min(6) as u32);
    sqlx::query(
        "UPDATE index_jobs SET status=$2, attempts=$3, last_error=$4,
           available_at = now() + make_interval(secs => $5), locked_by = NULL,
           updated_at = now()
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

async fn complete(pool: &PgPool, job_id: i64) -> Result<()> {
    sqlx::query(
        "UPDATE index_jobs SET status='done', last_error=NULL, locked_by=NULL, updated_at=now()
         WHERE id=$1",
    )
    .bind(job_id)
    .execute(pool)
    .await?;
    Ok(())
}

async fn process(pool: &PgPool, rpc: &RpcClient, instance_id: i64, job: &Job) -> Result<()> {
    // Never attach a trace to a block that is no longer canonical.
    if !ingest::block_is_canonical(pool, instance_id, &job.block_hash).await? {
        tracing::debug!(
            job = job.id,
            "source block is no longer canonical; dropping trace job"
        );
        complete(pool, job.id).await?;
        return Ok(());
    }

    let row = sqlx::query(
        "SELECT raw, status, gas_used
         FROM transactions WHERE instance_id=$1 AND hash=$2 AND block_hash=$3 AND block_number=$4",
    )
    .bind(instance_id)
    .bind(job.tx_hash.as_slice())
    .bind(job.block_hash.as_slice())
    .bind(job.block_number)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        complete(pool, job.id).await?;
        return Ok(());
    };

    let raw: Value = row.get("raw");
    let tx = TxData::parse(&raw)?;
    let status: Option<i16> = row.try_get("status").ok().flatten();
    let gas_used: Option<bigdecimal::BigDecimal> = row.try_get("gas_used").ok().flatten();
    let gas_used = gas_used.as_ref().and_then(|d| util::dec_to_u256(d).ok());

    let params = json!([
        format!("0x{}", util::hex::encode(job.tx_hash.as_slice())),
        {"enableMemory": true, "disableStorage": true, "enableReturnData": true}
    ]);
    let trace_value = rpc
        .call_trace("debug_traceTransaction", params)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;

    if !trace_value.get("structLogs").is_some_and(Value::is_array) {
        anyhow::bail!("trace response contained no valid structLogs array");
    }

    let steps = trace::step_count(&trace_value);
    let too_large = steps > MAX_STEPS;

    let root = RootContext {
        from: tx.from,
        to: tx.to,
        value: tx.value,
        input: &tx.input,
        gas_limit: tx.gas_limit,
        gas_used,
        status: status.map(|s| s as u16),
        nonce: tx.nonce,
    };
    let mut result = trace::build(&trace_value, &root);
    drop(trace_value);
    if result.frames.is_empty() {
        anyhow::bail!("{}", result.note.as_deref().unwrap_or("missing root frame"));
    }
    trace::apply_commit_semantics(&mut result.frames);

    let mut note = result.note.take();
    if too_large {
        note = Some(format!(
            "trace has {steps} opcode steps; frames were reconstructed but the opcode log was not stored"
        ));
        result.complete = false;
    }

    // Persist atomically. The trace rows and the job completion move together.
    let mut txdb = pool.begin().await?;

    if !super::jobs::lock_source(&mut txdb, instance_id, job.block_number, &job.block_hash).await? {
        txdb.rollback().await?;
        complete(pool, job.id).await?;
        return Ok(());
    }

    sqlx::query("DELETE FROM traces WHERE instance_id=$1 AND tx_hash=$2 AND block_hash=$3")
        .bind(instance_id)
        .bind(job.tx_hash.as_slice())
        .bind(job.block_hash.as_slice())
        .execute(&mut *txdb)
        .await?;
    sqlx::query(
        "DELETE FROM creation_attempts WHERE instance_id=$1 AND tx_hash=$2 AND block_hash=$3",
    )
    .bind(instance_id)
    .bind(job.tx_hash.as_slice())
    .bind(job.block_hash.as_slice())
    .execute(&mut *txdb)
    .await?;

    for frame in &result.frames {
        sqlx::query(
            "INSERT INTO traces
             (instance_id, tx_hash, block_hash, block_number, path, parent_path, depth,
              order_index, call_type, from_addr, to_addr, code_address, value, input, output,
              gas, gas_used, error, reverted, frame_success, committed_effect,
              created_address, precompile, top_level, canonical, decode_error)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,
                     $21,$22,$23,$24,true,$25)
             ON CONFLICT (instance_id, tx_hash, block_hash, path) DO UPDATE SET
               value = EXCLUDED.value, gas_used = EXCLUDED.gas_used,
               error = EXCLUDED.error, reverted = EXCLUDED.reverted,
               frame_success = EXCLUDED.frame_success,
               committed_effect = EXCLUDED.committed_effect,
               created_address = EXCLUDED.created_address, canonical = true,
               decode_error = EXCLUDED.decode_error",
        )
        .bind(instance_id)
        .bind(job.tx_hash.as_slice())
        .bind(job.block_hash.as_slice())
        .bind(job.block_number)
        .bind(&frame.path)
        .bind(&frame.parent_path)
        .bind(frame.depth as i32)
        .bind(frame.order_index as i32)
        .bind(&frame.call_type)
        .bind(frame.from.map(|a| a.as_slice().to_vec()))
        .bind(frame.to.map(|a| a.as_slice().to_vec()))
        .bind(frame.code_address.map(|a| a.as_slice().to_vec()))
        .bind(util::u256_to_dec(frame.value))
        .bind(&frame.input)
        .bind(frame.output.clone())
        .bind(frame.gas.map(util::u256_to_dec))
        .bind(frame.gas_used.map(util::u256_to_dec))
        .bind(&frame.error)
        .bind(frame.reverted)
        .bind(frame.frame_success)
        .bind(frame.committed_effect)
        .bind(frame.created_address.map(|a| a.as_slice().to_vec()))
        .bind(frame.precompile)
        .bind(frame.top_level)
        .bind(&note)
        .execute(&mut *txdb)
        .await?;

        if let Some(to) = frame.to {
            upsert_address(&mut txdb, instance_id, &to, job.block_number as u64).await?;
        }
        if let Some(from) = frame.from {
            upsert_address(&mut txdb, instance_id, &from, job.block_number as u64).await?;
        }

        if matches!(frame.call_type.as_str(), "CREATE" | "CREATE2") {
            let Some(created) = frame.created_address else {
                continue;
            };
            let succeeded = frame.frame_success && frame.committed_effect;
            if succeeded {
                ingest::upsert_contract_creation(
                    &mut txdb,
                    instance_id,
                    &created,
                    frame.from.as_ref(),
                    &job.tx_hash,
                    job.block_number as u64,
                )
                .await?;
                ingest::enqueue_job(
                    &mut txdb,
                    instance_id,
                    "token",
                    job.block_number as u64,
                    &job.block_hash,
                    Some(&job.tx_hash),
                    json!({"address": util::addr_opt_hex(Some(created))}),
                )
                .await?;
            } else {
                let error = frame
                    .error
                    .clone()
                    .unwrap_or_else(|| "creation was rolled back".to_string());
                sqlx::query(
                    "INSERT INTO creation_attempts
                     (instance_id, tx_hash, block_hash, block_number, trace_path, depth, creator,
                      init_code, init_code_len, predicted_address, succeeded, error, canonical)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,false,$11,true)
                     ON CONFLICT (instance_id, tx_hash, block_hash, trace_path) DO UPDATE SET
                       error = EXCLUDED.error, succeeded = false",
                )
                .bind(instance_id)
                .bind(job.tx_hash.as_slice())
                .bind(job.block_hash.as_slice())
                .bind(job.block_number)
                .bind(&frame.path)
                .bind(frame.depth as i32)
                .bind(frame.from.map(|a| a.as_slice().to_vec()))
                .bind(&frame.input)
                .bind(frame.input.len() as i32)
                .bind(created.as_slice().to_vec())
                .bind(error)
                .execute(&mut *txdb)
                .await?;
            }
        }
    }

    sqlx::query(
        "UPDATE index_jobs SET status='done', last_error=NULL, locked_by=NULL, locked_at=NULL, updated_at=now()
         WHERE id=$1",
    )
    .bind(job.id)
    .execute(&mut *txdb)
    .await?;

    txdb.commit().await?;

    Ok(())
}

async fn upsert_address(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    instance_id: i64,
    address: &Address,
    block: u64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO addresses (instance_id, address, first_seen_block, last_seen_block)
         VALUES ($1,$2,$3,$3)
         ON CONFLICT (instance_id, address) DO UPDATE SET
           last_seen_block = GREATEST(addresses.last_seen_block, EXCLUDED.last_seen_block),
           first_seen_block = LEAST(
             COALESCE(addresses.first_seen_block, EXCLUDED.first_seen_block),
             EXCLUDED.first_seen_block)",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(block as i64)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[allow(dead_code)]
fn value_of(row: &sqlx::postgres::PgRow) -> U256 {
    row.try_get::<bigdecimal::BigDecimal, _>("value")
        .ok()
        .map(|d| util::dec_to_u256_or_zero(&d))
        .unwrap_or(U256::ZERO)
}
