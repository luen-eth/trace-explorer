mod backfill;
mod health;
mod jobs;
mod worker_stats;
mod worker_token;
mod worker_trace;

use std::sync::Arc;

use anyhow::{Context, Result};
use explorer_core::capabilities;
use explorer_core::config::Config;
use explorer_core::db::{self, chain};
use explorer_core::rpc::RpcClient;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")),
        )
        .with_target(true)
        .init();

    let cfg = Arc::new(Config::from_env()?);
    let pool = db::connect_with_retry(&cfg.database_url, 30).await?;
    db::migrate(&pool).await?;

    let rpc = RpcClient::new(&cfg)?;
    let identity = chain::detect_identity(&rpc).await.context(
        "the configured RPC endpoint must be reachable: check RPC_HTTP_URL (inside Docker \
         'localhost' is the container, not the host)",
    )?;
    tracing::info!(
        chain_id = identity.chain_id,
        network_id = %identity.network_id,
        genesis = %format!("0x{}", explorer_core::util::hex::encode(identity.genesis_hash.as_slice())),
        head = identity.head_number,
        client = %identity.client_version,
        "connected to node"
    );

    let start_block = match cfg.start_from_head {
        Some(offset) => identity.head_number.saturating_sub(offset),
        None => cfg.start_block.unwrap_or(0),
    };
    let instance = chain::ensure_instance(
        &pool,
        &chain::InstanceSpec {
            chain_id: identity.chain_id,
            network_id: identity.network_id.clone(),
            genesis_hash: identity.genesis_hash,
            rpc_url: cfg.rpc_http_url.clone(),
            label: cfg.chain_label.clone(),
            client_version: identity.client_version.clone(),
            start_block,
            end_block: cfg.end_block,
        },
    )
    .await?;

    // Apply the same atomic branch and checkpoint recovery before workers
    // start as we do during a live reorg. An RPC failure leaves both intact.
    let head = backfill::node_head(&rpc).await?;
    chain::set_head(&pool, instance.id, head.number, &head.hash, head.timestamp).await?;
    backfill::resolve_reorg(
        &pool,
        &rpc,
        instance.id,
        instance.start_block.max(0) as u64,
        cfg.reorg_depth,
        &head,
    )
    .await
    .context("checking the stored checkpoint at startup")?;

    // Record what the node can really do before indexing anything.
    let caps = if cfg.probe_capabilities {
        capabilities::probe(&rpc).await
    } else {
        tracing::warn!(
            "capability probing is disabled (PROBE_CAPABILITIES=false); capabilities are reported as not probed"
        );
        Vec::new()
    };
    for cap in &caps {
        sqlx::query(
            "INSERT INTO rpc_capabilities (instance_id, method, variant, status, detail, probed_at)
             VALUES ($1,$2,$3,$4,$5,now())
             ON CONFLICT (instance_id, method, variant) DO UPDATE SET
               status = EXCLUDED.status, detail = EXCLUDED.detail, probed_at = now()",
        )
        .bind(instance.id)
        .bind(&cap.method)
        .bind(&cap.variant)
        .bind(&cap.status)
        .bind(&cap.detail)
        .execute(&pool)
        .await?;
    }
    tracing::info!(
        supported = caps.iter().filter(|c| c.status == "supported").count(),
        unsupported = caps.iter().filter(|c| c.status == "unsupported").count(),
        "rpc capability probe finished"
    );

    // Ganache answers debug_traceTransaction with structLogs regardless of the
    // tracer option, so "supported" means the structLogs path, which is what
    // the indexer uses.
    // A fresh chain has no transaction to probe with, so an unknown capability
    // must not silently disable tracing: only an explicit "unsupported" does.
    let trace_unsupported = caps.iter().any(|c| {
        c.method == "debug_traceTransaction"
            && c.variant == "structLogs"
            && c.status == "unsupported"
    });
    let disabled_reason = if !cfg.trace_enabled {
        Some("trace enrichment is disabled by configuration (TRACE_ENABLED=false)")
    } else if !cfg.probe_capabilities {
        Some("capability probing was disabled for this run, so trace enrichment is off")
    } else if trace_unsupported {
        Some("the node reported debug_traceTransaction as unavailable")
    } else {
        None
    };
    let trace_enabled = disabled_reason.is_none();
    let mut tx = pool.begin().await?;
    if let Some(reason) = disabled_reason {
        tracing::warn!(reason, "trace enrichment disabled");
        sqlx::query("DELETE FROM index_jobs WHERE instance_id=$1 AND kind='trace' AND status<>'done'")
            .bind(instance.id)
            .execute(&mut *tx)
            .await?;
    }
    // A previous run may have used different options or a less capable node.
    sqlx::query(
        "INSERT INTO enrichment_coverage
           (instance_id, kind, as_of_block, complete_through, supported, detail)
         VALUES ($1,'trace',0,0,$2,$3)
         ON CONFLICT (instance_id, kind) DO UPDATE SET
           supported = EXCLUDED.supported, detail = EXCLUDED.detail, updated_at = now()",
    )
    .bind(instance.id)
    .bind(if trace_enabled { "supported" } else { "unsupported" })
    .bind(disabled_reason)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    // A startup rollback or a changed trace setting can leave no new blocks
    // to ingest. Refresh the counters even on a quiet or completed chain.
    worker_stats::refresh_coverage(&pool, instance.id).await?;

    {
        let pool = pool.clone();
        let instance_id = instance.id;
        let port = std::env::var("HEALTH_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(8081);
        tokio::spawn(async move { health::serve(port, pool, instance_id).await });
    }

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let mut handles = Vec::new();
    let (changes, updates) = watch::channel(());

    {
        let changes = changes.clone();
        let cfg = cfg.clone();
        let pool = pool.clone();
        let rpc = rpc.clone();
        let rx = shutdown_rx.clone();
        let instance_id = instance.id;
        handles.push(tokio::spawn(async move {
            backfill::run(cfg, pool, rpc, instance_id, trace_enabled, changes, rx).await
        }));
    }
    if trace_enabled {
        for worker in 0..cfg.trace_concurrency.max(1) {
            let changes = changes.clone();
            let pool = pool.clone();
            let rpc = rpc.clone();
            let rx = shutdown_rx.clone();
            let instance_id = instance.id;
            handles.push(tokio::spawn(async move {
                worker_trace::run(pool, rpc, instance_id, worker as u32, changes, rx).await
            }));
        }
    }
    for worker in 0..cfg.enrichment_concurrency.max(1) {
        let changes = changes.clone();
        let pool = pool.clone();
        let rpc = rpc.clone();
        let rx = shutdown_rx.clone();
        let instance_id = instance.id;
        handles.push(tokio::spawn(async move {
            worker_token::run(pool, rpc, instance_id, worker as u32, changes, rx).await
        }));
    }
    {
        let cfg = cfg.clone();
        let pool = pool.clone();
        let rx = shutdown_rx.clone();
        let instance_id = instance.id;
        handles.push(tokio::spawn(async move {
            worker_stats::run(pool, instance_id, cfg.poll_interval, updates, rx).await
        }));
    }

    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => tracing::info!("SIGINT received, shutting down"),
        _ = sigterm.recv() => tracing::info!("SIGTERM received, shutting down"),
        _ = async {
            for h in handles {
                let _ = h.await;
            }
        } => tracing::warn!("all indexer tasks finished unexpectedly"),
    }
    let _ = shutdown_tx.send(true);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    Ok(())
}
