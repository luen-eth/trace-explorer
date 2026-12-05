//! explorer-verify — import contract verification records and match them
//! against the bytecode the chain actually carries.
//!
//! A record claims: "the contract at this address is this artifact, compiled
//! with these settings, from this source." This tool checks the part it can
//! check — the on-chain runtime bytecode against the artifact runtime — and
//! records the result honestly: full, partial (immutable windows recorded),
//! or unverified (mismatch). It never re-runs the compiler and never claims
//! more than the bytecode comparison proved.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use sqlx::Row;

use explorer_core::db::chain;
use explorer_core::verify::{compare_runtime_code, runtime_hash};

struct Args {
    verifications: PathBuf,
    artifacts: PathBuf,
    sources: PathBuf,
    manifest: Option<PathBuf>,
    dry_run: bool,
    require_match: bool,
}

fn parse_args() -> Result<Args> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut args = Args {
        verifications: PathBuf::from("verifications"),
        artifacts: PathBuf::from("fixtures/artifacts"),
        sources: PathBuf::from("fixtures/contracts"),
        manifest: None,
        dry_run: false,
        require_match: false,
    };
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--verifications" => {
                args.verifications = PathBuf::from(argv.get(i + 1).context("--verifications needs a path")?);
                i += 2;
            }
            "--artifacts" => {
                args.artifacts = PathBuf::from(argv.get(i + 1).context("--artifacts needs a path")?);
                i += 2;
            }
            "--sources" => {
                args.sources = PathBuf::from(argv.get(i + 1).context("--sources needs a path")?);
                i += 2;
            }
            "--manifest" => {
                args.manifest = Some(PathBuf::from(argv.get(i + 1).context("--manifest needs a path")?));
                i += 2;
            }
            "--dry-run" => {
                args.dry_run = true;
                i += 1;
            }
            "--require-match" => {
                args.require_match = true;
                i += 1;
            }
            other => bail!("unknown argument {other}"),
        }
    }
    Ok(args)
}

fn hex_decode(s: &str) -> Result<Vec<u8>> {
    let code = s.trim();
    let code = code.strip_prefix("0x").unwrap_or(code);
    explorer_core::util::hex::decode(code).map_err(|e| anyhow::anyhow!(e))
}

fn read_hex_file(path: &Path, what: &str) -> Result<Vec<u8>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {what} {}", path.display()))?;
    hex_decode(&text)
}

fn read_text_file(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Resolve a record's contract address: an explicit `address` wins, otherwise
/// the fixture manifest key (`contracts.<manifest_key>.address`).
fn resolve_address(record: &Value, manifest: Option<&Value>) -> Result<String> {
    if let Some(addr) = record.get("address").and_then(|a| a.as_str()) {
        return Ok(addr.to_string());
    }
    let key = record
        .get("manifest_key")
        .and_then(|k| k.as_str())
        .context("record needs either \"address\" or \"manifest_key\"")?;
    let addr = manifest
        .and_then(|m| m.get("contracts"))
        .and_then(|c| c.get(key))
        .and_then(|c| c.get("address"))
        .and_then(|a| a.as_str())
        .with_context(|| format!("manifest has no contracts.{key}.address"))?;
    Ok(addr.to_string())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = parse_args()?;
    let database_url =
        std::env::var("DATABASE_URL").context("DATABASE_URL is required")?;
    let pool = explorer_core::db::connect(&database_url).await?;
    let instance = chain::active_instance(&pool)
        .await?
        .context("no active chain instance; is the indexer running?")?;

    let manifest: Option<Value> = match &args.manifest {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading manifest {}", path.display()))?;
            Some(serde_json::from_str(&text)?)
        }
        None => None,
    };

    let mut entries: Vec<PathBuf> = std::fs::read_dir(&args.verifications)
        .with_context(|| format!("reading {}", args.verifications.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    entries.sort();

    let mut results = Vec::new();
    let mut failures = 0usize;

    for path in &entries {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading record {}", path.display()))?;
        let record: Value =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        let name = record
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("unnamed")
            .to_string();

        let outcome = process_record(&pool, instance.id, &args, &record, manifest.as_ref(), &name)
            .await
            .with_context(|| format!("verifying {name}"));

        match outcome {
            Ok(status) => {
                tracing::info!(record = %name, status = %status, "verification recorded");
                results.push(json!({"name": name, "status": status}));
                if status == "unverified" || status == "not-indexed" {
                    failures += 1;
                }
            }
            Err(e) => {
                tracing::error!(record = %name, error = format!("{e:#}"), "verification failed");
                results.push(json!({"name": name, "status": "error", "error": e.to_string()}));
                failures += 1;
            }
        }
    }

    println!(
        "{} record(s) processed, {} not verified",
        results.len(),
        failures
    );
    if args.require_match && failures > 0 {
        bail!("{failures} record(s) did not reach a verified state");
    }
    Ok(())
}

async fn process_record(
    pool: &sqlx::PgPool,
    instance_id: i64,
    args: &Args,
    record: &Value,
    manifest: Option<&Value>,
    name: &str,
) -> Result<String> {
    let address = resolve_address(record, manifest)?;
    let address_bytes = explorer_core::util::parse_address(&address)
        .ok_or_else(|| anyhow::anyhow!("bad address {address}"))?;

    let runtime_rel = record
        .get("runtime")
        .and_then(|r| r.as_str())
        .with_context(|| format!("{name}: record needs a \"runtime\" artifact file"))?;
    let runtime = read_hex_file(&args.artifacts.join(runtime_rel), "runtime artifact")?;

    // The on-chain bytecode the indexer stored for this contract.
    let row = sqlx::query(
        "SELECT bytecode FROM contracts WHERE instance_id = $1 AND address = $2",
    )
    .bind(instance_id)
    .bind(address_bytes.as_slice())
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        tracing::warn!(
            record = %name,
            address = %address,
            "contract not indexed yet; skipping (run the indexer first)"
        );
        return Ok("not-indexed".to_string());
    };
    let onchain_opt: Option<Vec<u8>> = row
        .try_get::<Option<Vec<u8>>, _>("bytecode")
        .ok()
        .flatten();
    let Some(onchain) = onchain_opt else {
        // The row exists but the node's code has not been stored yet (or the
        // address holds no code). Refuse to compare against nothing.
        tracing::warn!(
            record = %name,
            address = %address,
            "contract row exists but has no stored bytecode; skipping"
        );
        return Ok("not-indexed".to_string());
    };

    let m = compare_runtime_code(&runtime, &onchain);
    let status = m.verification_status().to_string();

    if !args.dry_run {
        let abi: Value = match record.get("abi").and_then(|a| a.as_str()) {
            Some(rel) => {
                let text = read_text_file(&args.artifacts.join(rel))
                    .with_context(|| format!("{name}: reading ABI file"))?;
                match text {
                    Some(t) => serde_json::from_str::<Value>(&t)?,
                    None => Value::Null,
                }
            }
            None => Value::Null,
        };

        let source_name = record.get("source").and_then(|s| s.as_str());
        let source_code = match source_name {
            Some(rel) => {
                read_text_file(&args.sources.join(rel))?.map(|text| {
                    format!("// source: {rel} (committed with this record)\n{text}")
                })
            }
            None => None,
        };
        let compiler = record.get("compiler").cloned().unwrap_or(Value::Null);
        let compiler_version = compiler
            .get("version")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let libraries = record.get("libraries").cloned().filter(|v| !v.is_null());

        sqlx::query(
            "UPDATE contracts SET
                verification = $3,
                match_type = $4,
                abi = $5,
                source_name = $6,
                source_code = $7,
                compiler_version = $8,
                compiler_settings = $9,
                library_links = $10,
                immutable_refs = $11,
                code_hash = $12,
                verified_at = now()
             WHERE instance_id = $1 AND address = $2",
        )
        .bind(instance_id)
        .bind(address_bytes.as_slice())
        .bind(&status)
        .bind(m.match_type())
        .bind(if abi.is_null() { None } else { Some(abi) })
        .bind(source_name)
        .bind(source_code)
        .bind(&compiler_version)
        .bind(if compiler.is_null() { None } else { Some(compiler) })
        .bind(libraries)
        .bind(m.immutable_refs())
        .bind(runtime_hash(&onchain).as_slice())
        .execute(pool)
        .await
        .with_context(|| format!("{name}: writing verification"))?;
    }

    match &m {
        explorer_core::verify::BytecodeMatch::Immutable { windows } => {
            tracing::debug!(
                record = %name,
                windows = ?windows.iter().map(|w| (w.start, w.length)).collect::<Vec<_>>(),
                "immutable windows recorded"
            );
        }
        _ => {}
    }
    Ok(status)
}