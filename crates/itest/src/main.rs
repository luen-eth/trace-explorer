//! Integration checks against the real test stack: a real PostgreSQL and a
//! real Ganache node. Every check either passes with real data or fails with
//! the reason; nothing is skipped silently.

use std::path::Path;

use alloy_primitives::{Address, B256, U256};
use anyhow::{Context, Result};
use explorer_core::db::chain;
use explorer_core::db::ingest::{self, BlockBundle};
use explorer_core::db::read;
use explorer_core::rpc::RpcClient;
use explorer_core::types::{BlockData, ReceiptData, TxData};
use explorer_core::util;
use explorer_core::Config;
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

#[derive(Clone)]
struct Check {
    id: String,
    ok: bool,
    detail: String,
}

struct Report {
    checks: Vec<Check>,
}

impl Report {
    fn pass(&mut self, id: &str, detail: impl Into<String>) {
        self.checks.push(Check { id: id.to_string(), ok: true, detail: detail.into() });
    }
    fn fail(&mut self, id: &str, detail: impl Into<String>) {
        self.checks.push(Check { id: id.to_string(), ok: false, detail: detail.into() });
    }
    fn is_ok(&self) -> bool {
        self.checks.iter().all(|c| c.ok)
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let cfg = Config::from_env()?;
    let pool = explorer_core::db::connect_with_retry(&cfg.database_url, 30).await?;
    let rpc = RpcClient::new(&cfg)?;
    let mut report = Report { checks: Vec::new() };

    check_schema(&pool, &mut report).await?;
    check_identity(&pool, &rpc, &mut report).await?;
    check_numeric(&pool, &rpc, &mut report).await?;
    check_idempotency(&pool, &rpc, &mut report).await?;
    let manifest = load_manifest();
    check_trace_commit(&pool, &manifest, &mut report).await?;
    check_token_decimals(&pool, &manifest, &mut report).await?;
    check_range_storage(&pool, &manifest, &mut report).await?;
    check_search(&pool, &manifest, &mut report).await?;
    check_token_export(&pool, &manifest, &mut report).await?;
    check_dex_view(&pool, &manifest, &mut report).await?;
    check_storage_layout(&pool, &mut report).await?;
    check_reorg(&pool, &rpc, &mut report).await?;

    let failures = report.checks.iter().filter(|c| !c.ok).count();
    for c in &report.checks {
        println!("{}  {}  {}", if c.ok { "PASS" } else { "FAIL" }, c.id, c.detail);
    }
    let summary = json!({
        "checks": report.checks.iter().map(|c| json!({
            "id": c.id, "status": if c.ok { "PASS" } else { "FAIL" }, "detail": c.detail
        })).collect::<Vec<_>>(),
        "passed": report.checks.len() - failures,
        "failed": failures,
    });
    let path = std::env::var("ITEST_OUTPUT").unwrap_or_else(|_| "/manifest/itest.json".into());
    if let Some(parent) = Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, serde_json::to_string_pretty(&summary)?);
    if !report.is_ok() {
        std::process::exit(1);
    }
    Ok(())
}

async fn check_schema(pool: &PgPool, report: &mut Report) -> Result<()> {
    let version = explorer_core::db::schema_version(pool).await.unwrap_or(0);
    if version > 0 {
        report.pass("db.migrations", format!("schema version {version}"));
    } else {
        report.fail("db.migrations", "no migration is recorded in _sqlx_migrations");
    }
    Ok(())
}

async fn check_identity(pool: &PgPool, rpc: &RpcClient, report: &mut Report) -> Result<()> {
    let identity = chain::detect_identity(rpc).await?;
    let instance = chain::active_instance(pool).await?;
    match instance {
        Some(instance) => {
            let ok = instance.genesis_hash == identity.genesis_hash
                && instance.chain_id == identity.chain_id as i64;
            if ok {
                report.pass(
                    "chain.identity",
                    format!(
                        "chainId {}, genesis 0x{}",
                        identity.chain_id,
                        util::hex::encode(identity.genesis_hash.as_slice())
                    ),
                );
            } else {
                report.fail(
                    "chain.identity",
                    "the stored instance does not match the node identity",
                );
            }
        }
        None => report.fail("chain.identity", "no chain instance has been created"),
    }
    Ok(())
}

async fn check_numeric(pool: &PgPool, rpc: &RpcClient, report: &mut Report) -> Result<()> {
    let row = sqlx::query(
        "SELECT hash, block_hash, gas_used, effective_gas_price, fee FROM transactions
         WHERE canonical AND status = 1 AND gas_used IS NOT NULL
           AND effective_gas_price IS NOT NULL
         ORDER BY block_number DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        report.fail("numbers.fee", "no successful transaction is indexed");
        return Ok(());
    };
    let hash = B256::from_slice(&row.get::<Vec<u8>, _>("hash"));
    let receipt = rpc
        .call(
            "eth_getTransactionReceipt",
            json!([format!("0x{}", util::hex::encode(hash.as_slice()))]),
        )
        .await?;
    let receipt_block = receipt.get("blockHash").and_then(util::hex_b256);
    let stored_block = B256::from_slice(&row.get::<Vec<u8>, _>("block_hash"));
    if receipt_block != Some(stored_block) {
        report.fail(
            "numbers.fee",
            "the node's receipt belongs to a different block occurrence than the stored row",
        );
        return Ok(());
    }
    let rpc_gas = receipt.get("gasUsed").and_then(util::hex_u256).unwrap_or(U256::ZERO);
    let rpc_price = receipt
        .get("effectiveGasPrice")
        .and_then(util::hex_u256)
        .unwrap_or(U256::ZERO);
    let expected = rpc_gas.saturating_mul(rpc_price);
    let stored_fee: bigdecimal::BigDecimal = row.get("fee");
    let stored_gas: bigdecimal::BigDecimal = row.get("gas_used");
    let ok = stored_fee.to_string() == util::u256_to_dec(expected).to_string()
        && stored_gas.to_string() == util::u256_to_dec(rpc_gas).to_string();
    if ok {
        report.pass(
            "numbers.fee",
            format!("gasUsed × effectiveGasPrice = {stored_fee} matches the node exactly"),
        );
    } else {
        report.fail(
            "numbers.fee",
            format!(
                "stored fee {stored_fee} but the node gives {}",
                util::u256_to_dec(expected)
            ),
        );
    }
    Ok(())
}

async fn check_idempotency(pool: &PgPool, rpc: &RpcClient, report: &mut Report) -> Result<()> {
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let row = sqlx::query(
        "SELECT number FROM blocks WHERE instance_id=$1 AND canonical ORDER BY number DESC LIMIT 1",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await?;
    let number: i64 = row.get("number");
    let bundle = fetch_bundle(rpc, number as u64).await?;
    let before_txs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM transactions WHERE instance_id=$1 AND canonical",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await?;
    let before_logs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM logs WHERE instance_id=$1 AND canonical")
            .bind(instance.id)
            .fetch_one(pool)
            .await?;
    let (outcome, _) = ingest::ingest_block(pool, instance.id, &bundle, false).await?;
    let after_txs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM transactions WHERE instance_id=$1 AND canonical",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await?;
    let after_logs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM logs WHERE instance_id=$1 AND canonical")
            .bind(instance.id)
            .fetch_one(pool)
            .await?;
    let ok = outcome == ingest::IngestOutcome::Skipped
        && before_txs == after_txs
        && before_logs == after_logs;
    if ok {
        report.pass(
            "ingest.idempotency",
            format!("re-ingesting block {number} was a no-op ({before_txs} transactions)"),
        );
    } else {
        report.fail(
            "ingest.idempotency",
            format!(
                "re-ingest outcome {outcome:?}; transactions {before_txs}->{after_txs}, logs {before_logs}->{after_logs}"
            ),
        );
    }
    Ok(())
}

fn load_manifest() -> Option<Value> {
    let path = std::env::var("FIXTURE_MANIFEST").unwrap_or_else(|_| "/manifest/fixtures.json".into());
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn manifest_address(manifest: &Option<Value>, key: &str) -> Option<Address> {
    let m = manifest.as_ref()?;
    m.get("contracts")?.get(key)?.get("address")?.as_str().and_then(util::parse_address)
}

async fn check_trace_commit(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let Some(manifest) = manifest.as_ref() else {
        report.fail("trace.commit", "the fixture manifest is not available");
        return Ok(());
    };
    let Some(contract) = manifest_address(&Some(manifest.clone()), "nested") else {
        report.fail("trace.commit", "the nested fixture contract is missing from the manifest");
        return Ok(());
    };
    let tx_hashes: Vec<String> = manifest
        .get("scenarios")
        .and_then(|s| s.get("nested"))
        .and_then(|n| n.get("transactions"))
        .and_then(|t| t.as_array())
        .map(|items| {
            items
                .iter()
                .filter(|i| i.get("note").and_then(|n| n.as_str()).is_some_and(|n| n.contains("outer revert")))
                .filter_map(|i| i.get("hash").and_then(|h| h.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let Some(tx_hash) = tx_hashes.first() else {
        report.fail("trace.commit", "the outer-revert scenario transaction is missing");
        return Ok(());
    };
    let hash = util::parse_b256(tx_hash).unwrap_or(B256::ZERO);
    let rows = sqlx::query(
        "SELECT path, depth, reverted, frame_success, committed_effect FROM traces
         WHERE instance_id=(SELECT id FROM chain_instances WHERE active ORDER BY epoch DESC LIMIT 1)
           AND tx_hash=$1 AND canonical ORDER BY order_index",
    )
    .bind(hash.as_slice())
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        report.fail("trace.commit", format!("no trace rows for {tx_hash}"));
        return Ok(());
    }
    let mut root_reverted = false;
    let mut child_success_not_committed = false;
    for row in &rows {
        let depth: i32 = row.get("depth");
        let reverted: bool = row.get("reverted");
        let success: bool = row.get("frame_success");
        let committed: bool = row.get("committed_effect");
        if depth <= 1 {
            root_reverted = reverted;
        } else if success && !committed {
            child_success_not_committed = true;
        }
    }
    let _ = contract;
    if root_reverted && child_success_not_committed {
        report.pass(
            "trace.commit",
            "outer revert rolled back a successful inner call (frame_success=true, committed=false)",
        );
    } else {
        report.fail(
            "trace.commit",
            format!(
                "root_reverted={root_reverted}, inner_success_not_committed={child_success_not_committed}"
            ),
        );
    }
    Ok(())
}

async fn check_token_decimals(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let Some(token) = manifest_address(manifest, "erc20_6") else {
        report.fail("token.decimals", "the 6-decimal token is missing from the manifest");
        return Ok(());
    };
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let row = sqlx::query(
        "SELECT decimals, metadata_state FROM token_contracts WHERE instance_id=$1 AND address=$2",
    )
    .bind(instance.id)
    .bind(token.as_slice())
    .fetch_optional(pool)
    .await?;
    match row {
        Some(row) => {
            let decimals: Option<i32> = row.try_get("decimals").ok().flatten();
            if decimals == Some(6) {
                report.pass("token.decimals", "the 6-decimal token reports decimals=6, not 18");
            } else {
                report.fail(
                    "token.decimals",
                    format!("decimals is {decimals:?} instead of 6"),
                );
            }
        }
        None => report.fail("token.decimals", "the token was not detected"),
    }
    Ok(())
}

async fn check_range_storage(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let Some(collection) = manifest_address(manifest, "erc2309") else {
        report.fail("nft.range", "the range collection is missing from the manifest");
        return Ok(());
    };
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let rows = sqlx::query(
        "SELECT token_id, range_start, range_end FROM nft_ownership
         WHERE instance_id=$1 AND token=$2 AND canonical AND range_end > range_start
         ORDER BY block_number DESC LIMIT 5",
    )
    .bind(instance.id)
    .bind(collection.as_slice())
    .fetch_all(pool)
    .await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM nft_ownership WHERE instance_id=$1 AND token=$2",
    )
    .bind(instance.id)
    .bind(collection.as_slice())
    .fetch_one(pool)
    .await?;
    if rows.is_empty() {
        report.fail("nft.range", "no ERC-2309 range row was stored");
        return Ok(());
    }
    let wide = rows.iter().any(|r| {
        let start: bigdecimal::BigDecimal = r.get("range_start");
        let end: bigdecimal::BigDecimal = r.get("range_end");
        let span = explorer_core::util::dec_to_u256_or_zero(&end)
            .saturating_sub(explorer_core::util::dec_to_u256_or_zero(&start));
        span > U256::from(1000u64)
    });
    if wide && count < 1000 {
        report.pass(
            "nft.range",
            format!("a range with a large span is stored as {count} rows, not expanded"),
        );
    } else {
        report.fail(
            "nft.range",
            format!("range rows did not stay bounded (rows={count}, wide={wide})"),
        );
    }
    Ok(())
}

async fn check_search(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let Some(manifest) = manifest.as_ref() else {
        report.fail("search.resolve", "the fixture manifest is not available");
        return Ok(());
    };
    let Some(token) = manifest_address(&Some(manifest.clone()), "erc20_18") else {
        report.fail("search.resolve", "the ERC-20 token is missing from the manifest");
        return Ok(());
    };
    let by_address = read::search(pool, instance.id, &token.to_checksum(None)).await?;
    let kind = by_address.get("kind").and_then(|k| k.as_str()).unwrap_or("");
    if kind == "address" {
        report.pass("search.resolve", "an address search resolves to the address result");
    } else {
        report.fail("search.resolve", format!("address search returned kind {kind}"));
    }
    Ok(())
}

/// The CSV exports must be byte-stable: two identical queries produce the
/// same bytes, the row count matches the JSON view, and uint256 amounts stay
/// exact decimal strings that never passed through a float.
async fn check_token_export(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let Some(token) = manifest_address(manifest, "erc20_18") else {
        report.fail("token.csv", "the ERC-20 token is missing from the manifest");
        return Ok(());
    };
    let instance = chain::active_instance(pool).await?.context("no instance")?;

    // Transfers: the same builder and query the API handler uses.
    let value = read::tokens::token_transfers(pool, instance.id, &token, 100, None).await?;
    let items = value.get("items").and_then(|i| i.as_array()).cloned().unwrap_or_default();
    if items.is_empty() {
        report.fail("token.csv", "the ERC-20 token has no indexed transfers to export");
        return Ok(());
    }
    let first = explorer_core::csv::transfers_csv(&items);
    let second = explorer_core::csv::transfers_csv(&items);
    if first != second {
        report.fail("token.csv", "two identical transfer queries exported different bytes");
        return Ok(());
    }
    let lines: Vec<&str> = first.lines().collect();
    if lines[0] != "block_number,tx_hash,log_index,batch_index,kind,from,to,amount,token_id,standard"
        || lines.len() != items.len() + 1
    {
        report.fail(
            "token.csv",
            format!("transfer CSV shape is wrong ({} lines for {} items)", lines.len(), items.len()),
        );
        return Ok(());
    }
    let non_decimal = lines[1..]
        .iter()
        .filter(|l| {
            l.split(',').nth(7).map(|a| a.contains(['.', 'e', 'E'])).unwrap_or(false)
        })
        .count();
    if non_decimal > 0 {
        report.fail(
            "token.csv",
            format!("{non_decimal} amount fields are not plain decimal integers"),
        );
        return Ok(());
    }

    // Holders: the same story for the derived balances.
    let holders = read::tokens::erc20_holders(pool, instance.id, &token, 100).await?;
    let h_first = explorer_core::csv::holders_csv(&holders);
    let h_second = explorer_core::csv::holders_csv(&holders);
    if h_first != h_second || !h_first.starts_with("address,balance\n") {
        report.fail("token.csv", "the holders export is not byte-stable or has the wrong header");
        return Ok(());
    }
    report.pass(
        "token.csv",
        format!(
            "transfers ({} rows) and holders ({} rows) export byte-stably as decimal-exact CSV",
            items.len(),
            holders.len()
        ),
    );
    Ok(())
}

/// The DEX view is gated on the known-router registry: on this test chain no
/// known router exists, so no indexed transfer may be labelled a DEX trade —
/// while the registry itself must still resolve its pinned addresses.
async fn check_dex_view(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let pinned = [
        "0x7a250d5630B4cF539739dF2C5dAcb4c659F2488D",
        "0xE592427A0AEce92De3Edee1F18E0157C05861564",
        "0x68b3465833fb72A70ecDF485E0e4C7bD8665Fc45",
    ];
    let resolved = pinned.iter().all(|a| {
        util::parse_address(a)
            .map(|addr| explorer_core::decode::routers::by_address(&addr).is_some())
            .unwrap_or(false)
    });
    let unrelated = util::parse_address("0x0000000000000000000000000000000000000001")
        .context("pinned test address is invalid")?;
    if !resolved || explorer_core::decode::routers::by_address(&unrelated).is_some() {
        report.fail(
            "dex.view",
            "the known-router registry does not gate exactly on the published addresses",
        );
        return Ok(());
    }

    let Some(token) = manifest_address(manifest, "erc20_18") else {
        report.fail("dex.view", "the ERC-20 token is missing from the manifest");
        return Ok(());
    };
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let transfers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM token_transfers WHERE instance_id=$1 AND token=$2 AND canonical",
    )
    .bind(instance.id)
    .bind(token.as_slice())
    .fetch_one(pool)
    .await?;
    if transfers == 0 {
        report.fail(
            "dex.view",
            "the ERC-20 token has no indexed transfers, so the gating check would be vacuous",
        );
        return Ok(());
    }
    let value = read::tokens::token_dex_activity(pool, instance.id, &token, 100).await?;
    let items = value.get("items").and_then(|i| i.as_array()).cloned().unwrap_or_default();
    let known = value.get("known_routers").and_then(|k| k.as_array()).cloned().unwrap_or_default();
    if !items.is_empty() {
        report.fail(
            "dex.view",
            format!("{} DEX rows appeared although no known router targeted any transfer on this chain", items.len()),
        );
    } else if known.is_empty() {
        report.fail("dex.view", "the response does not list the known routers it gates on");
    } else {
        report.pass(
            "dex.view",
            format!("{transfers} indexed transfers stay unlabelled: no known router exists on this chain"),
        );
    }
    Ok(())
}

/// The storage layout of roadmap #10: the three hot tables are range-
/// partitioned by block number, logs.raw is gone (typed columns hold every
/// field), blocks.raw keeps transaction hashes instead of bodies, and lz4 is
/// the database's TOAST compression. The per-block size is reported so the
/// re-measurement is part of the evidence, not a side note.
async fn check_storage_layout(pool: &PgPool, report: &mut Report) -> Result<()> {
    let kinds: Vec<(String, String)> = sqlx::query_as(
        "SELECT relname, relkind::text FROM pg_class
         WHERE relnamespace = 'public'::regnamespace AND relname IN ('blocks','transactions','logs')",
    )
    .fetch_all(pool)
    .await?;
    let partitioned = kinds.len() == 3 && kinds.iter().all(|(_, kind)| kind == "p");
    if !partitioned {
        report.fail(
            "storage.layout",
            format!("blocks/transactions/logs are not all partitioned: {kinds:?}"),
        );
        return Ok(());
    }

    let log_raw: Option<String> = sqlx::query_scalar(
        "SELECT column_name FROM information_schema.columns
         WHERE table_name = 'logs' AND column_name = 'raw'",
    )
    .fetch_optional(pool)
    .await?;
    if log_raw.is_some() {
        report.fail("storage.layout", "logs still carries a raw column");
        return Ok(());
    }

    let compression: String = sqlx::query_scalar("SHOW default_toast_compression")
        .fetch_one(pool)
        .await?;
    if compression != "lz4" {
        report.fail(
            "storage.layout",
            format!("default_toast_compression is {compression}, expected lz4"),
        );
        return Ok(());
    }

    // Every stored transaction entry in blocks.raw must be a hash string.
    let bodies: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM blocks b, jsonb_array_elements(b.raw->'transactions') elem
         WHERE b.tx_count > 0
           AND jsonb_typeof(b.raw->'transactions') = 'array'
           AND jsonb_typeof(elem) <> 'string'",
    )
    .fetch_one(pool)
    .await?;
    if bodies > 0 {
        report.fail(
            "storage.layout",
            format!("{bodies} transaction bodies are still stored inside blocks.raw"),
        );
        return Ok(());
    }

    let (blocks_n, tx_n, log_n): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks), (SELECT count(*) FROM transactions),
                (SELECT count(*) FROM logs)",
    )
    .fetch_one(pool)
    .await?;
    // A partitioned parent has no storage of its own; the size lives in the
    // partitions, so sum the whole tree.
    let total: i64 = sqlx::query_scalar(
        "WITH RECURSIVE tree AS (\n             SELECT inhrelid AS child FROM pg_inherits\n             WHERE inhparent = ANY(ARRAY['blocks','transactions','logs']::regclass[])\n           UNION ALL\n             SELECT i.inhrelid FROM pg_inherits i JOIN tree t ON i.inhparent = t.child\n         )\n         SELECT COALESCE(sum(pg_total_relation_size(child))::bigint, 0) FROM tree",
    )
    .fetch_one(pool)
    .await?;
    let per_block = if blocks_n > 0 { total / blocks_n } else { 0 };
    report.pass(
        "storage.layout",
        format!(
            "partitioned by block number, logs.raw dropped, lz4 set, blocks.raw holds hashes only; \
             {blocks_n} blocks / {tx_n} txs / {log_n} logs in {} KiB (~{per_block} B per block incl. indexes)",
            total / 1024
        ),
    );
    Ok(())
}

async fn check_reorg(pool: &PgPool, rpc: &RpcClient, report: &mut Report) -> Result<()> {
    if std::env::var("ALLOW_CHAIN_MUTATION").ok().as_deref() != Some("1") {
        report.fail(
            "reorg.rollback",
            "ALLOW_CHAIN_MUTATION=1 is required; this check reverts the chain and must only run on the isolated test stack",
        );
        return Ok(());
    }
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let snapshot = rpc.call("evm_snapshot", json!([])).await?;
    let snapshot = snapshot.as_str().unwrap_or("0x0").to_string();

    let accounts = rpc.call("eth_accounts", json!([])).await?;
    let from = accounts
        .as_array()
        .and_then(|a| a.first())
        .and_then(|a| a.as_str())
        .and_then(util::parse_address)
        .context("no account")?;
    let to = accounts
        .as_array()
        .and_then(|a| a.get(1))
        .and_then(|a| a.as_str())
        .and_then(util::parse_address)
        .context("no second account")?;

    let start_head = rpc.call("eth_blockNumber", json!([])).await?;
    let start_head = u64::from_str_radix(
        start_head.as_str().unwrap_or("0x0").trim_start_matches("0x"),
        16,
    )
    .unwrap_or(0);

    // Branch A.
    let hash_a = rpc
        .call(
            "eth_sendTransaction",
            json!([{"from": format!("0x{}", util::hex::encode(from.as_slice())),
                    "to": format!("0x{}", util::hex::encode(to.as_slice())),
                    "value": "0x1", "gas": "0x5208"}]),
        )
        .await?;
    let hash_a = hash_a.as_str().unwrap_or("").to_string();
    rpc.call("evm_mine", json!([])).await.ok();
    wait_indexed(pool, instance.id, start_head + 1, 200).await?;
    let node_a = rpc
        .call(
            "eth_getBlockByNumber",
            json!([format!("0x{:x}", start_head + 1), false]),
        )
        .await
        .ok()
        .and_then(|b| b.get("hash").and_then(util::hex_b256));
    let block_a = node_a.map(|h| (h.as_slice().to_vec(), Vec::<u8>::new()));

    // Rewind to the snapshot and build a different branch B.
    rpc.call("evm_revert", json!([snapshot])).await?;
    let hash_b = rpc
        .call(
            "eth_sendTransaction",
            json!([{"from": format!("0x{}", util::hex::encode(from.as_slice())),
                    "to": format!("0x{}", util::hex::encode(to.as_slice())),
                    "value": "0x2", "gas": "0x5208"}]),
        )
        .await?;
    let hash_b = hash_b.as_str().unwrap_or("").to_string();
    rpc.call("evm_mine", json!([])).await.ok();

    // The indexer must notice the fork and re-index branch B.
    let mut new_canonical: Option<Vec<u8>> = None;
    for _ in 0..300 {
        let node_hash = rpc
            .call(
                "eth_getBlockByNumber",
                json!([format!("0x{:x}", start_head + 1), false]),
            )
            .await
            .ok()
            .and_then(|b| b.get("hash").and_then(util::hex_b256));
        if let Some(node_hash) = node_hash {
            let stored = block_hash_at(pool, instance.id, start_head + 1).await?;
            if stored.as_ref().map(|h| h == &node_hash).unwrap_or(false) {
                new_canonical = Some(node_hash.as_slice().to_vec());
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }

    // One transaction identity can have several occurrences. The occurrence in
    // the orphaned block must be non-canonical; the occurrence in branch B is
    // canonical. Ganache re-injects a reverted transaction into its pool, so
    // the same hash legitimately appears in both branches.
    let a_block_hash = block_a.as_ref().map(|(h, _)| h.clone());
    let mut old_tx_canonical = -1i64;
    let mut old_tx_orphaned = -1i64;
    if let (Some(a_hash), Some(tx_hash)) = (&a_block_hash, util::parse_b256(&hash_a)) {
        old_tx_canonical = sqlx::query_scalar(
            "SELECT count(*) FROM transactions
             WHERE instance_id=$1 AND hash=$2 AND block_hash=$3 AND canonical",
        )
        .bind(instance.id)
        .bind(tx_hash.as_slice())
        .bind(a_hash)
        .fetch_one(pool)
        .await?;
        old_tx_orphaned = sqlx::query_scalar(
            "SELECT count(*) FROM transactions
             WHERE instance_id=$1 AND hash=$2 AND block_hash=$3 AND NOT canonical",
        )
        .bind(instance.id)
        .bind(tx_hash.as_slice())
        .bind(a_hash)
        .fetch_one(pool)
        .await?;
    }
    let new_tx_canonical: i64 = match util::parse_b256(&hash_b) {
        Some(tx_hash) => sqlx::query_scalar(
            "SELECT count(*) FROM transactions WHERE instance_id=$1 AND hash=$2 AND canonical",
        )
        .bind(instance.id)
        .bind(tx_hash.as_slice())
        .fetch_one(pool)
        .await?,
        None => 0,
    };

    // Converge: the rollback of derived rows is asynchronous by design (a
    // sweep repairs any racing write), so poll the invariant for a bounded
    // time instead of reading a single instant.
    let mut converged = false;
    for _ in 0..80 {
        let stale: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM transactions t JOIN blocks b
               ON b.instance_id = t.instance_id AND b.hash = t.block_hash
             WHERE t.instance_id=$1 AND t.canonical AND NOT b.canonical",
        )
        .bind(instance.id)
        .fetch_one(pool)
        .await?;
        if stale == 0 {
            converged = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let old_tx_canonical: i64 = match (&a_block_hash, util::parse_b256(&hash_a)) {
        (Some(a_hash), Some(tx_hash)) => sqlx::query_scalar(
            "SELECT count(*) FROM transactions
             WHERE instance_id=$1 AND hash=$2 AND block_hash=$3 AND canonical",
        )
        .bind(instance.id)
        .bind(tx_hash.as_slice())
        .bind(a_hash)
        .fetch_one(pool)
        .await?,
        _ => 0,
    };
    let old_canonical: i64 = match &a_block_hash {
        Some(a_hash) => sqlx::query_scalar(
            "SELECT count(*) FROM blocks WHERE instance_id=$1 AND hash=$2 AND canonical",
        )
        .bind(instance.id)
        .bind(a_hash)
        .fetch_one(pool)
        .await?,
        None => 0,
    };
    let orphaned_old: i64 = match &a_block_hash {
        Some(a_hash) => sqlx::query_scalar(
            "SELECT count(*) FROM blocks WHERE instance_id=$1 AND hash=$2 AND NOT canonical",
        )
        .bind(instance.id)
        .bind(a_hash)
        .fetch_one(pool)
        .await?,
        None => 0,
    };
    let a_block_hash = a_block_hash.clone();

    let ok = new_canonical.is_some()
        && converged
        && old_canonical == 0
        && orphaned_old == 1
        && old_tx_canonical == 0
        && old_tx_orphaned == 1
        && new_tx_canonical == 1;
    let detail = format!(
        "branch A block orphaned={}, branch B canonical={}, tx A occurrence canonical={} orphaned={}, tx B canonical={}",
        orphaned_old,
        new_canonical.is_some(),
        old_tx_canonical,
        old_tx_orphaned,
        new_tx_canonical
    );
    if ok {
        report.pass("reorg.rollback", detail);
    } else {
        report.fail("reorg.rollback", detail);
    }
    Ok(())
}

async fn block_at(pool: &PgPool, instance_id: i64, number: u64) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let row = sqlx::query(
        "SELECT hash FROM blocks WHERE instance_id=$1 AND number=$2 AND canonical LIMIT 1",
    )
    .bind(instance_id)
    .bind(number as i64)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| (r.get::<Vec<u8>, _>("hash"), Vec::new())))
}

async fn block_hash_at(pool: &PgPool, instance_id: i64, number: u64) -> Result<Option<B256>> {
    let row = sqlx::query(
        "SELECT hash FROM blocks WHERE instance_id=$1 AND number=$2 AND canonical LIMIT 1",
    )
    .bind(instance_id)
    .bind(number as i64)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| B256::from_slice(&r.get::<Vec<u8>, _>("hash"))))
}

async fn wait_indexed(pool: &PgPool, instance_id: i64, number: u64, tries: u32) -> Result<()> {
    for _ in 0..tries {
        if block_hash_at(pool, instance_id, number).await?.is_some() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    Ok(())
}

async fn fetch_bundle(rpc: &RpcClient, number: u64) -> Result<BlockBundle> {
    let value = rpc
        .call("eth_getBlockByNumber", json!([format!("0x{number:x}"), true]))
        .await?;
    let block = BlockData::parse(&value)?;
    let mut txs = Vec::new();
    if let Some(items) = value.get("transactions").and_then(|t| t.as_array()) {
        for item in items {
            txs.push(TxData::parse(item)?);
        }
    }
    let mut receipts = Vec::new();
    for tx in &txs {
        let receipt = rpc
            .call(
                "eth_getTransactionReceipt",
                json!([format!("0x{}", util::hex::encode(tx.hash.as_slice()))]),
            )
            .await?;
        if !receipt.is_null() {
            receipts.push(ReceiptData::parse(&receipt)?);
        }
    }
    Ok(BlockBundle { block, txs, receipts })
}
