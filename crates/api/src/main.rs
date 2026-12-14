use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderName, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use explorer_core::config::Config;
use explorer_core::db::{self, chain, read};
use explorer_core::rpc::RpcClient;
use explorer_core::util::*;
use futures::StreamExt;
use serde_json::{json, Value};
use sqlx::Row;
use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
struct AppState {
    cfg: Arc<Config>,
    pool: PgPool,
    rpc: RpcClient,
    instance_id: i64,
    events: broadcast::Sender<Value>,
}

struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, code, message: message.into() }
    }
    fn not_found(what: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", format!("{what} not found in indexed data"))
    }
    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"error": {"code": self.code, "message": self.message}})),
        )
            .into_response()
    }
}

type ApiResult<T> = std::result::Result<T, ApiError>;

fn internal(e: anyhow::Error) -> ApiError {
    tracing::error!(error = %e, "request failed");
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "internal error")
}

fn limit_of(q: &HashMap<String, String>) -> i64 {
    q.get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v.clamp(1, 100))
        .unwrap_or(25)
}

fn cursor_of_q(q: &HashMap<String, String>) -> Option<(i64, i64)> {
    q.get("cursor").and_then(|c| read::parse_cursor(c))
}

fn transfer_cursor_of_q(q: &HashMap<String, String>) -> Option<read::tokens::TransferCursor> {
    q.get("cursor").and_then(|c| read::tokens::parse_transfer_cursor(c))
}

fn block_of_q(q: &HashMap<String, String>) -> Option<u64> {
    q.get("block").and_then(|b| parse_block_id(b))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn")),
        )
        .init();

    let cfg = Arc::new(Config::from_env()?);
    let pool = db::connect_with_retry(&cfg.database_url, 30).await?;
    let schema = db::schema_version(&pool).await?;
    if schema == 0 {
        return Err(anyhow::anyhow!(
            "the database has no applied migrations; the `migrate` service must run first"
        ));
    }
    let rpc = RpcClient::new(&cfg)?;

    let instance_id = match chain::active_instance(&pool).await? {
        Some(inst) => inst.id,
        None => {
            // The API can start before the indexer has created the instance.
            // It waits briefly, then creates it from the node identity.
            let mut tries = 0;
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                if let Some(inst) = chain::active_instance(&pool).await? {
                    break inst.id;
                }
                tries += 1;
                if tries > 20 {
                    let identity = chain::detect_identity(&rpc)
                        .await
                        .context("creating the first chain instance")?;
                    let inst = chain::ensure_instance(
                        &pool,
                        &chain::InstanceSpec {
                            chain_id: identity.chain_id,
                            network_id: identity.network_id.clone(),
                            genesis_hash: identity.genesis_hash,
                            rpc_url: cfg.rpc_http_url.clone(),
                            label: cfg.chain_label.clone(),
                            client_version: identity.client_version.clone(),
                            start_block: cfg.start_block.unwrap_or(0),
                            end_block: cfg.end_block,
                        },
                    )
                    .await?;
                    break inst.id;
                }
            }
        }
    };

    let (events, _) = broadcast::channel::<Value>(512);
    let state = AppState { cfg: cfg.clone(), pool: pool.clone(), rpc, instance_id, events };

    {
        let state = state.clone();
        tokio::spawn(async move { head_watcher(state).await });
    }

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET])
        .allow_headers(Any);

    let app = Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .route("/api/v1/status", get(status))
        .route("/api/v1/meta", get(meta))
        .route("/api/v1/blocks", get(blocks))
        .route("/api/v1/blocks/{id}", get(block_detail))
        .route("/api/v1/transactions", get(transactions))
        .route("/api/v1/transactions/{hash}", get(tx_detail))
        .route("/api/v1/transactions/{hash}/state-diff", get(tx_state_diff))
        .route("/api/v1/addresses/{address}", get(address_detail))
        .route("/api/v1/addresses/{address}/transactions", get(address_transactions))
        .route("/api/v1/addresses/{address}/internal", get(address_internal))
        .route("/api/v1/addresses/{address}/token-transfers", get(address_transfers))
        .route("/api/v1/addresses/{address}/tokens", get(address_tokens))
        .route("/api/v1/addresses/{address}/nfts", get(address_nfts))
        .route("/api/v1/addresses/{address}/creations", get(address_creations))
        .route("/api/v1/addresses/{address}/logs", get(address_logs))
        .route("/api/v1/tokens", get(tokens))
        .route("/api/v1/tokens/{address}", get(token_detail))
        .route("/api/v1/tokens/{address}/transfers", get(token_transfers))
        .route("/api/v1/tokens/{address}/holders", get(token_holders))
        .route("/api/v1/tokens/{address}/balance", get(token_balance))
        .route("/api/v1/tokens/{address}/transfers.csv", get(token_transfers_csv))
        .route("/api/v1/tokens/{address}/holders.csv", get(token_holders_csv))
        .route("/api/v1/tokens/{address}/dex", get(token_dex))
        .route("/api/v1/nft/{address}", get(nft_collection))
        .route("/api/v1/nft/{address}/{token_id}", get(nft_token))
        .route("/api/v1/contracts", get(contracts))
        .route("/api/v1/contracts/{address}", get(contract_detail))
        .route("/api/v1/logs", get(logs))
        .route("/api/v1/search", get(search))
        .route("/api/v1/events", get(events_stream))
        .with_state(state)
        .layer(TraceLayer::new_for_http())
        .layer(cors);

    let addr = cfg.api_addr();
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(address = %addr, "API listening");

    let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = sigterm.recv() => {}
            }
            tracing::info!("shutting down API");
        })
        .await?;
    Ok(())
}

/// Poll the checkpoint and the node head, and publish deltas. Events are
/// best-effort: the frontend re-reads /status on reconnect.
async fn head_watcher(state: AppState) {
    let mut last_indexed: Option<(u64, alloy_primitives::B256)> = None;
    let mut last_head = None;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let inst = match chain::load_instance(&state.pool, state.instance_id).await {
            Ok(i) => i,
            Err(_) => continue,
        };
        let Ok(indexed) = db::ingest::checkpoint(&state.pool, state.instance_id, "head").await else {
            continue;
        };
        let head = inst.head_number.map(|number| (number, inst.head_hash));
        if head == last_head && indexed == last_indexed {
            continue;
        }
        // The node can advance independently of the indexer, especially on backfill.
        if head != last_head {
            if let Some((number, hash)) = &head {
                let _ = state.events.send(json!({
                    "type": "head",
                    "data": {"number": number, "hash": hash.as_ref().map(|h| format!("0x{}", hex::encode(h)))}
                }));
            }
        }
        if indexed != last_indexed {
            if let Some((number, hash)) = indexed {
                let hash = format!("0x{}", hex::encode(hash.as_slice()));
                if last_indexed.is_some_and(|(prev, _)| number <= prev) {
                    // A sampled checkpoint cannot tell us the first replaced height.
                    let _ = state.events.send(json!({
                        "type": "reorg",
                        "data": {"number": number, "hash": hash, "new_head": hash}
                    }));
                }
                let _ = state.events.send(json!({
                    "type": "block", "data": {"number": number, "hash": hash}
                }));
            }
        }
        let _ = state.events.send(json!({
            "type": "status",
            "data": {"head_number": inst.head_number, "indexed_number": indexed.map(|(n, _)| n)}
        }));
        last_indexed = indexed;
        last_head = head;
    }
}

async fn live() -> Json<Value> {
    Json(json!({"status": "live"}))
}

async fn ready(State(s): State<AppState>) -> Response {
    let db_ok = sqlx::query("SELECT 1").fetch_one(&s.pool).await.is_ok();
    let instance = chain::load_instance(&s.pool, s.instance_id).await.is_ok();
    let body = json!({"status": if db_ok && instance { "ready" } else { "not_ready" },
                      "database": db_ok, "instance": instance});
    let code = if db_ok && instance { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (code, Json(body)).into_response()
}

async fn status(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let mut value = read::status(&s.pool, s.instance_id).await.map_err(internal)?;
    attach_native(&mut value, &s.cfg);
    Ok(Json(value))
}

/// The native asset is chain identity (mainnet ETH, 18 decimals), exposed so
/// the UI never has to invent a symbol.
fn attach_native(value: &mut Value, cfg: &Config) {
    if let Some(obj) = value.get_mut("chain").and_then(|c| c.as_object_mut()) {
        obj.insert(
            "native".to_string(),
            json_native(&cfg.native_symbol, cfg.native_decimals),
        );
    }
}

fn json_native(symbol: &str, decimals: u32) -> Value {
    serde_json::json!({
        "symbol": symbol,
        "decimals": decimals,
        "source": "NATIVE_SYMBOL / NATIVE_DECIMALS (Ethereum mainnet native is ETH, 18 decimals)",
    })
}

async fn meta(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let mut value = read::meta(&s.pool, s.instance_id).await.map_err(internal)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("native".to_string(), json_native(&s.cfg.native_symbol, s.cfg.native_decimals));
    }
    Ok(Json(value))
}

async fn blocks(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let limit = limit_of(&q);
    let cursor = q.get("cursor").and_then(|c| c.parse::<i64>().ok());
    read::list_blocks(&s.pool, s.instance_id, limit, cursor)
        .await
        .map(Json)
        .map_err(internal)
}

async fn block_detail(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let (number, hash) = if let Some(n) = parse_block_id(&id) {
        (Some(n as i64), None)
    } else if let Some(h) = parse_b256(&id) {
        (None, Some(h))
    } else {
        return Err(ApiError::bad_request("block id must be a block number or a 32-byte hash"));
    };
    read::block_detail(&s.pool, s.instance_id, number, hash.as_ref())
        .await
        .map_err(internal)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("block"))
}

async fn transactions(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let limit = limit_of(&q);
    read::list_transactions(&s.pool, s.instance_id, limit, cursor_of_q(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn tx_detail(State(s): State<AppState>, Path(hash): Path<String>) -> ApiResult<Json<Value>> {
    let h = parse_b256(&hash)
        .ok_or_else(|| ApiError::bad_request("transaction hash must be 32 bytes of hex"))?;
    read::tx_detail(&s.pool, s.instance_id, &h)
        .await
        .map_err(internal)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("transaction"))
}

/// State diff via the node's prestate tracer. The explorer never invents a
/// diff: when the node cannot serve one, the answer says so with the node's
/// own reason, exactly like every other capability.
async fn tx_state_diff(
    State(s): State<AppState>,
    Path(hash): Path<String>,
) -> ApiResult<Json<Value>> {
    let h = parse_b256(&hash)
        .ok_or_else(|| ApiError::bad_request("transaction hash must be 32 bytes of hex"))?;
    let row = sqlx::query(
        "SELECT block_number FROM transactions
         WHERE instance_id = $1 AND hash = $2 AND canonical = true LIMIT 1",
    )
    .bind(s.instance_id)
    .bind(h.as_slice())
    .fetch_optional(&s.pool)
    .await
    .map_err(|e| internal(anyhow::Error::new(e)))?;
    let Some(row) = row else {
        return Err(ApiError::not_found("transaction"));
    };
    let block_number: i64 = row.get("block_number");

    let traced = s
        .rpc
        .call_trace(
            "debug_traceTransaction",
            json!([
                format!("0x{}", hex::encode(h.as_slice())),
                {"tracer": "prestateTracer", "tracerConfig": {"diffMode": true}}
            ]),
        )
        .await;

    let value = match traced {
        Err(e) if e.is_unavailable() => json!({
            "supported": false,
            "reason": format!("the node does not provide a prestate tracer: {}", e.detail()),
        }),
        Err(e) => json!({
            "supported": false,
            "reason": format!("the node rejected the prestate trace request: {}", e.detail()),
        }),
        Ok(v) => match normalize_prestate_diff(&v) {
            Some((diff_mode, accounts)) => json!({
                "supported": true,
                "tracer": "prestateTracer",
                "diffMode": diff_mode,
                "block_number": block_number,
                "accounts": accounts,
            }),
            None => json!({
                "supported": false,
                "reason": "the node returned a response that is not a prestate state map (it may have ignored the tracer option)",
            }),
        },
    };
    Ok(Json(value))
}

/// Normalise a `prestateTracer` result. Nodes disagree on the shape:
/// geth returns a flat address map whose fields are `[before, after]` pairs;
/// Anvil returns `{"pre": {...}, "post": {...}}` state snapshots; a node that
/// ignores the config returns a plain prestate map with no "before" values.
/// Returns `None` when the payload is not a prestate answer at all.
fn normalize_prestate_diff(v: &Value) -> Option<(bool, Vec<Value>)> {
    let obj = v.as_object()?;
    // A structLogs/callTracer answer (nodes that ignore the tracer option) has
    // none of the prestate fields and must not be presented as a diff.
    if obj.contains_key("structLogs") || obj.contains_key("calls") || obj.contains_key("gas") {
        return None;
    }
    // Anvil style: separate pre and post snapshots.
    if obj.get("pre").is_some() || obj.get("post").is_some() {
        let pre = obj.get("pre").and_then(|p| p.as_object()).cloned().unwrap_or_default();
        let post = obj.get("post").and_then(|p| p.as_object()).cloned().unwrap_or_default();
        let accounts = merge_pre_post(&pre, &post);
        return Some((true, accounts));
    }
    let mut diff_mode = false;
    let mut accounts = Vec::new();
    for (address, entry) in obj {
        let entry = entry.as_object()?;
        let mut account = json!({"address": address});
        let mut has = false;
        for field in ["balance", "nonce", "code"] {
            if let Some(val) = entry.get(field) {
                has = true;
                if let Some(pair) = val.as_array().filter(|a| a.len() == 2) {
                    diff_mode = true;
                    account[field] = json!({"before": pair[0], "after": pair[1]});
                } else {
                    account[field] = json!({"state": val});
                }
            }
        }
        if let Some(storage) = entry.get("storage").and_then(|s| s.as_object()) {
            let mut changes = Vec::new();
            for (key, val) in storage {
                has = true;
                if let Some(pair) = val.as_array().filter(|a| a.len() == 2) {
                    diff_mode = true;
                    changes.push(json!({"key": key, "before": pair[0], "after": pair[1]}));
                } else {
                    changes.push(json!({"key": key, "state": val}));
                }
            }
            if !changes.is_empty() {
                account["storage"] = Value::Array(changes);
            }
        }
        if has {
            accounts.push(account);
        }
    }
    if accounts.is_empty() {
        return None;
    }
    Some((diff_mode, accounts))
}

/// Merge Anvil's `pre`/`post` snapshots into one account list. A field or
/// account missing on one side is reported as `null`, never invented.
fn merge_pre_post(
    pre: &serde_json::Map<String, Value>,
    post: &serde_json::Map<String, Value>,
) -> Vec<Value> {
    // An address can sit in both snapshots; it must appear exactly once.
    let mut addrs: Vec<&String> = pre.keys().chain(post.keys()).collect();
    addrs.sort();
    addrs.dedup();
    let mut accounts = Vec::new();
    for addr in addrs {
        let pre_e = pre.get(addr).and_then(|e| e.as_object());
        let post_e = post.get(addr).and_then(|e| e.as_object());
        let mut account = json!({"address": addr});
        for field in ["balance", "nonce", "code"] {
            let before = pre_e.and_then(|e| e.get(field)).filter(|v| !v.is_null());
            let after = post_e.and_then(|e| e.get(field)).filter(|v| !v.is_null());
            if before.is_some() || after.is_some() {
                account[field] = json!({
                    "before": before.map(hex_form),
                    "after": after.map(hex_form),
                });
            }
        }
        let mut keys: Vec<String> = Vec::new();
        for side in [pre_e, post_e] {
            if let Some(map) = side.and_then(|e| e.get("storage")).and_then(|s| s.as_object()) {
                for k in map.keys() {
                    if !keys.contains(k) {
                        keys.push(k.clone());
                    }
                }
            }
        }
        if !keys.is_empty() {
            let changes: Vec<Value> = keys
                .iter()
                .map(|k| {
                    let before = pre_e
                        .and_then(|e| e.get("storage"))
                        .and_then(|s| s.get(k))
                        .filter(|v| !v.is_null());
                    let after = post_e
                        .and_then(|e| e.get("storage"))
                        .and_then(|s| s.get(k))
                        .filter(|v| !v.is_null());
                    json!({"key": k, "before": before.map(hex_form), "after": after.map(hex_form)})
                })
                .collect();
            account["storage"] = Value::Array(changes);
        }
        accounts.push(account);
    }
    accounts
}

/// The node's own value, as a hex string: Anvil sometimes sends a nonce as a
/// JSON number, and the wire contract is decimal-or-hex strings, never floats.
fn hex_form(v: &Value) -> Value {
    match v {
        Value::String(_) | Value::Array(_) => v.clone(),
        Value::Number(n) => Value::String(format!("0x{:x}", n.as_u64().unwrap_or_default())),
        other => Value::String(other.to_string()),
    }
}

async fn address_detail(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    read::address::address_detail(&s.pool, Some(&s.rpc), s.instance_id, &a, block_of_q(&q))
        .await
        .map_err(internal)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("address"))
}

async fn address_transactions(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    read::tokens::address_transactions(&s.pool, s.instance_id, &a, limit_of(&q), cursor_of_q(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn address_internal(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    read::tokens::address_internal(&s.pool, s.instance_id, &a, limit_of(&q), cursor_of_q(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn address_transfers(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    read::tokens::address_token_transfers(&s.pool, s.instance_id, &a, limit_of(&q), transfer_cursor_of_q(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn address_tokens(
    State(s): State<AppState>,
    Path(address): Path<String>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    let detail = read::address::address_detail(&s.pool, None, s.instance_id, &a, None)
        .await
        .map_err(internal)?
        .ok_or_else(|| ApiError::not_found("address"))?;
    Ok(Json(json!({"items": detail.get("tokens").cloned().unwrap_or(Value::Array(vec![])),
                    "next_cursor": Value::Null, "has_more": false})))
}

async fn address_nfts(
    State(s): State<AppState>,
    Path(address): Path<String>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    let detail = read::address::address_detail(&s.pool, None, s.instance_id, &a, None)
        .await
        .map_err(internal)?
        .ok_or_else(|| ApiError::not_found("address"))?;
    Ok(Json(json!({"items": detail.get("nfts").cloned().unwrap_or(Value::Array(vec![])),
                    "next_cursor": Value::Null, "has_more": false})))
}

async fn address_creations(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    read::tokens::address_creations(&s.pool, s.instance_id, &a, limit_of(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn address_logs(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("address must be 20 bytes of hex"))?;
    read::tokens::address_logs(&s.pool, s.instance_id, &a, limit_of(&q), cursor_of_q(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn tokens(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    read::tokens::list_tokens(&s.pool, s.instance_id, limit_of(&q), q.get("cursor").cloned())
        .await
        .map(Json)
        .map_err(internal)
}

async fn token_detail(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    let mut value = match read::tokens::token_detail(&s.pool, s.instance_id, &a)
        .await
        .map_err(internal)?
    {
        Some(v) => v,
        None => {
            // The indexer detects tokens for contract creations; a token seen
            // only in transfer logs is detected here, on demand, once.
            let head = explorer_core::db::chain::active_instance(&s.pool).await
                .ok()
                .flatten()
                .and_then(|i| i.head_number)
                .unwrap_or(0) as u64;
            let code = s
                .rpc
                .call(
                    "eth_getCode",
                    serde_json::json!([format!("0x{}", explorer_core::util::hex::encode(a.as_slice())),
                                       "latest"]),
                )
                .await
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .map(|s| s.trim_start_matches("0x").to_string())
                .unwrap_or_default();
            if code.is_empty() || code == "0x" {
                return Err(ApiError::not_found("token (no code at this address)"));
            }
            let info = explorer_core::tokens::detect(&s.rpc, &a, head, code.len()).await;
            if info.standard == explorer_core::decode::Standard::Unknown
                && info.name.is_none()
                && info.symbol.is_none()
            {
                return Err(ApiError::not_found("token (no token metadata on chain)"));
            }
            sqlx::query(
                "INSERT INTO token_contracts
                 (instance_id, address, standard, name, symbol, decimals, total_supply,
                  metadata_state, detection, detection_block, decimals_source, confidence,
                  first_seen_block)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
                 ON CONFLICT (instance_id, address, standard) DO UPDATE SET
                   name = EXCLUDED.name, symbol = EXCLUDED.symbol, decimals = EXCLUDED.decimals,
                   total_supply = EXCLUDED.total_supply, metadata_state = EXCLUDED.metadata_state,
                   detection = EXCLUDED.detection, detection_block = EXCLUDED.detection_block,
                   decimals_source = EXCLUDED.decimals_source, confidence = EXCLUDED.confidence",
            )
            .bind(s.instance_id)
            .bind(a.as_slice())
            .bind(info.standard.as_str())
            .bind(&info.name)
            .bind(&info.symbol)
            .bind(info.decimals.map(|d| d as i32))
            .bind(info.total_supply.map(explorer_core::util::u256_to_dec))
            .bind(&info.metadata_state)
            .bind(&info.detection)
            .bind(head as i64)
            .bind(&info.decimals_source)
            .bind(&info.confidence)
            .bind(head as i64)
            .execute(&s.pool)
            .await
            .map_err(|e| internal(anyhow::anyhow!(e)))?;
            if info.standard != explorer_core::decode::Standard::Erc20 {
                // The shape classified earlier rows as ERC-20; the detected
                // standard is what the token really is (for example a wrapped
                // native token), so the rows follow it.
                sqlx::query(
                    "UPDATE token_transfers SET standard=$3
                     WHERE instance_id=$1 AND token=$2 AND standard='erc20'",
                )
                .bind(s.instance_id)
                .bind(a.as_slice())
                .bind(info.standard.as_str())
                .execute(&s.pool)
                .await
                .map_err(|e| internal(anyhow::anyhow!(e)))?;
            }
            read::tokens::token_detail(&s.pool, s.instance_id, &a)
                .await
                .map_err(internal)?
                .ok_or_else(|| ApiError::not_found("token"))?
        }
    };
    // An on-chain balanceOf read is offered next to the derived balances and
    // labelled separately.
    if let Some(holder) = q.get("holder").and_then(|h| parse_address(h)) {
        let verified = read::address::erc20_balance(&s.pool, Some(&s.rpc), s.instance_id, &a, &holder)
            .await
            .map_err(internal)?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("verified_balance".to_string(), verified);
        }
    }
    Ok(Json(value))
}

async fn token_transfers(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    read::tokens::token_transfers(&s.pool, s.instance_id, &a, limit_of(&q), transfer_cursor_of_q(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn token_holders(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    let items = read::tokens::erc20_holders(&s.pool, s.instance_id, &a, limit_of(&q))
        .await
        .map_err(internal)?;
    Ok(Json(json!({"items": items, "next_cursor": Value::Null, "has_more": false,
                    "source": "derived from logs"})))
}

async fn token_balance(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    let holder = q
        .get("holder")
        .and_then(|h| parse_address(h))
        .ok_or_else(|| ApiError::bad_request("holder query parameter is required"))?;
    read::address::erc20_balance(&s.pool, Some(&s.rpc), s.instance_id, &a, &holder)
        .await
        .map(Json)
        .map_err(internal)
}

/// CSV exports page far wider than the JSON views: the default is 10 000 rows
/// and the ceiling 100 000, with the same cursor mechanics as the JSON
/// endpoints. When the export is cut short the response says so in headers
/// (`x-export-truncated`, `x-export-next-cursor`) — the file itself stays pure
/// data.
fn csv_limit_of(q: &HashMap<String, String>) -> i64 {
    q.get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v.clamp(1, 100_000))
        .unwrap_or(10_000)
}

fn csv_response(
    filename: &str,
    body: String,
    truncated: bool,
    next_cursor: Option<&str>,
) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(CONTENT_DISPOSITION, value);
    }
    if truncated {
        headers.insert(
            HeaderName::from_static("x-export-truncated"),
            HeaderValue::from_static("true"),
        );
        if let Some(cursor) = next_cursor {
            if let Ok(value) = HeaderValue::from_str(cursor) {
                headers.insert(HeaderName::from_static("x-export-next-cursor"), value);
            }
        }
    }
    (headers, body).into_response()
}

async fn token_transfers_csv(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    let value = read::tokens::token_transfers(
        &s.pool,
        s.instance_id,
        &a,
        csv_limit_of(&q),
        transfer_cursor_of_q(&q),
    )
    .await
    .map_err(internal)?;
    let items = value.get("items").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let body = explorer_core::csv::transfers_csv(items);
    let filename = format!(
        "token-transfers-{}.csv",
        explorer_core::util::hex::encode(a.as_slice())
    );
    Ok(csv_response(
        &filename,
        body,
        value.get("has_more").and_then(|h| h.as_bool()).unwrap_or(false),
        value.get("next_cursor").and_then(|c| c.as_str()),
    ))
}

async fn token_holders_csv(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Response> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    // Balances are derived from indexed canonical transfers, exactly as the
    // JSON holders endpoint reports them; the export carries the same rows.
    let items = read::tokens::erc20_holders(&s.pool, s.instance_id, &a, csv_limit_of(&q))
        .await
        .map_err(internal)?;
    let body = explorer_core::csv::holders_csv(&items);
    let filename = format!("token-holders-{}.csv", explorer_core::util::hex::encode(a.as_slice()));
    Ok(csv_response(&filename, body, false, None))
}

async fn token_dex(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("token address must be 20 bytes of hex"))?;
    read::tokens::token_dex_activity(&s.pool, s.instance_id, &a, limit_of(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn nft_collection(
    State(s): State<AppState>,
    Path(address): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("collection address must be 20 bytes of hex"))?;
    read::tokens::nft_collection(&s.pool, s.instance_id, &a, limit_of(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn nft_token(
    State(s): State<AppState>,
    Path((address, token_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("collection address must be 20 bytes of hex"))?;
    let id = parse_block_id(&token_id)
        .ok_or_else(|| ApiError::bad_request("token id must be a decimal or 0x-hex integer"))?;
    let mut value = read::tokens::nft_token(&s.pool, s.instance_id, &a, &alloy_primitives::U256::from(id))
        .await
        .map_err(internal)?
        .ok_or_else(|| ApiError::not_found("token id"))?;
    // Metadata is fetched only when a token page asks for it, with a size,
    // timeout and private-address limit, and the result is cached.
    let standard = value
        .get("nft")
        .and_then(|n| n.get("standard"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    if !standard.is_empty() {
        let (metadata, state, uri) = read::tokens::ensure_nft_metadata(
            &s.pool,
            &s.rpc,
            s.instance_id,
            &a,
            &alloy_primitives::U256::from(id),
            &standard,
        )
        .await
        .map_err(internal)?;
        if let Some(nft) = value.get_mut("nft").and_then(|n| n.as_object_mut()) {
            nft.insert("metadata".to_string(), metadata);
            nft.insert("metadata_state".to_string(), Value::String(state));
            if let Some(uri) = uri {
                nft.insert("token_uri".to_string(), Value::String(uri));
            }
        }
    }
    Ok(Json(value))
}

async fn contracts(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let tab = q.get("tab").map(String::as_str).unwrap_or("recent");
    if !matches!(tab, "recent" | "verified" | "all") {
        return Err(ApiError::bad_request("tab must be recent, verified or all"));
    }
    let cursor = q.get("cursor").and_then(|c| read::tokens::parse_contract_cursor(c));
    read::tokens::list_contracts(&s.pool, s.instance_id, tab, limit_of(&q), cursor)
        .await
        .map(Json)
        .map_err(internal)
}

async fn contract_detail(
    State(s): State<AppState>,
    Path(address): Path<String>,
) -> ApiResult<Json<Value>> {
    let a = parse_address(&address)
        .ok_or_else(|| ApiError::bad_request("contract address must be 20 bytes of hex"))?;
    read::tokens::contract_detail(&s.pool, s.instance_id, &a)
        .await
        .map_err(internal)?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("contract"))
}

async fn logs(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    if let (Some(from), Some(to)) = (
        q.get("from_block").and_then(|v| parse_block_id(v)),
        q.get("to_block").and_then(|v| parse_block_id(v)),
    ) {
        if from > to {
            return Err(ApiError::bad_request("from_block must not be greater than to_block"));
        }
    }
    if q.get("address").is_some() && parse_address(q.get("address").unwrap()).is_none() {
        return Err(ApiError::bad_request("address filter must be 20 bytes of hex"));
    }
    for key in ["topic0", "topic1", "topic2", "topic3"] {
        if q.get(key).is_some() && parse_b256(q.get(key).unwrap()).is_none() {
            return Err(ApiError::bad_request(format!("{key} must be 32 bytes of hex")));
        }
    }
    let filter = read::tokens::parse_log_filter(&q);
    read::tokens::list_logs(&s.pool, s.instance_id, &filter, limit_of(&q))
        .await
        .map(Json)
        .map_err(internal)
}

async fn search(
    State(s): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> ApiResult<Json<Value>> {
    let query = q.get("q").cloned().unwrap_or_default();
    read::search(&s.pool, s.instance_id, &query).await.map(Json).map_err(internal)
}

async fn events_stream(State(s): State<AppState>) -> Sse<impl futures::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = s.events.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|item| async move {
        match item {
            Ok(value) => {
                let kind = value.get("type").and_then(|t| t.as_str()).unwrap_or("message");
                let data = value.get("data").cloned().unwrap_or(Value::Null);
                Some(Ok(Event::default().event(kind).data(data.to_string())))
            }
            Err(_) => None,
        }
    });
    // Flush an initial chunk so the Next.js proxy opens the stream even
    // when the chain is idle and the next keep-alive is 15 seconds away.
    let ready = futures::stream::once(async { Ok(Event::default().comment("connected")) });
    Sse::new(ready.chain(stream)).keep_alive(
        KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("ping"),
    )
}

#[allow(dead_code)]
fn header(value: &str) -> HeaderValue {
    HeaderValue::from_str(value).unwrap_or(HeaderValue::from_static("application/json"))
}
