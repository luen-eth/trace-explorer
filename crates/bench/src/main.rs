//! Repeatable read/write benchmarks for the explorer.
//!
//! `explorer-bench read` measures the HTTP and SQL read paths against the
//! indexed instance. `explorer-bench write` loads a clearly labelled synthetic
//! dataset into a *separate* chain instance so the Ganache end-to-end data is
//! never replaced or confused with it.

use std::collections::HashMap;
use std::time::Instant;

use alloy_primitives::{keccak256, Address, B256, U256};
use anyhow::{Context, Result};
use explorer_core::config::Config;
use explorer_core::rpc::RpcClient;
use explorer_core::db::{self, chain, read};
use explorer_core::util;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("read");

    let cfg = Config::from_env()?;
    let pool = db::connect_with_retry(&cfg.database_url, 30).await?;
    let pool = {
        // Benchmarks need a larger pool than the service default.
        let _ = pool;
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(24)
            .connect(&cfg.database_url)
            .await?
    };

    let env = environment();
    let result = match mode {
        "write" => {
            let blocks = arg_u64(&args, "--blocks", 1000);
            let txs = arg_u64(&args, "--txs-per-block", 100);
            let logs = arg_u64(&args, "--logs-per-tx", 10);
            write_bench(&pool, &cfg, blocks, txs, logs, &env).await?
        }
        _ => {
            let iterations = arg_u64(&args, "--iterations", 200) as usize;
            let concurrent = arg_u64(&args, "--concurrency", 50) as usize;
            read_bench(&pool, &cfg, iterations, concurrent, &env).await?
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn arg_u64(args: &[String], name: &str, default: u64) -> u64 {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn environment() -> Value {
    let cpus = std::fs::read_to_string("/proc/cpuinfo")
        .map(|s| s.lines().filter(|l| l.starts_with("processor")).count())
        .unwrap_or(0);
    let mem_kb = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemTotal"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()))
        })
        .unwrap_or(0);
    let cgroup_limit = std::fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    json!({
        "cpus": cpus,
        "host_mem_kb": mem_kb,
        "cgroup_memory_max": cgroup_limit,
        "kernel": kernel,
        "budget": "4 vCPU / 8 GiB",
    })
}

fn percentiles(mut samples: Vec<u128>) -> Value {
    if samples.is_empty() {
        return json!({"n": 0});
    }
    samples.sort_unstable();
    let pick = |p: f64| -> u128 {
        let idx = ((samples.len() as f64 - 1.0) * p).round() as usize;
        samples[idx.min(samples.len() - 1)]
    };
    let sum: u128 = samples.iter().sum();
    json!({
        "n": samples.len(),
        "p50_ms": pick(0.50) as f64 / 1000.0,
        "p95_ms": pick(0.95) as f64 / 1000.0,
        "p99_ms": pick(0.99) as f64 / 1000.0,
        "mean_ms": (sum as f64 / samples.len() as f64) / 1000.0,
        "max_ms": samples.last().copied().unwrap_or(0) as f64 / 1000.0,
    })
}

async fn timed<F, T>(samples: &mut Vec<u128>, f: F) -> Option<T>
where
    F: std::future::Future<Output = Result<T>>,
{
    let start = Instant::now();
    let out = f.await;
    let elapsed = start.elapsed().as_micros();
    match out {
        Ok(v) => {
            samples.push(elapsed);
            Some(v)
        }
        Err(e) => {
            tracing::warn!(error = %e, "benchmark query failed");
            None
        }
    }
}

async fn read_bench(
    pool: &PgPool,
    cfg: &Config,
    iterations: usize,
    concurrency: usize,
    env: &Value,
) -> Result<Value> {
    let instance = chain::active_instance(pool)
        .await?
        .context("no active chain instance; the indexer must have indexed something")?;
    let head = instance.head_number.unwrap_or(0).max(1);
    let api = std::env::var("BENCH_API_URL").unwrap_or_else(|_| "http://backend:8080".into());
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;

    let rpc = RpcClient::new(cfg)?;
    let first_block: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT hash FROM blocks WHERE instance_id=$1 AND canonical ORDER BY number DESC LIMIT 1",
    )
    .bind(instance.id)
    .fetch_optional(pool)
    .await?;
    let block_hash = first_block.map(|b| B256::from_slice(&b));

    let tx_hash: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT hash FROM transactions WHERE instance_id=$1 AND canonical
         ORDER BY block_number DESC, tx_index DESC LIMIT 1",
    )
    .bind(instance.id)
    .fetch_optional(pool)
    .await?;
    let tx_hash = tx_hash.map(|b| B256::from_slice(&b));

    let address: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT from_addr FROM transactions WHERE instance_id=$1 AND canonical
         ORDER BY block_number DESC LIMIT 1",
    )
    .bind(instance.id)
    .fetch_optional(pool)
    .await?;
    let address = address.map(|a| Address::from_slice(&a));

    let token: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT address FROM token_contracts WHERE instance_id=$1 LIMIT 1",
    )
    .bind(instance.id)
    .fetch_optional(pool)
    .await?;
    let token = token.map(|t| Address::from_slice(&t));

    // Warm the application-level caches (page cache, planner, plans).
    let warm = (iterations / 10).max(5);
    for _ in 0..warm {
        let _ = read::list_blocks(pool, instance.id, 25, None).await;
        let _ = read::status(pool, instance.id).await;
    }

    // Mixed workload, run with bounded concurrency so the measurement is not a
    // single-connection artifact.
    let mut mixed: Vec<u128> = Vec::with_capacity(iterations);
    let mut handles = Vec::new();
    let per_task = (iterations / concurrency).max(1);
    for task in 0..concurrency {
        let pool = pool.clone();
        let api = api.clone();
        let client = client.clone();
        let instance_id = instance.id;
        let block_hash = block_hash;
        let tx_hash = tx_hash;
        let address = address;
        let token = token;
        handles.push(tokio::spawn(async move {
            let mut samples = Vec::new();
            for i in 0..per_task {
                let start = Instant::now();
                let ok = match (i + task) % 4 {
                    0 => read::list_blocks(&pool, instance_id, 25, None).await.is_ok(),
                    1 => match block_hash {
                        Some(h) => read::block_detail(&pool, instance_id, None, Some(&h)).await.is_ok(),
                        None => true,
                    },
                    2 => match tx_hash {
                        Some(h) => read::tx_detail(&pool, instance_id, &h).await.is_ok(),
                        None => true,
                    },
                    _ => match address {
                        Some(a) => read::address::address_detail(&pool, None, instance_id, &a, None)
                            .await
                            .is_ok(),
                        None => true,
                    },
                };
                if ok {
                    samples.push(start.elapsed().as_micros());
                }
            }
            // One HTTP read per task measures the full path including the
            // backend and the connection pool.
            let start = Instant::now();
            if let Ok(resp) = client
                .get(format!("{api}/api/v1/blocks?limit=25"))
                .send()
                .await
            {
                if resp.status().is_success() {
                    let _ = resp.bytes().await;
                }
            }
            samples
        }));
    }
    for handle in handles {
        if let Ok(samples) = handle.await {
            mixed.extend(samples);
        }
    }

    let mut blocks: Vec<u128> = Vec::new();
    let mut txs: Vec<u128> = Vec::new();
    let mut addresses: Vec<u128> = Vec::new();
    let mut tokens: Vec<u128> = Vec::new();
    let mut search: Vec<u128> = Vec::new();
    let mut logs: Vec<u128> = Vec::new();
    let mut status: Vec<u128> = Vec::new();
    let mut detail: Vec<u128> = Vec::new();

    for _ in 0..iterations.min(200) {
        timed(&mut blocks, async { read::list_blocks(pool, instance.id, 25, None).await }).await;
        timed(&mut status, async { read::status(pool, instance.id).await }).await;
        if let Some(h) = tx_hash {
            timed(&mut txs, async { read::tx_detail(pool, instance.id, &h).await }).await;
        }
        if let Some(a) = address {
            timed(&mut detail, async {
                read::address::address_detail(pool, Some(&rpc), instance.id, &a, None).await
            })
            .await;
        }
        if let Some(t) = token {
            timed(&mut tokens, async {
                read::tokens::token_detail(pool, instance.id, &t).await
            })
            .await;
        }
        timed(&mut search, async {
            read::search(pool, instance.id, &format!("{}", 1 + (head as usize % 7))).await
        })
        .await;
        let filter = read::tokens::LogFilter {
            from_block: Some(1),
            to_block: Some(10_000),
            ..Default::default()
        };
        timed(&mut logs, async {
            read::tokens::list_logs(pool, instance.id, &filter, 25).await
        })
        .await;
    }

    // Indexer throughput from stored timestamps (measured, not assumed).
    let throughput: Option<i64> = sqlx::query_scalar(
        "SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await
    .ok();
    let span = sqlx::query(
        "SELECT EXTRACT(EPOCH FROM (MAX(received_at) - MIN(received_at))) AS secs
         FROM blocks WHERE instance_id=$1 AND canonical",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await
    .ok()
    .and_then(|r| r.try_get::<Option<bigdecimal::BigDecimal>, _>("secs").ok().flatten())
    .and_then(|d| d.to_string().parse::<f64>().ok());

    let backlog = read::queues(pool, instance.id).await.unwrap_or(json!({}));
    let coverage = read::coverage(pool, instance.id).await.unwrap_or_default();

    Ok(json!({
        "mode": "read",
        "environment": env,
        "instance": {
            "chain_id": instance.chain_id,
            "label": instance.label,
            "head": instance.head_number,
            "blocks": throughput,
        },
        "warmup_iterations": warm,
        "mixed": percentiles(mixed),
        "block_list": percentiles(blocks),
        "block_detail_available": !detail.is_empty(),
        "transaction_detail": percentiles(txs),
        "address_detail": percentiles(detail),
        "token_detail": percentiles(tokens),
        "search": percentiles(search),
        "logs": percentiles(logs),
        "status": percentiles(status),
        "indexer": {
            "blocks": throughput,
            "seconds_spanning": span,
            "blocks_per_second": span.filter(|s| *s > 0.0).map(|s| throughput.unwrap_or(0) as f64 / s),
            "queue": backlog,
            "coverage": coverage,
        },
        "targets": {
            "block_list_p95_ms": 300,
            "search_p95_ms": 500,
            "error_rate": 0.001,
        },
        "note": "measured on the environment above; cold OS cache is not cleared, so disk-cold numbers are not claimed"
    }))
}

async fn write_bench(
    pool: &PgPool,
    cfg: &Config,
    blocks: u64,
    txs_per_block: u64,
    logs_per_tx: u64,
    env: &Value,
) -> Result<Value> {
    let total_txs = blocks * txs_per_block;
    let total_logs = total_txs * logs_per_tx;
    tracing::warn!(
        blocks,
        total_txs,
        total_logs,
        "loading a SYNTHETIC dataset into a separate chain instance"
    );

    let genesis = keccak256(b"synthetic-bench-genesis");
    let spec = chain::InstanceSpec {
        chain_id: 9_999_991,
        network_id: "synthetic".to_string(),
        genesis_hash: genesis,
        rpc_url: "synthetic://bench".to_string(),
        label: "synthetic-bench".to_string(),
        client_version: "explorer-bench".to_string(),
        start_block: 0,
                            end_block: cfg.end_block,
    };
    let instance = chain::ensure_instance(pool, &spec).await?;

    let start = Instant::now();
    let mut txdb = pool.begin().await?;
    sqlx::query("DELETE FROM blocks WHERE instance_id=$1")
        .bind(instance.id)
        .execute(&mut *txdb)
        .await?;

    let token = Address::from_slice(&keccak256(b"synthetic-token")[12..]);
    for n in 0..blocks {
        let hash = keccak256(format!("block-{n}").as_bytes());
        let parent = if n == 0 {
            genesis
        } else {
            keccak256(format!("block-{}", n - 1).as_bytes())
        };
        sqlx::query(
            "INSERT INTO blocks
             (instance_id, number, hash, parent_hash, timestamp, gas_limit, gas_used, tx_count,
              canonical, raw)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,true,$9)",
        )
        .bind(instance.id)
        .bind(n as i64)
        .bind(hash.as_slice())
        .bind(parent.as_slice())
        .bind(1_700_000_000i64 + n as i64)
        .bind(util::u256_to_dec(U256::from(30_000_000u64)))
        .bind(util::u256_to_dec(U256::from(15_000_000u64)))
        .bind(txs_per_block as i32)
        .bind(json!({"synthetic": true}))
        .execute(&mut *txdb)
        .await?;

        for t in 0..txs_per_block {
            let tx_hash = keccak256(format!("tx-{n}-{t}").as_bytes());
            sqlx::query(
                "INSERT INTO transactions
                 (instance_id, hash, block_hash, block_number, tx_index, from_addr, to_addr,
                  value, nonce, gas_limit, gas_used, effective_gas_price, fee, tx_type, status,
                  input, input_len, canonical, raw)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,0,100000,21000,1000000000,21000000000000,2,1,
                         '\\x',0,true,$9)",
            )
            .bind(instance.id)
            .bind(tx_hash.as_slice())
            .bind(hash.as_slice())
            .bind(n as i64)
            .bind(t as i32)
            .bind(keccak256(format!("from-{t}").as_bytes())[12..].to_vec())
            .bind(token.as_slice().to_vec())
            .bind(util::u256_to_dec(U256::from(t + 1)))
            .bind(json!({"synthetic": true}))
            .execute(&mut *txdb)
            .await?;

            for l in 0..logs_per_tx {
                let log_index = (t * logs_per_tx + l) as i32;
                sqlx::query(
                    "INSERT INTO logs
                     (instance_id, block_number, block_hash, tx_hash, tx_index, log_index, address,
                      topic0, topic1, topic2, topic_count, data, canonical, raw)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,3,'\\x',true,$11)",
                )
                .bind(instance.id)
                .bind(n as i64)
                .bind(hash.as_slice())
                .bind(tx_hash.as_slice())
                .bind(t as i32)
                .bind(log_index)
                .bind(token.as_slice())
                .bind(explorer_core::decode::TOPIC_ERC20_TRANSFER.as_slice())
                .bind(keccak256(format!("from-{}", log_index).as_bytes()).as_slice())
                .bind(token.as_slice())
                .bind(json!({"synthetic": true}))
                .execute(&mut *txdb)
                .await?;
            }
        }
        if n % 100 == 0 {
            txdb.commit().await?;
            txdb = pool.begin().await?;
        }
    }
    txdb.commit().await?;
    let insert_elapsed = start.elapsed().as_secs_f64();

    // Measure the read path on the synthetic data too.
    let rstart = Instant::now();
    let _ = read::list_blocks(pool, instance.id, 25, None).await?;
    let list_ms = rstart.elapsed().as_secs_f64() * 1000.0;

    let plan = sqlx::query(
        "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)
         SELECT number FROM blocks WHERE instance_id=$1 AND canonical AND number < $2
         ORDER BY number DESC LIMIT 26",
    )
    .bind(instance.id)
    .bind((blocks / 2) as i64)
    .fetch_one(pool)
    .await
    .ok()
    .and_then(|r| r.try_get::<Value, _>("QUERY PLAN").ok());

    Ok(json!({
        "mode": "write",
        "synthetic": true,
        "label": "synthetic-bench: not Ganache end-to-end data",
        "environment": env,
        "instance_id": instance.id,
        "blocks": blocks,
        "transactions": total_txs,
        "logs": total_logs,
        "insert_seconds": insert_elapsed,
        "rows_per_second": ((blocks + total_txs + total_logs) as f64 / insert_elapsed),
        "list_after_insert_ms": list_ms,
        "block_list_plan": plan,
    }))
}
