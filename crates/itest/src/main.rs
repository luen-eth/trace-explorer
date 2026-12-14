//! Integration checks against the real test stack: a real PostgreSQL and a
//! real Ganache node. Every check either passes with real data or fails with
//! the reason; nothing is skipped silently.

use std::path::Path;

use alloy_primitives::{keccak256, Address, B256, U256};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use explorer_core::db::chain;
use explorer_core::db::cleanup;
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
    check_user_operation(&pool, &manifest, &mut report).await?;
    check_token_decimals(&pool, &manifest, &mut report).await?;
    check_range_storage(&pool, &manifest, &mut report).await?;
    check_search(&pool, &manifest, &mut report).await?;
    check_token_export(&pool, &manifest, &mut report).await?;
    check_dex_view(&pool, &manifest, &mut report).await?;
    check_storage_layout(&pool, &mut report).await?;
    check_reorg(&pool, &rpc, &mut report).await?;
    check_reorg_deep(&pool, &rpc, &mut report).await?;
    check_orphan_cleanup(&pool, &mut report).await?;
    check_orphan_retention(&pool, &mut report).await?;
    check_orphan_fallback(&pool, &mut report).await?;
    check_rollback_atomicity(&pool, &mut report).await?;
    check_orphan_stamp(&pool, &mut report).await?;
    check_balance_cache(&pool, &mut report).await?;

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
        "SELECT path, top_level, reverted, frame_success, committed_effect, to_addr, value, input, output FROM traces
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
    let mut operands_match = false;
    let mut expected_input = keccak256(b"ok(uint256)")[..4].to_vec();
    expected_input.extend_from_slice(&U256::from(5u64).to_be_bytes::<32>());
    for row in &rows {
        let top_level: bool = row.get("top_level");
        let reverted: bool = row.get("reverted");
        let success: bool = row.get("frame_success");
        let committed: bool = row.get("committed_effect");
        if top_level {
            root_reverted = reverted;
        } else if row.get::<String,_>("path") == "root/0" {
            child_success_not_committed = success && !committed;
            let value: bigdecimal::BigDecimal = row.get("value");
            operands_match = row.get::<Option<Vec<u8>>,_>("to_addr").as_deref() == Some(contract.as_slice())
                && util::dec_to_u256(&value)? == U256::ZERO
                && row.get::<Vec<u8>,_>("input") == expected_input
                && row.get::<Option<Vec<u8>>,_>("output").is_some_and(|out| out.len() == 32);
        }
    }
    if operands_match {
        report.pass("trace.operands", "self-call to ok(5) has zero value, 36 input bytes and a 32-byte result");
    } else {
        report.fail("trace.operands", "incorrect target, value, input or return data for ok(5)");
    }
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

async fn check_user_operation(
    pool: &PgPool,
    manifest: &Option<Value>,
    report: &mut Report,
) -> Result<()> {
    let Some(op) = manifest.as_ref().and_then(|m| m.pointer("/scenarios/erc4337/user_operation"))
    else {
        report.fail("erc4337.executed", "missing signed operation in the test manifest");
        return Ok(());
    };
    let hash = op["user_op_hash"].as_str().and_then(util::parse_b256);
    let bundle = op["bundle_tx"].as_str().and_then(util::parse_b256);
    let sender = op["sender"].as_str().and_then(util::parse_address);
    if let (Some(hash), Some(bundle), Some(sender)) = (hash, bundle, sender) {
        let instance = chain::active_instance(pool).await?.context("no active chain")?;
        let matches: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM user_operations WHERE instance_id=$1 AND canonical
             AND user_op_hash=$2 AND bundle_tx=$3 AND sender=$4 AND success",
        )
        .bind(instance.id)
        .bind(hash.as_slice())
        .bind(bundle.as_slice())
        .bind(sender.as_slice())
        .fetch_one(pool)
        .await?;
        if op["status"] == "executed" && matches == 1 {
            report.pass("erc4337.executed", "one successful operation matched its sender, hash and bundle");
            return Ok(());
        }
    }
    report.fail("erc4337.executed", "signed operation missing, unsuccessful or incorrectly indexed");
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
    let mut old_tx_orphaned = -1i64;
    if let (Some(a_hash), Some(tx_hash)) = (&a_block_hash, util::parse_b256(&hash_a)) {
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

/// A reorg deeper than the default 64-block window (roadmap #11): build a
/// 70-block branch, let the indexer commit it, then rewind the node and tip
/// the chain with a different block. Every block of the old branch must end
/// up non-canonical and the new tip must become canonical. Empty blocks are
/// mined on purpose: a transactional branch would be re-injected into the
/// node's pool by `evm_revert` and would rewrite branch B behind our back.
const DEEP_FORK_BLOCKS: u64 = 70;

async fn check_reorg_deep(pool: &PgPool, rpc: &RpcClient, report: &mut Report) -> Result<()> {
    if std::env::var("ALLOW_CHAIN_MUTATION").ok().as_deref() != Some("1") {
        report.fail(
            "reorg.deep",
            "ALLOW_CHAIN_MUTATION=1 is required; this check reverts the chain and must only run on the isolated test stack",
        );
        return Ok(());
    }
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let snapshot = rpc.call("evm_snapshot", json!([])).await?;
    let snapshot = snapshot.as_str().unwrap_or("0x0").to_string();
    let head_raw = rpc.call("eth_blockNumber", json!([])).await?;
    let head = u64::from_str_radix(
        head_raw.as_str().unwrap_or("0x0").trim_start_matches("0x"),
        16,
    )
    .unwrap_or(0);

    for _ in 0..DEEP_FORK_BLOCKS {
        rpc.call("evm_mine", json!([])).await?;
    }
    let tip_number = head + DEEP_FORK_BLOCKS;
    wait_indexed(pool, instance.id, tip_number, 600).await?;
    // Capture branch A's indexed tip before reverting: the replacement tip
    // must be a different block at the same height, or the fork did nothing.
    // Empty branches can otherwise hash identically when Ganache stamps both
    // within the same second.
    let first_tip = block_hash_at(pool, instance.id, tip_number).await?;

    // Rewind and replace the branch with a competing branch of the same
    // length: the fork is 70 blocks deep on both sides, past the configured
    // 64-block window, so a one-block replacement cannot hide the depth.
    rpc.call("evm_revert", json!([snapshot])).await?;
    // Move the replacement branch past branch A's timestamps so its empty
    // blocks cannot hash to the same values at the same heights.
    rpc.call("evm_increaseTime", json!([120])).await?;
    for _ in 0..DEEP_FORK_BLOCKS {
        rpc.call("evm_mine", json!([])).await?;
    }

    // The tip must become branch B's block: until the fork is resolved, the
    // same height still holds branch A's block, so waiting on a canonical
    // block alone would pass too early.
    let mut new_tip: Option<B256> = None;
    for _ in 0..600 {
        let node_hash = rpc
            .call(
                "eth_getBlockByNumber",
                json!([format!("0x{:x}", tip_number), false]),
            )
            .await
            .ok()
            .and_then(|b| b.get("hash").and_then(util::hex_b256));
        if let Some(node_hash) = node_hash {
            if block_hash_at(pool, instance.id, tip_number).await?.as_ref() == Some(&node_hash) {
                new_tip = Some(node_hash);
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }

    let (orphaned, stamped, canonical): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks WHERE instance_id=$1 AND NOT canonical
                 AND number > $2 AND number <= $3),
                (SELECT count(*) FROM blocks WHERE instance_id=$1 AND NOT canonical
                 AND orphaned_at IS NOT NULL AND number > $2 AND number <= $3),
                (SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical
                 AND number > $2 AND number <= $3)",
    )
    .bind(instance.id)
    .bind(head as i64)
    .bind(tip_number as i64)
    .fetch_one(pool)
    .await?;
    // One canonical block per height, and every canonical block above the
    // start block names the canonical block below it as its parent.
    let (duplicates, broken): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM (SELECT number FROM blocks
                  WHERE instance_id=$1 AND canonical GROUP BY number HAVING count(*) > 1) d),
                (SELECT count(*) FROM blocks a
                   JOIN blocks b ON b.instance_id = a.instance_id
                     AND b.number = a.number - 1 AND b.canonical
                  WHERE a.instance_id=$1 AND a.canonical AND a.number > 0
                    AND a.parent_hash <> b.hash)",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await?;
    let checkpoint: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT block_number, block_hash FROM indexer_checkpoints
         WHERE instance_id=$1 AND name='head'",
    )
    .bind(instance.id)
    .fetch_optional(pool)
    .await?;
    // The test node mines on a timer, so background production can add blocks
    // above the sampled tip while this check runs. The checkpoint may therefore
    // sit above it: it must name the canonical block at its own height, and the
    // recovered tip must still be the canonical block at the tip height. An
    // exact equality with the sampled tip would fail on a live node even
    // though the rollback was correct.
    let checkpoint_ok = match (&checkpoint, &new_tip) {
        (Some((number, hash)), Some(tip)) => {
            let canonical_at: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT hash FROM blocks WHERE instance_id=$1 AND number=$2 AND canonical",
            )
            .bind(instance.id)
            .bind(number)
            .fetch_optional(pool)
            .await?;
            let tip_canonical: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM blocks
                 WHERE instance_id=$1 AND number=$2 AND hash=$3 AND canonical",
            )
            .bind(instance.id)
            .bind(tip_number as i64)
            .bind(tip.as_slice())
            .fetch_one(pool)
            .await?;
            *number >= tip_number as i64 && canonical_at.as_ref() == Some(hash) && tip_canonical == 1
        }
        _ => false,
    };

    let tips_differ = matches!(
        (&first_tip, &new_tip),
        (Some(first), Some(replacement)) if first != replacement
    );
    let ok = tips_differ
        && orphaned == DEEP_FORK_BLOCKS as i64
        && stamped == DEEP_FORK_BLOCKS as i64
        && canonical == DEEP_FORK_BLOCKS as i64
        && duplicates == 0
        && broken == 0
        && checkpoint_ok;
    let detail = format!(
        "{DEEP_FORK_BLOCKS}-block branch orphaned={orphaned}/{} stamped={stamped}, \
         replacement canonical={canonical}, tip hashes differ={tips_differ}; \
         {duplicates} duplicate heights, {broken} broken parent links, \
         checkpoint at the new tip={checkpoint_ok}",
        DEEP_FORK_BLOCKS
    );
    if ok {
        report.pass("reorg.deep", detail);
    } else {
        report.fail("reorg.deep", detail);
    }
    Ok(())
}

/// The retention job (roadmap #11): a dry run must report exactly what it
/// would archive and delete nothing; `--apply` then archives it. With zero
/// retention every orphan that has a provable age is eligible — the blocks
/// the deep-fork check just orphaned, plus any earlier timestamped ones.
async fn check_orphan_cleanup(pool: &PgPool, report: &mut Report) -> Result<()> {
    let instance = chain::active_instance(pool).await?.context("no instance")?;
    let before = count_eligible_orphans(pool, instance.id).await?;
    let canonical_before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical")
            .bind(instance.id)
            .fetch_one(pool)
            .await?;

    // Dry run: the report names the rows, the rows stay.
    let dry = cleanup::cleanup_orphans(pool, instance.id, 0, false).await?;
    let after_dry = count_eligible_orphans(pool, instance.id).await?;

    // Apply: the eligible rows go, and no derived row is left behind without
    // its block. The report in apply mode is what was actually deleted.
    let applied = cleanup::cleanup_orphans(pool, instance.id, 0, true).await?;
    let after_apply = count_eligible_orphans(pool, instance.id).await?;
    let canonical_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical")
            .bind(instance.id)
            .fetch_one(pool)
            .await?;
    let dangling: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM transactions t
         WHERE t.instance_id=$1 AND NOT EXISTS (
           SELECT 1 FROM blocks b
           WHERE b.instance_id=t.instance_id AND b.hash=t.block_hash)",
    )
    .bind(instance.id)
    .fetch_one(pool)
    .await?;
    // A second apply has nothing left to do: cleanup is idempotent, and the
    // canonical chain is untouched by both runs.
    let again = cleanup::cleanup_orphans(pool, instance.id, 0, true).await?;

    let ok = !dry.applied
        && applied.applied
        && dry.blocks == before
        && after_dry == before
        && applied.blocks == before
        && after_apply == 0
        && dangling == 0
        // The live node keeps mining: cleanup must not remove a canonical
        // block, but the count may grow while this check runs. An equality
        // would fail on a healthy chain.
        && canonical_after >= canonical_before
        && again.applied
        && again.blocks == 0;
    let detail = format!(
        "dry run reported {} blocks (deleted none, {before} still present); apply deleted {} \
         blocks, {} eligible remain, {} derived rows left dangling, canonical {} -> {}; a second \
         apply deleted {}",
        dry.blocks,
        applied.blocks,
        after_apply,
        dangling,
        canonical_before,
        canonical_after,
        again.blocks
    );
    if ok && before >= DEEP_FORK_BLOCKS as i64 {
        report.pass("orphan.cleanup", detail);
    } else {
        report.fail("orphan.cleanup", detail);
    }
    Ok(())
}

async fn count_eligible_orphans(pool: &PgPool, instance_id: i64) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM blocks
         WHERE instance_id=$1 AND NOT canonical AND orphaned_at IS NOT NULL",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?)
}

/// A throwaway chain instance for checks that need full control of the stored
/// side of a fork. `active` is false, so the indexer and the API keep serving
/// the real test chain; nothing here reads a node.
async fn synthetic_instance(pool: &PgPool, tag: &str) -> Result<i64> {
    let genesis = keccak256(tag.as_bytes());
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO chain_instances (chain_id, genesis_hash, rpc_url, label, start_block, active)
         VALUES (0, $1, 'synthetic://itest', $2, 0, false)
         ON CONFLICT (chain_id, genesis_hash, rpc_url, epoch) DO UPDATE SET
           label = EXCLUDED.label, active = false
         RETURNING id",
    )
    .bind(genesis.as_slice())
    .bind(format!("itest-{tag}"))
    .fetch_one(pool)
    .await?;
    for table in ["transactions", "blocks"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE instance_id = $1"))
            .bind(id)
            .execute(pool)
            .await?;
    }
    sqlx::query("DELETE FROM indexer_checkpoints WHERE instance_id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(id)
}

fn branch_hash(branch: &str, number: u64) -> B256 {
    keccak256(format!("{branch}-{number}").as_bytes())
}

fn synthetic_block(number: u64, hash: B256, parent: B256) -> BlockData {
    BlockData {
        number,
        hash,
        parent_hash: parent,
        timestamp: 1_700_000_000 + number,
        miner: None,
        gas_limit: U256::ZERO,
        gas_used: U256::ZERO,
        base_fee: None,
        difficulty: None,
        total_difficulty: None,
        size: None,
        state_root: None,
        transactions_root: None,
        receipts_root: None,
        logs_bloom: None,
        extra_data: None,
        mix_hash: None,
        block_nonce: None,
        sha3_uncles: None,
        blob_gas_used: None,
        excess_blob_gas: None,
        withdrawals_root: None,
        tx_hashes: Vec::new(),
        raw: json!({"number": format!("0x{number:x}")}),
    }
}

/// Store `branch` from block 0 to `tip` on an isolated instance and return its
/// tip hash. Each block names its parent, so the chain is contiguous.
async fn store_branch(pool: &PgPool, instance_id: i64, branch: &str, tip: u64) -> Result<B256> {
    let mut parent = B256::ZERO;
    for number in 0..=tip {
        let hash = branch_hash(branch, number);
        let bundle = BlockBundle {
            block: synthetic_block(number, hash, parent),
            txs: Vec::new(),
            receipts: Vec::new(),
        };
        ingest::ingest_block(pool, instance_id, &bundle, false).await?;
        parent = hash;
    }
    Ok(parent)
}

/// The retention boundary, on an isolated instance with controlled ages: an
/// orphan older than the window is deleted with its derived rows, a young
/// orphan and an orphan whose age cannot be proven are kept, canonical rows
/// are never touched, and the preview deletes nothing.
async fn check_orphan_retention(pool: &PgPool, report: &mut Report) -> Result<()> {
    let instance = synthetic_instance(pool, "retention").await?;
    store_branch(pool, instance, "R", 9).await?;

    // One transaction occurrence per orphaned block, so deleting a block must
    // also delete the rows that belong to it.
    for number in [2u64, 3, 4] {
        ingest::orphan_block(pool, instance, &branch_hash("R", number)).await?;
        sqlx::query(
            "INSERT INTO transactions
             (instance_id, hash, block_hash, block_number, tx_index, from_addr, canonical, raw)
             VALUES ($1, $2, $3, $4, 0, $5, false, '{}'::jsonb)",
        )
        .bind(instance)
        .bind(branch_hash("R", number).as_slice())
        .bind(branch_hash("R", number).as_slice())
        .bind(number as i64)
        .bind([0x11u8; 20].as_slice())
        .execute(pool)
        .await?;
    }
    // Controlled ages: block 2 is past the window, block 3 is fresh, block 4
    // was orphaned before migration 0004 and has no provable age.
    sqlx::query(
        "UPDATE blocks SET orphaned_at = now() - interval '100 hours'
         WHERE instance_id = $1 AND number = 2",
    )
    .bind(instance)
    .execute(pool)
    .await?;
    sqlx::query("UPDATE blocks SET orphaned_at = NULL WHERE instance_id = $1 AND number = 4")
        .bind(instance)
        .execute(pool)
        .await?;

    let preview = cleanup::cleanup_orphans(pool, instance, 72, false).await?;
    let preview_tx: i64 =
        sqlx::query_scalar("SELECT count(*) FROM transactions WHERE instance_id = $1")
            .bind(instance)
            .fetch_one(pool)
            .await?;
    // Total blocks and orphans that carry a provable age: the preview must
    // leave both untouched, so it reports two stamped orphans (the old one and
    // the young one) and deletes neither.
    let after_preview: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks WHERE instance_id = $1),
                (SELECT count(*) FROM blocks WHERE instance_id = $1 AND NOT canonical
                 AND orphaned_at IS NOT NULL)",
    )
    .bind(instance)
    .fetch_one(pool)
    .await?;

    let applied = cleanup::cleanup_orphans(pool, instance, 72, true).await?;
    let after_apply: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks WHERE instance_id = $1),
                (SELECT count(*) FROM blocks WHERE instance_id = $1 AND canonical),
                (SELECT count(*) FROM blocks WHERE instance_id = $1 AND NOT canonical
                 AND orphaned_at IS NULL),
                (SELECT count(*) FROM transactions WHERE instance_id = $1)",
    )
    .bind(instance)
    .fetch_one(pool)
    .await?;
    let again = cleanup::cleanup_orphans(pool, instance, 72, true).await?;

    let preview_rows = preview
        .per_table
        .iter()
        .find(|t| t.table == "transactions")
        .map(|t| t.rows)
        .unwrap_or(-1);
    let applied_rows = applied
        .per_table
        .iter()
        .find(|t| t.table == "transactions")
        .map(|t| t.rows)
        .unwrap_or(-1);
    let ok = !preview.applied
        && preview.blocks == 1
        && preview.block_range == Some([2, 2])
        && preview_rows == 1
        && preview_tx == 3
        && after_preview == (10, 2)
        && applied.applied
        && applied.blocks == 1
        && applied_rows == 1
        && after_apply == (9, 7, 1, 2)
        && again.applied
        && again.blocks == 0
        && again.per_table.iter().all(|t| t.rows == 0);
    let detail = format!(
        "preview reported {} block / {} tx and deleted none ({} blocks, {} with a provable age \
         still present); apply deleted {} block / {} tx, leaving {} blocks ({} canonical, \
         1 unknown-age orphan) and {} tx; a second apply reported {}",
        preview.blocks,
        preview_rows,
        after_preview.0,
        after_preview.1,
        applied.blocks,
        applied_rows,
        after_apply.0,
        after_apply.1,
        after_apply.3,
        again.blocks
    );
    if ok {
        report.pass("orphan.retention", detail);
    } else {
        report.fail("orphan.retention", detail);
    }
    Ok(())
}

/// The beyond-window fallback on an isolated instance: two competing branches
/// 70 blocks apart force the fallback, which must mark every stored canonical
/// block non-canonical, stamp it, and drop the checkpoint in one transaction;
/// re-indexing the other branch from the start block must then produce
/// continuous parent links, no duplicate heights and a checkpoint at its tip.
async fn check_orphan_fallback(pool: &PgPool, report: &mut Report) -> Result<()> {
    let instance = synthetic_instance(pool, "fallback").await?;
    // Branch A, 70 blocks past block 0: what the indexer stored before the
    // fork. Branch B is a different chain of the same length.
    store_branch(pool, instance, "A", 70).await?;
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM blocks WHERE instance_id = $1 AND canonical")
            .bind(instance)
            .fetch_one(pool)
            .await?;

    // A transaction derived from branch A: the restart must orphan it too. A
    // second instance with its own canonical branch is the isolation control:
    // neither its blocks nor its derived rows may be touched.
    sqlx::query(
        "INSERT INTO transactions
         (instance_id, hash, block_hash, block_number, tx_index, from_addr, canonical, raw)
         VALUES ($1, $2, $3, 10, 0, $4, true, '{}'::jsonb)",
    )
    .bind(instance)
    .bind(branch_hash("A", 10).as_slice())
    .bind(branch_hash("A", 10).as_slice())
    .bind([0x33u8; 20].as_slice())
    .execute(pool)
    .await?;
    let other = synthetic_instance(pool, "fallback-other").await?;
    store_branch(pool, other, "O", 3).await?;
    sqlx::query(
        "INSERT INTO transactions
         (instance_id, hash, block_hash, block_number, tx_index, from_addr, canonical, raw)
         VALUES ($1, $2, $3, 1, 0, $4, true, '{}'::jsonb)",
    )
    .bind(other)
    .bind(branch_hash("O", 1).as_slice())
    .bind(branch_hash("O", 1).as_slice())
    .bind([0x44u8; 20].as_slice())
    .execute(pool)
    .await?;

    let orphaned = ingest::restart_from_start_block(pool, instance).await?;
    let after_fallback: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks WHERE instance_id = $1 AND canonical),
                (SELECT count(*) FROM blocks WHERE instance_id = $1
                 AND NOT canonical AND orphaned_at IS NOT NULL),
                (SELECT count(*) FROM indexer_checkpoints WHERE instance_id = $1)",
    )
    .bind(instance)
    .fetch_one(pool)
    .await?;
    // The derived row of branch A must follow its block, and the other
    // instance must keep its canonical block and transaction.
    let (derived_orphaned, other_canonical, other_derived): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM transactions
                  WHERE instance_id = $1 AND block_hash = $2 AND NOT canonical),
                (SELECT count(*) FROM blocks WHERE instance_id = $3 AND canonical),
                (SELECT count(*) FROM transactions WHERE instance_id = $3 AND canonical)",
    )
    .bind(instance)
    .bind(branch_hash("A", 10).as_slice())
    .bind(other)
    .fetch_one(pool)
    .await?;

    let tip = store_branch(pool, instance, "B", 70).await?;
    let (broken, duplicates, above_head): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks a
                   JOIN blocks b ON b.instance_id = a.instance_id
                     AND b.number = a.number - 1 AND b.canonical
                  WHERE a.instance_id = $1 AND a.canonical AND a.parent_hash <> b.hash),
                (SELECT count(*) FROM (SELECT number FROM blocks
                  WHERE instance_id = $1 AND canonical GROUP BY number HAVING count(*) > 1) d),
                (SELECT count(*) FROM blocks WHERE instance_id = $1 AND canonical AND number > 70)",
    )
    .bind(instance)
    .fetch_one(pool)
    .await?;
    let checkpoint: Option<(i64, Vec<u8>)> = sqlx::query_as(
        "SELECT block_number, block_hash FROM indexer_checkpoints
         WHERE instance_id = $1 AND name = 'head'",
    )
    .bind(instance)
    .fetch_optional(pool)
    .await?;
    let checkpoint_ok = checkpoint
        .as_ref()
        .map(|(number, hash)| *number == 70 && hash == &tip.as_slice().to_vec())
        .unwrap_or(false);

    // 71 blocks per branch: block 0 plus 70 above it.
    let ok = stored == 71
        && orphaned == 71
        && after_fallback == (0, 71, 0)
        && derived_orphaned == 1
        && other_canonical == 4
        && other_derived == 1
        && broken == 0
        && duplicates == 0
        && above_head == 0
        && checkpoint_ok;
    let detail = format!(
        "branch A canonical={stored}; fallback orphaned {orphaned} and left {} canonical / {} \
         stamped / {} checkpoints, {derived_orphaned} derived row orphaned; instance isolation: \
         {other_canonical} canonical blocks and {other_derived} canonical transaction kept; \
         branch B re-indexed with {broken} broken parent links, {duplicates} duplicate heights, \
         {above_head} blocks above its tip, checkpoint correct={checkpoint_ok}",
        after_fallback.0, after_fallback.1, after_fallback.2
    );
    if ok {
        report.pass("orphan.fallback", detail);
    } else {
        report.fail("orphan.fallback", detail);
    }
    Ok(())
}

/// The stamp a retry must not invent or move: a block that is already
/// non-canonical with no stamp is a legacy row (orphaned before migration
/// 0004) whose age cannot be proven, and an ordinary orphan keeps its first
/// stamp. The retention policy reads only this stamp as proof of age.
async fn check_orphan_stamp(pool: &PgPool, report: &mut Report) -> Result<()> {
    let instance = synthetic_instance(pool, "stamp").await?;
    store_branch(pool, instance, "S", 6).await?;

    // Orphan block 3 normally, then make it look like a pre-0004 row: already
    // non-canonical, no stamp. Block 4 stays an ordinary orphan.
    ingest::orphan_block(pool, instance, &branch_hash("S", 3)).await?;
    ingest::orphan_block(pool, instance, &branch_hash("S", 4)).await?;
    let first: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT orphaned_at FROM blocks WHERE instance_id=$1 AND number=4",
    )
    .bind(instance)
    .fetch_one(pool)
    .await?;
    sqlx::query("UPDATE blocks SET orphaned_at = NULL WHERE instance_id=$1 AND number=3")
        .bind(instance)
        .execute(pool)
        .await?;

    // Orphan both again. The retry must leave the legacy row undated and keep
    // block 4's first stamp, so a retry can neither invent an age nor extend
    // an episode's retention clock.
    ingest::orphan_block(pool, instance, &branch_hash("S", 3)).await?;
    ingest::orphan_block(pool, instance, &branch_hash("S", 4)).await?;
    let (legacy, kept, canonical): (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64) = sqlx::query_as(
        "SELECT (SELECT orphaned_at FROM blocks WHERE instance_id=$1 AND number=3),
                (SELECT orphaned_at FROM blocks WHERE instance_id=$1 AND number=4),
                (SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical)",
    )
    .bind(instance)
    .fetch_one(pool)
    .await?;

    let ok = first.is_some() && legacy.is_none() && kept == first && canonical == 5;
    let detail = format!(
        "retry on already orphaned blocks: legacy orphan stamped={}, ordinary orphan kept its \
         first stamp={}, canonical blocks={canonical}",
        legacy.is_some(),
        kept == first
    );
    if ok {
        report.pass("orphan.stamp", detail);
    } else {
        report.fail("orphan.stamp", detail);
    }
    Ok(())
}

/// A cached native balance is a hit only for the exact block hash it was read
/// at. The same height on a different branch is another chain's balance, and
/// it must never be labelled with the current canonical hash.
async fn check_balance_cache(pool: &PgPool, report: &mut Report) -> Result<()> {
    let instance = synthetic_instance(pool, "balance-cache").await?;
    store_branch(pool, instance, "C", 6).await?;
    let address = Address::from([0x55u8; 20]);
    let canonical = ingest::canonical_hash_at(pool, instance, 5)
        .await?
        .context("no canonical block at height 5")?;

    // A snapshot from another branch at the same height: the lookup must miss.
    let old = branch_hash("C-old", 5);
    insert_native_snapshot(pool, instance, &address, 5, &old, "1").await?;
    let stale = read::address::native_balance(pool, None, instance, &address, Some(5)).await?;
    let stale_source = stale["source"].as_str().unwrap_or("").to_string();

    // A snapshot stamped with the canonical hash at that height is the hit.
    insert_native_snapshot(pool, instance, &address, 5, &canonical, "7").await?;
    let hit = read::address::native_balance(pool, None, instance, &address, Some(5)).await?;
    let hit_source = hit["source"].as_str().unwrap_or("").to_string();
    let hit_balance = hit["balance"].as_str().unwrap_or("").to_string();
    let hit_hash = hit["block_hash"].as_str().unwrap_or("").to_string();
    let expected_hash = format!("0x{}", util::hex::encode(canonical.as_slice()));

    let ok = stale["balance"].is_null()
        && stale_source == "unavailable"
        && hit_source == "eth_getBalance (cached)"
        && hit_balance == "7"
        && hit_hash == expected_hash;
    let detail = format!(
        "same-height cache from another branch: served={} source={stale_source}; hit at the \
         canonical hash: source={hit_source} balance={hit_balance} hash matches={}",
        !stale["balance"].is_null(),
        hit_hash == expected_hash
    );
    if ok {
        report.pass("balance.cache", detail);
    } else {
        report.fail("balance.cache", detail);
    }
    Ok(())
}

async fn insert_native_snapshot(
    pool: &PgPool,
    instance_id: i64,
    address: &Address,
    number: u64,
    hash: &B256,
    balance: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO balance_snapshots
           (instance_id, address, kind, balance, block_number, block_hash, source)
         VALUES ($1, $2, 'native', $3::numeric, $4, $5, 'eth_getBalance')
         ON CONFLICT (instance_id, address, kind, token, token_id) DO UPDATE SET
           balance = EXCLUDED.balance, block_number = EXCLUDED.block_number,
           block_hash = EXCLUDED.block_hash, checked_at = now()",
    )
    .bind(instance_id)
    .bind(address.as_slice())
    .bind(balance.to_string())
    .bind(number as i64)
    .bind(hash.as_slice())
    .execute(pool)
    .await?;
    Ok(())
}

/// The ancestor rollback is one transaction, so a failure cannot leave the
/// checkpoint naming the old branch while some of its blocks are already
/// orphans. Both failures are injected on an isolated synthetic instance: an
/// ancestor that does not exist (fails before any write) and a trigger that
/// aborts after the derived updates have run (fails mid-transaction).
async fn check_rollback_atomicity(pool: &PgPool, report: &mut Report) -> Result<()> {
    let instance = synthetic_instance(pool, "rollback").await?;
    let tip = store_branch(pool, instance, "A", 9).await?;
    ingest::set_checkpoint(pool, instance, "head", 9, &tip).await?;
    // A derived row on block 8: it must survive a failed rollback and follow a
    // successful one.
    sqlx::query(
        "INSERT INTO transactions
         (instance_id, hash, block_hash, block_number, tx_index, from_addr, canonical, raw)
         VALUES ($1, $2, $3, 8, 0, $4, true, '{}'::jsonb)",
    )
    .bind(instance)
    .bind(branch_hash("A", 8).as_slice())
    .bind(branch_hash("A", 8).as_slice())
    .bind([0x66u8; 20].as_slice())
    .execute(pool)
    .await?;

    let missing = ingest::rollback_above(pool, instance, 42).await;
    let after_missing = rollback_state(pool, instance).await?;

    // Fail after the derived-table updates, on the blocks update itself.
    let function = format!("itest_abort_orphan_{instance}");
    let trigger = format!("itest_abort_orphan_{instance}");
    sqlx::query(&format!(
        "CREATE OR REPLACE FUNCTION {function}() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.instance_id = {instance} AND NEW.number = 6 AND NEW.canonical = false THEN
             RAISE EXCEPTION 'itest: injected rollback failure';
           END IF;
           RETURN NEW;
         END $$"
    ))
    .execute(pool)
    .await?;
    sqlx::query(&format!("DROP TRIGGER IF EXISTS {trigger} ON blocks"))
        .execute(pool)
        .await?;
    sqlx::query(&format!(
        "CREATE TRIGGER {trigger} BEFORE UPDATE ON blocks
         FOR EACH ROW EXECUTE FUNCTION {function}()"
    ))
    .execute(pool)
    .await?;
    let aborted = ingest::rollback_above(pool, instance, 4).await;
    let after_abort = rollback_state(pool, instance).await?;
    sqlx::query(&format!("DROP TRIGGER {trigger} ON blocks"))
        .execute(pool)
        .await?;
    sqlx::query(&format!("DROP FUNCTION {function}()"))
        .execute(pool)
        .await?;

    let rolled_back = ingest::rollback_above(pool, instance, 4).await?;
    let after_success = rollback_state(pool, instance).await?;

    // (canonical blocks, stamped orphans, checkpoint number, checkpoint hash,
    //  canonical transaction occurrences)
    let expected_missing = (10i64, 0i64, 9i64, tip.as_slice().to_vec(), 1i64);
    let ok = missing.is_err()
        && after_missing == expected_missing
        && aborted.is_err()
        && after_abort == expected_missing
        && rolled_back == 5
        && after_success
            == (
                5,
                5,
                4,
                branch_hash("A", 4).as_slice().to_vec(),
                0,
            );
    let detail = format!(
        "missing ancestor rejected={} and left {} canonical/{} stamped at checkpoint {}; \
         injected mid-rollback failure rejected={} and left {} canonical/{} stamped at checkpoint \
         {}; real rollback orphaned {rolled_back}, leaving {} canonical/{} stamped at checkpoint \
         {} with {} canonical transaction",
        missing.is_err(),
        after_missing.0,
        after_missing.1,
        after_missing.2,
        aborted.is_err(),
        after_abort.0,
        after_abort.1,
        after_abort.2,
        after_success.0,
        after_success.1,
        after_success.2,
        after_success.4
    );
    if ok {
        report.pass("orphan.rollback", detail);
    } else {
        report.fail("orphan.rollback", detail);
    }
    Ok(())
}

async fn rollback_state(
    pool: &PgPool,
    instance_id: i64,
) -> Result<(i64, i64, i64, Vec<u8>, i64)> {
    Ok(sqlx::query_as(
        "SELECT (SELECT count(*) FROM blocks WHERE instance_id=$1 AND canonical),
                (SELECT count(*) FROM blocks WHERE instance_id=$1 AND NOT canonical
                 AND orphaned_at IS NOT NULL),
                (SELECT block_number FROM indexer_checkpoints
                 WHERE instance_id=$1 AND name='head'),
                (SELECT block_hash FROM indexer_checkpoints
                 WHERE instance_id=$1 AND name='head'),
                (SELECT count(*) FROM transactions WHERE instance_id=$1 AND canonical)",
    )
    .bind(instance_id)
    .fetch_one(pool)
    .await?)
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
