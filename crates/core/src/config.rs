use std::time::Duration;

use anyhow::{Context, Result};

/// Runtime configuration. Every value is env-driven so that the same image can
/// serve Docker, external-Ganache and test profiles without rebuilds.
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub rpc_http_url: String,
    pub rpc_ws_url: Option<String>,
    pub chain_label: String,
    pub start_block: Option<u64>,
    /// `START_BLOCK=head-N`: resolve the start against the node head.
    pub start_from_head: Option<u64>,
    /// Stop indexing after this block. `None` follows the node head.
    pub end_block: Option<u64>,
    pub poll_interval: Duration,
    pub fetch_concurrency: usize,
    pub rpc_batch_size: usize,
    pub rpc_timeout: Duration,
    pub rpc_retries: u32,
    pub trace_concurrency: usize,
    pub trace_timeout: Duration,
    pub trace_enabled: bool,
    pub enrichment_concurrency: usize,
    pub metadata_concurrency: usize,
    pub reorg_depth: u64,
    pub confirmations: u64,
    pub api_bind: String,
    pub api_port: u16,
    pub metrics_detail: bool,
    /// Probing exotic methods can be slow on a public endpoint; a run may
    /// skip it and say so instead of claiming the node supports them.
    pub probe_capabilities: bool,
    /// The chain's native asset. Ethereum mainnet is ETH with 18 decimals;
    /// this is chain identity, not a price.
    pub native_symbol: String,
    pub native_decimals: u32,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn env_or(name: &str, default: &str) -> String {
    env(name).unwrap_or_else(|| default.to_string())
}

fn env_u64(name: &str, default: u64) -> Result<u64> {
    match env(name) {
        None => Ok(default),
        Some(v) => v
            .parse::<u64>()
            .with_context(|| format!("{name} must be an unsigned integer, got {v:?}")),
    }
}

fn env_ms(name: &str, default_ms: u64) -> Result<Duration> {
    Ok(Duration::from_millis(env_u64(name, default_ms)?))
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url = env("DATABASE_URL")
            .unwrap_or_else(|| "postgres://explorer:explorer@postgres:5432/explorer".to_string());
        let rpc_http_url =
            env("RPC_HTTP_URL").unwrap_or_else(|| "http://127.0.0.1:7545".to_string());
        let (start_block, start_from_head) = match env("START_BLOCK") {
            None => (None, None),
            Some(v) if v.eq_ignore_ascii_case("genesis") => (Some(0), None),
            Some(v) if v.starts_with("head-") => {
                let offset = v[5..].parse::<u64>().with_context(|| {
                    format!("START_BLOCK must be a block number, 'genesis' or 'head-N', got {v:?}")
                })?;
                (None, Some(offset))
            }
            Some(v) => (
                Some(v.parse::<u64>().with_context(|| {
                    format!("START_BLOCK must be a block number, 'genesis' or 'head-N', got {v:?}")
                })?),
                None,
            ),
        };
        let end_block = match env("END_BLOCK") {
            None => None,
            Some(v) => Some(
                v.parse::<u64>()
                    .with_context(|| format!("END_BLOCK must be a block number, got {v:?}"))?,
            ),
        };
        Ok(Self {
            database_url,
            rpc_http_url,
            rpc_ws_url: env("RPC_WS_URL"),
            chain_label: env_or("CHAIN_LABEL", "local-ganache"),
            start_block,
            start_from_head,
            end_block,
            poll_interval: env_ms("POLL_INTERVAL_MS", 1_000)?,
            fetch_concurrency: env_u64("FETCH_CONCURRENCY", 8)? as usize,
            rpc_batch_size: env_u64("RPC_BATCH_SIZE", 20)?.max(1) as usize,
            rpc_timeout: env_ms("RPC_TIMEOUT_MS", 15_000)?,
            rpc_retries: env_u64("RPC_RETRIES", 5)? as u32,
            trace_concurrency: env_u64("TRACE_CONCURRENCY", 2)?.max(1) as usize,
            trace_timeout: env_ms("TRACE_TIMEOUT_MS", 30_000)?,
            trace_enabled: env_or("TRACE_ENABLED", "true") != "false",
            enrichment_concurrency: env_u64("ENRICHMENT_CONCURRENCY", 2)?.max(1) as usize,
            metadata_concurrency: env_u64("METADATA_CONCURRENCY", 2)?.max(1) as usize,
            reorg_depth: env_u64("REORG_DEPTH", 64)?,
            confirmations: env_u64("CONFIRMATIONS", 0)?,
            api_bind: env_or("API_BIND", "0.0.0.0"),
            api_port: env_u64("API_PORT", 8080)? as u16,
            metrics_detail: env_or("METRICS_DETAIL", "true") != "false",
            probe_capabilities: env_or("PROBE_CAPABILITIES", "true") != "false",
            native_symbol: env_or("NATIVE_SYMBOL", "ETH"),
            native_decimals: env_u64("NATIVE_DECIMALS", 18)?.min(77) as u32,
        })
    }

    pub fn with_end_block(mut self, block: u64) -> Self {
        self.end_block = Some(block);
        self
    }

    pub fn with_start_block(mut self, block: u64) -> Self {
        self.start_block = Some(block);
        self
    }

    pub fn api_addr(&self) -> String {
        format!("{}:{}", self.api_bind, self.api_port)
    }
}
