use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use rand::Rng;
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::config::Config;

#[derive(Debug, Clone, thiserror::Error)]
pub enum RpcError {
    #[error("transport error: {0}")]
    Transport(String),
    #[error("rpc error {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("method not available: {0}")]
    Unavailable(String),
    #[error("malformed response: {0}")]
    Malformed(String),
}

impl RpcError {
    /// A negative JSON-RPC code or a node saying the method does not exist. This
    /// is a capability fact, not an indexer failure to retry.
    pub fn is_unavailable(&self) -> bool {
        match self {
            RpcError::Unavailable(_) => true,
            RpcError::Rpc { code, message } => {
                matches!(code, -32601)
                    || message.contains("does not exist")
                    || message.contains("is not available")
                    || message.contains("not supported")
                    || message.contains("unsupported")
            }
            _ => false,
        }
    }

    pub fn is_transient(&self) -> bool {
        match self {
            RpcError::Transport(_) => true,
            // -32000 is the generic "VM Exception" code on Ganache: a revert
            // is a result, not a transport problem, and must never be retried.
            RpcError::Rpc { code, message } => {
                matches!(code, -32005)
                    || (message.contains("rate") && message.contains("limit"))
                    || message.contains("request limit")
                    || message.contains("timed out")
                    || message.contains("busy")
            }
            _ => false,
        }
    }

    pub fn detail(&self) -> String {
        self.to_string()
    }
}

fn classify_error(obj: &Value) -> RpcError {
    let code = obj.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
    let message = obj
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("unknown rpc error")
        .to_string();
    let err = RpcError::Rpc { code, message };
    if err.is_unavailable() {
        return RpcError::Unavailable(err.detail());
    }
    err
}

fn response_id(item: &Value) -> Result<u64, RpcError> {
    item.get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::Malformed("missing or invalid RPC response id".into()))
}

fn response_result(mut item: Value) -> Result<Value, RpcError> {
    if let Some(err) = item.get("error") {
        return Err(classify_error(err));
    }
    // Move large payloads, especially structLogs, out of the envelope.
    item.get_mut("result")
        .map(Value::take)
        .ok_or_else(|| RpcError::Malformed("RPC response has no result field".into()))
}

/// JSON-RPC permits a batch to arrive in any order. Concurrent calls share
/// the ID counter, so a batch's IDs need not be consecutive.
fn ordered_results(ids: &[u64], response: Value) -> Result<Vec<Result<Value, RpcError>>, RpcError> {
    let Value::Array(items) = response else {
        return Err(RpcError::Malformed("batch: response is not an array".into()));
    };
    if items.len() != ids.len() {
        return Err(RpcError::Malformed(format!(
            "batch: expected {} responses, got {}",
            ids.len(),
            items.len()
        )));
    }
    let mut by_id = HashMap::with_capacity(ids.len());
    for item in items {
        let id = response_id(&item)?;
        if by_id.insert(id, item).is_some() {
            return Err(RpcError::Malformed(format!("batch: duplicate id {id}")));
        }
    }
    ids.iter()
        .map(|id| {
            let item = by_id.remove(id).ok_or_else(|| {
                RpcError::Malformed(format!("batch: missing response for id {id}"))
            })?;
            Ok(response_result(item))
        })
        .collect()
}

#[derive(Clone)]
pub struct RpcClient {
    http: reqwest::Client,
    url: String,
    retries: u32,
    batch_size: usize,
    semaphore: Arc<Semaphore>,
    trace_semaphore: Arc<Semaphore>,
    trace_timeout: Duration,
    next_id: Arc<AtomicU64>,
}

impl RpcClient {
    pub fn new(cfg: &Config) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(cfg.rpc_timeout)
            .user_agent("evm-explorer/0.1")
            .build()
            .context("building HTTP client")?;
        Ok(Self {
            http,
            url: cfg.rpc_http_url.clone(),
            retries: cfg.rpc_retries,
            batch_size: cfg.rpc_batch_size,
            semaphore: Arc::new(Semaphore::new(cfg.fetch_concurrency.max(1))),
            trace_semaphore: Arc::new(Semaphore::new(cfg.trace_concurrency.max(1))),
            trace_timeout: cfg.trace_timeout,
            next_id: Arc::new(AtomicU64::new(1)),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    fn id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Single JSON-RPC call with bounded retries. Capability errors are returned
    /// immediately: retrying an unimplemented method only wastes time.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let mut attempt = 0u32;
        loop {
            let permit = self
                .semaphore
                .acquire()
                .await
                .map_err(|e| RpcError::Transport(format!("semaphore closed: {e}")))?;
            let res = self.call_once(method, &params, None).await;
            drop(permit);

            match res {
                Ok(v) => return Ok(v),
                Err(e) => {
                    if e.is_transient() && attempt < self.retries {
                        attempt += 1;
                        backoff(attempt).await;
                        continue;
                    }
                    return Err(e);
                }
            }
        }
    }

    /// Single call that does not compete for the shared concurrency budget, for
    /// trace requests that have their own (smaller) budget.
    pub async fn call_trace(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let permit = self
            .trace_semaphore
            .acquire()
            .await
            .map_err(|e| RpcError::Transport(format!("trace semaphore closed: {e}")))?;
        let res = self.call_once(method, &params, Some(self.trace_timeout)).await;
        drop(permit);
        res
    }

    async fn call_once(
        &self,
        method: &str,
        params: &Value,
        timeout: Option<Duration>,
    ) -> Result<Value, RpcError> {
        let id = self.id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut request = self.http.post(&self.url).json(&body);
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        let resp = request
            .send()
            .await
            .map_err(|e| RpcError::Transport(format!("{method}: {e}")))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| RpcError::Transport(format!("{method}: reading body: {e}")))?;
        if !status.is_success() {
            return Err(RpcError::Transport(format!(
                "{method}: HTTP {status} ({} bytes)",
                text.len()
            )));
        }
        if text.trim().is_empty() {
            return Err(RpcError::Malformed(format!("{method}: empty response body")));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| RpcError::Malformed(format!("{method}: {e}")))?;
        if response_id(&v)? != id {
            return Err(RpcError::Malformed(format!("{method}: mismatched response id")));
        }
        response_result(v)
    }

    /// Batch RPC with chunking. Individual item failures are reported per item;
    /// the whole chunk is retried only for transport failures.
    pub async fn batch(&self, calls: Vec<(String, Value)>) -> Vec<Result<Value, RpcError>> {
        let mut out: Vec<Result<Value, RpcError>> = Vec::with_capacity(calls.len());
        for chunk in calls.chunks(self.batch_size.max(1)) {
            out.extend(self.batch_chunk(chunk).await);
        }
        out
    }

    async fn batch_chunk(&self, chunk: &[(String, Value)]) -> Vec<Result<Value, RpcError>> {
        if chunk.len() == 1 {
            let (method, params) = &chunk[0];
            return vec![self.call(method, params.clone()).await];
        }
        let mut attempt = 0u32;
        loop {
            let permit = match self.semaphore.acquire().await {
                Ok(p) => p,
                Err(e) => {
                    return chunk
                        .iter()
                        .map(|_| Err(RpcError::Transport(format!("semaphore closed: {e}"))))
                        .collect()
                }
            };
            let res = self.batch_once(chunk).await;
            drop(permit);
            match res {
                Ok(items) => return items,
                Err(e) if e.is_transient() && attempt < self.retries => {
                    attempt += 1;
                    backoff(attempt).await;
                    if attempt == self.retries {
                        // Last resort: call each item individually so one bad
                        // element cannot lose the whole chunk.
                        let mut out = Vec::with_capacity(chunk.len());
                        for (method, params) in chunk {
                            out.push(self.call(method, params.clone()).await);
                        }
                        return out;
                    }
                }
                Err(e) => return vec![Err(e); chunk.len()],
            }
        }
    }

    async fn batch_once(
        &self,
        chunk: &[(String, Value)],
    ) -> Result<Vec<Result<Value, RpcError>>, RpcError> {
        let mut payload = Vec::with_capacity(chunk.len());
        let mut ids = Vec::with_capacity(chunk.len());
        for (method, params) in chunk {
            let id = self.id();
            ids.push(id);
            payload.push(json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            }));
        }
        let resp = self
            .http
            .post(&self.url)
            .json(&Value::Array(payload))
            .send()
            .await
            .map_err(|e| RpcError::Transport(format!("batch: {e}")))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| RpcError::Transport(format!("batch body: {e}")))?;
        if !status.is_success() {
            return Err(RpcError::Transport(format!("batch: HTTP {status}")));
        }
        let parsed: Value = serde_json::from_str(&text)
            .map_err(|e| RpcError::Malformed(format!("batch: {e}")))?;
        ordered_results(&ids, parsed)
    }
}

async fn backoff(attempt: u32) {
    let base = 250u64.saturating_mul(1 << (attempt.min(5) as u64));
    let jitter = {
        let mut rng = rand::rng();
        rng.random_range(0..=base / 2 + 1)
    };
    tokio::time::sleep(Duration::from_millis(base + jitter)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_matches_results_and_errors_to_the_request_order() {
        let items = json!([
            {"id": 19, "result": null},
            {"id": 6, "error": {"code": -32601, "message": "missing method"}},
            {"id": 2, "result": {"number": "0x11"}}
        ]);
        let ordered = ordered_results(&[2, 6, 19], items).unwrap();
        assert_eq!(ordered[0].as_ref().unwrap(), &json!({"number": "0x11"}));
        assert!(ordered[1].as_ref().unwrap_err().is_unavailable());
        assert!(ordered[2].as_ref().unwrap().is_null());
    }

    #[test]
    fn ambiguous_batch_ids_never_get_assigned_by_position() {
        for items in [
            json!([{"id": 2, "result": 1}, {"id": 2, "result": 2}]),
            json!([{"id": 2, "result": 1}, {"id": 3, "result": 2}]),
            json!([{"id": 2, "result": 1}, {"result": 2}]),
            json!([{"id": 2, "result": 1}, {"id": null, "result": 2}]),
            json!([{"id": 2, "result": 1}]),
        ] {
            assert!(matches!(ordered_results(&[2, 5], items), Err(RpcError::Malformed(_))));
        }
    }

    #[test]
    fn unavailable_is_not_transient() {
        let e = RpcError::Rpc {
            code: -32601,
            message: "method foo does not exist/is not available".into(),
        };
        assert!(e.is_unavailable());
        assert!(!e.is_transient());
    }

    #[test]
    fn ganache_message_is_classified_as_unavailable() {
        let v = json!({"code": -32700, "message": "The method trace_block does not exist/is not available"});
        let e = classify_error(&v);
        assert!(e.is_unavailable());
    }

    #[test]
    fn rate_limit_is_transient() {
        let v = json!({"code": -32005, "message": "rate limit exceeded"});
        let e = classify_error(&v);
        assert!(e.is_transient());
        assert!(!e.is_unavailable());
    }
}
