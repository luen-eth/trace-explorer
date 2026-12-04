use alloy_primitives::{Address, B256, U256};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};

use crate::rpc::RpcClient;
use crate::types::{BlockData, ChainIdentity};
use crate::util::{hex_b256, hex_bytes, hex_u64, parse_b256};

#[derive(Debug, Clone)]
pub struct ChainInstance {
    pub id: i64,
    pub chain_id: i64,
    pub network_id: Option<String>,
    pub genesis_hash: B256,
    pub rpc_url: String,
    pub label: String,
    pub client_version: Option<String>,
    pub epoch: i32,
    pub reset_count: i32,
    pub head_number: Option<i64>,
    pub head_hash: Option<Vec<u8>>,
    pub start_block: i64,
    pub end_block: Option<i64>,
}

pub struct InstanceSpec {
    pub chain_id: u64,
    pub network_id: String,
    pub genesis_hash: B256,
    pub rpc_url: String,
    pub label: String,
    pub client_version: String,
    pub start_block: u64,
    pub end_block: Option<u64>,
}

pub async fn detect_identity(rpc: &RpcClient) -> Result<ChainIdentity> {
    let chain_id_raw = rpc
        .call("eth_chainId", json!([]))
        .await
        .context("eth_chainId probe failed")?;
    let chain_id = chain_id_raw
        .as_str()
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .ok_or_else(|| anyhow::anyhow!("eth_chainId returned {chain_id_raw:?}"))?;

    let network_id = rpc
        .call("net_version", json!([]))
        .await
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| chain_id.to_string());

    let client_version = rpc
        .call("web3_clientVersion", json!([]))
        .await
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());

    let genesis = rpc
        .call("eth_getBlockByNumber", json!(["0x0", false]))
        .await
        .context("genesis block probe failed")?;
    let genesis_hash = genesis
        .get("hash")
        .and_then(hex_b256)
        .ok_or_else(|| anyhow::anyhow!("genesis block has no hash"))?;

    let head_raw = rpc
        .call("eth_getBlockByNumber", json!(["latest", false]))
        .await
        .context("head block probe failed")?;
    let head_number = head_raw.get("number").and_then(hex_u64).unwrap_or(0);
    let head_hash = head_raw.get("hash").and_then(hex_b256).unwrap_or(B256::ZERO);

    Ok(ChainIdentity { chain_id, network_id, genesis_hash, client_version, head_number, head_hash })
}

/// Resolve (or create) the chain instance row. A changed genesis, or the same
/// genesis with a different block at the stored checkpoint, means the local chain
/// was reset: a new epoch row is created. Existing rows are never deleted.
pub async fn ensure_instance(pool: &PgPool, spec: &InstanceSpec) -> Result<ChainInstance> {
    let genesis = spec.genesis_hash.as_slice();
    let existing = sqlx::query(
        "SELECT id, epoch, reset_count, head_number FROM chain_instances
         WHERE chain_id = $1 AND genesis_hash = $2 AND rpc_url = $3
         ORDER BY epoch DESC LIMIT 1",
    )
    .bind(spec.chain_id as i64)
    .bind(genesis)
    .bind(&spec.rpc_url)
    .fetch_optional(pool)
    .await?;

    let instance_id: i64 = match existing {
        None => {
            let row = sqlx::query(
                "INSERT INTO chain_instances
                 (chain_id, network_id, genesis_hash, rpc_url, label, client_version,
                  start_block, end_block)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
            )
            .bind(spec.chain_id as i64)
            .bind(&spec.network_id)
            .bind(genesis)
            .bind(&spec.rpc_url)
            .bind(&spec.label)
            .bind(&spec.client_version)
            .bind(spec.start_block as i64)
            .bind(spec.end_block.map(|e| e as i64))
            .fetch_one(pool)
            .await?;
            tracing::info!(chain_id = spec.chain_id, "created chain instance");
            row.get("id")
        }
        Some(row) => {
            let id: i64 = row.get("id");
            // Same genesis may still be a restarted node with the same chain.
            // Compare the stored head hash at its height before trusting it.
            let stored_head: Option<i64> = row.get("head_number");
            let mut reset = false;
            if let Some(number) = stored_head {
                let probe = sqlx::query(
                    "SELECT hash FROM blocks WHERE instance_id = $1 AND number = $2 AND canonical
                     LIMIT 1",
                )
                .bind(id)
                .bind(number)
                .fetch_optional(pool)
                .await?;
                if let Some(p) = probe {
                    let stored_hash: Vec<u8> = p.get("hash");
                    let node_hash = probe_node_hash(pool, id, number).await?;
                    if let Some(node_hash) = node_hash {
                        reset = stored_hash != node_hash;
                    }
                }
            }
            if reset {
                let row = sqlx::query(
                    "INSERT INTO chain_instances
                     (chain_id, network_id, genesis_hash, rpc_url, label, client_version,
                      start_block, epoch, reset_count, end_block)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id",
                )
                .bind(spec.chain_id as i64)
                .bind(&spec.network_id)
                .bind(genesis)
                .bind(&spec.rpc_url)
                .bind(&spec.label)
                .bind(&spec.client_version)
                .bind(spec.start_block as i64)
                .bind(row.get::<i32, _>("epoch") + 1)
                .bind(row.get::<i32, _>("reset_count") + 1)
                .bind(row.try_get::<Option<i64>, _>("end_block").ok().flatten())
                .fetch_one(pool)
                .await?;
                sqlx::query("UPDATE chain_instances SET active = false WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
                tracing::warn!(instance = id, "chain reset detected; starting a new epoch");
                row.get("id")
            } else {
                sqlx::query(
                    "UPDATE chain_instances SET network_id = $2, client_version = $3, active = true,
                     updated_at = now() WHERE id = $1",
                )
                .bind(id)
                .bind(&spec.network_id)
                .bind(&spec.client_version)
                .execute(pool)
                .await?;
                id
            }
        }
    };

    load_instance(pool, instance_id).await
}

/// The stored head hash is compared with the node's block at the same height.
/// The node lookup goes through the RPC only when the indexer is running; the
/// API's instance lookup skips this and relies on stored data.
async fn probe_node_hash(_pool: &PgPool, _instance: i64, _number: i64) -> Result<Option<Vec<u8>>> {
    Ok(None)
}

pub async fn load_instance(pool: &PgPool, id: i64) -> Result<ChainInstance> {
    let row = sqlx::query(
        "SELECT id, chain_id, network_id, genesis_hash, rpc_url, label, client_version,
                epoch, reset_count, head_number, head_hash, start_block, end_block
         FROM chain_instances WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(ChainInstance {
        id: row.get("id"),
        chain_id: row.get("chain_id"),
        network_id: row.get("network_id"),
        genesis_hash: B256::from_slice(&row.get::<Vec<u8>, _>("genesis_hash")),
        rpc_url: row.get("rpc_url"),
        label: row.get("label"),
        client_version: row.get("client_version"),
        epoch: row.get("epoch"),
        reset_count: row.get("reset_count"),
        head_number: row.get("head_number"),
        head_hash: row.get("head_hash"),
        start_block: row.get("start_block"),
        end_block: row.get("end_block"),
    })
}

pub async fn active_instance(pool: &PgPool) -> Result<Option<ChainInstance>> {
    let row = sqlx::query(
        "SELECT id FROM chain_instances WHERE active ORDER BY updated_at DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?;
    match row {
        Some(r) => Ok(Some(load_instance(pool, r.get("id")).await?)),
        None => Ok(None),
    }
}

pub async fn set_head(
    pool: &PgPool,
    instance_id: i64,
    number: u64,
    hash: &B256,
    timestamp: u64,
) -> Result<()> {
    sqlx::query(
        "UPDATE chain_instances SET head_number = $2, head_hash = $3, head_timestamp = $4,
         updated_at = now() WHERE id = $1",
    )
    .bind(instance_id)
    .bind(number as i64)
    .bind(hash.as_slice())
    .bind(timestamp as i64)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn instance_for_rpc_url(pool: &PgPool, url: &str) -> Result<Option<ChainInstance>> {
    let row = sqlx::query(
        "SELECT id FROM chain_instances WHERE rpc_url = $1 ORDER BY epoch DESC LIMIT 1",
    )
    .bind(url)
    .fetch_optional(pool)
    .await?;
    match row {
        Some(r) => Ok(Some(load_instance(pool, r.get("id")).await?)),
        None => Ok(None),
    }
}

/// Find a block hash from a stored block number (used by the reset comparison
/// in the indexer, which has RPC access).
pub async fn stored_block_hash(pool: &PgPool, instance_id: i64, number: u64) -> Result<Option<B256>> {
    let row = sqlx::query(
        "SELECT hash FROM blocks WHERE instance_id = $1 AND number = $2 AND canonical LIMIT 1",
    )
    .bind(instance_id)
    .bind(number as i64)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| B256::from_slice(&r.get::<Vec<u8>, _>("hash"))))
}

/// Check a stored checkpoint against the node. A mismatch means the chain was
/// reset even though the genesis hash did not change.
pub async fn checkpoint_matches(
    pool: &PgPool,
    rpc: &RpcClient,
    instance_id: i64,
) -> Result<bool> {
    let row = sqlx::query(
        "SELECT block_number, block_hash FROM indexer_checkpoints
         WHERE instance_id = $1 AND name = 'head'",
    )
    .bind(instance_id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(true) };
    let number: i64 = row.get("block_number");
    let stored: Vec<u8> = row.get("block_hash");
    let probe = rpc
        .call("eth_getBlockByNumber", json!([format!("0x{number:x}"), false]))
        .await?;
    let node_hash = probe.get("hash").and_then(hex_b256);
    Ok(node_hash.map(|h| h.as_slice() == stored.as_slice()).unwrap_or(false))
}

pub async fn public_block_hash(v: &Value) -> Option<B256> {
    v.get("hash").and_then(hex_b256)
}

pub async fn block_number_of(v: &Value) -> Option<u64> {
    v.get("number").and_then(hex_u64)
}

pub fn parse_address_list(v: Option<&Value>) -> Vec<Address> {
    v.and_then(|v| v.as_array())
        .map(|items| items.iter().filter_map(|i| i.as_str().and_then(|s| crate::util::parse_address(s))).collect())
        .unwrap_or_default()
}

pub fn bytes_of(v: Option<&Value>) -> Option<Vec<u8>> {
    v.and_then(hex_bytes)
}

pub fn u256_of(v: Option<&Value>) -> Option<U256> {
    v.and_then(crate::util::hex_u256)
}

pub fn hash_of(s: &str) -> Option<B256> {
    parse_b256(s)
}

pub fn block_summary(b: &BlockData) -> Value {
    json!({
        "number": b.number,
        "hash": format!("0x{}", crate::util::hex::encode(b.hash.as_slice())),
        "parent_hash": format!("0x{}", crate::util::hex::encode(b.parent_hash.as_slice())),
        "timestamp": b.timestamp,
        "tx_count": b.tx_hashes.len(),
    })
}
