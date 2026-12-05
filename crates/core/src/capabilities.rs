use serde_json::{json, Value};

use crate::rpc::{RpcClient, RpcError};

#[derive(Debug, Clone, PartialEq)]
pub struct Capability {
    pub method: String,
    pub variant: String,
    pub status: String,
    pub detail: Option<String>,
}

impl Capability {
    pub fn supported(method: &str, variant: &str, detail: impl Into<Option<String>>) -> Self {
        Self {
            method: method.into(),
            variant: variant.into(),
            status: "supported".into(),
            detail: detail.into(),
        }
    }

    pub fn unsupported(method: &str, variant: &str, detail: impl Into<Option<String>>) -> Self {
        Self {
            method: method.into(),
            variant: variant.into(),
            status: "unsupported".into(),
            detail: detail.into(),
        }
    }

    pub fn unknown(method: &str, variant: &str, detail: impl Into<Option<String>>) -> Self {
        Self {
            method: method.into(),
            variant: variant.into(),
            status: "unknown".into(),
            detail: detail.into(),
        }
    }
}

fn classify<T>(method: &str, variant: &str, result: Result<T, RpcError>, ok: bool) -> Capability {
    match result {
        Ok(_) if ok => Capability::supported(method, variant, None::<String>),
        Ok(_) => Capability::unknown(
            method,
            variant,
            Some("call succeeded but the response shape is not what the feature needs".into()),
        ),
        Err(e) if e.is_unavailable() => Capability::unsupported(method, variant, Some(e.detail())),
        Err(e) => Capability::unknown(method, variant, Some(e.detail())),
    }
}

/// Probe the node's real behaviour and record what actually worked. A method
/// that merely fails on bad parameters is still "supported"; only an explicit
/// "does not exist / is not available" answer is "unsupported".
pub async fn probe(client: &RpcClient) -> Vec<Capability> {
    let mut caps = Vec::new();

    caps.push(classify(
        "web3_clientVersion",
        "",
        client.call("web3_clientVersion", json!([])).await,
        true,
    ));
    caps.push(classify("eth_chainId", "", client.call("eth_chainId", json!([])).await, true));
    caps.push(classify("net_version", "", client.call("net_version", json!([])).await, true));

    // Batch support: two well-known calls in one HTTP request.
    let batch = client
        .batch(vec![
            ("eth_chainId".to_string(), json!([])),
            ("eth_blockNumber".to_string(), json!([])),
        ])
        .await;
    let batch_ok = batch.len() == 2 && batch.iter().all(|r| r.is_ok());
    caps.push(if batch_ok {
        Capability::supported("eth_batch", "", None::<String>)
    } else {
        Capability::unsupported(
            "eth_batch",
            "",
            Some("node did not answer a JSON-RPC batch request".into()),
        )
    });

    let latest = client.call("eth_getBlockByNumber", json!(["latest", false])).await;
    let head = latest.as_ref().ok().cloned();
    caps.push(classify("eth_getBlockByNumber", "latest", latest, true));

    for tag in ["safe", "finalized"] {
        let res = client.call("eth_getBlockByNumber", json!([tag, false])).await;
        let cap = match res {
            Ok(Value::Null) => {
                Capability::unsupported("eth_getBlockByNumber", tag, Some("node returned null".into()))
            }
            Ok(_) => Capability::supported("eth_getBlockByNumber", tag, None::<String>),
            Err(e) if e.is_unavailable() => {
                Capability::unsupported("eth_getBlockByNumber", tag, Some(e.detail()))
            }
            Err(e) => Capability::unknown("eth_getBlockByNumber", tag, Some(e.detail())),
        };
        caps.push(cap);
    }

    let genesis_hash = client
        .call("eth_getBlockByNumber", json!(["0x0", false]))
        .await
        .ok()
        .and_then(|b| b.get("hash").and_then(|h| h.as_str()).map(str::to_string));

    if let Some(hash) = genesis_hash {
        caps.push(classify(
            "eth_getBlockByHash",
            "",
            client.call("eth_getBlockByHash", json!([hash, false])).await,
            true,
        ));
    }

    let head_number = head
        .as_ref()
        .and_then(|b| b.get("number").and_then(|n| n.as_str()))
        .and_then(|n| u64::from_str_radix(n.trim_start_matches("0x"), 16).ok());

    if let (Some(head_block), Some(n)) = (head.as_ref(), head_number) {
        // A node that has just started may have no transactions at the head.
        // Scan back for a block with one so the trace probes are real.
        let mut sample_tx: Option<String> = head_block
            .get("transactions")
            .and_then(|t| t.as_array())
            .and_then(|t| t.first())
            .and_then(|t| t.as_str())
            .map(str::to_string);
        let mut probe_block_number = n;
        if sample_tx.is_none() {
            let lowest = n.saturating_sub(256);
            let mut cursor = n;
            while cursor > lowest && sample_tx.is_none() {
                cursor -= 1;
                if let Ok(v) = client
                    .call("eth_getBlockByNumber", json!([format!("0x{cursor:x}"), false]))
                    .await
                {
                    sample_tx = v
                        .get("transactions")
                        .and_then(|t| t.as_array())
                        .and_then(|t| t.first())
                        .and_then(|t| t.as_str())
                        .map(str::to_string);
                    if sample_tx.is_some() {
                        probe_block_number = cursor;
                    }
                }
            }
        }

        caps.push(classify(
            "eth_getBlockReceipts",
            "",
            client.call("eth_getBlockReceipts", json!([format!("0x{n:x}")])).await,
            true,
        ));
        caps.push(classify(
            "eth_newFilter",
            "",
            client.call("eth_newFilter", json!([{"fromBlock": "latest", "toBlock": "latest"}])).await,
            true,
        ));
        caps.push(classify(
            "eth_feeHistory",
            "",
            client
                .call("eth_feeHistory", json!(["0x1", format!("0x{n:x}"), [] ]))
                .await,
            true,
        ));
        caps.push(classify(
            "eth_maxPriorityFeePerGas",
            "",
            client.call("eth_maxPriorityFeePerGas", json!([])).await,
            true,
        ));
        caps.push(classify(
            "eth_pendingTransactions",
            "",
            client.call("eth_pendingTransactions", json!([])).await,
            true,
        ));
        caps.push(classify("txpool_status", "", client.call("txpool_status", json!([])).await, true));
        caps.push(classify(
            "eth_getLogs",
            "",
            client
                .call("eth_getLogs", json!([{"fromBlock": "0x1", "toBlock": "0x1"}]))
                .await,
            true,
        ));

        // A representative transaction lets us probe the trace APIs for real.
        let _ = probe_block_number;
        if let Some(tx) = sample_tx {
            caps.push(classify(
                "eth_getTransactionByHash",
                "",
                client.call("eth_getTransactionByHash", json!([tx])).await,
                true,
            ));
            caps.push(classify(
                "eth_getTransactionReceipt",
                "",
                client.call("eth_getTransactionReceipt", json!([tx])).await,
                true,
            ));

            let call_tracer = client
                .call(
                    "debug_traceTransaction",
                    json!([tx, {"tracer": "callTracer", "tracerConfig": {"onlyTopCall": false}}]),
                )
                .await;
            let call_tracer_cap = match &call_tracer {
                Ok(v) if v.get("structLogs").is_some() => Capability::unsupported(
                    "debug_traceTransaction",
                    "callTracer",
                    Some("node ignored the tracer option and returned structLogs".into()),
                ),
                Ok(v) if v.get("type").is_some() || v.get("calls").is_some() => {
                    Capability::supported("debug_traceTransaction", "callTracer", None::<String>)
                }
                Ok(_) => Capability::unknown(
                    "debug_traceTransaction",
                    "callTracer",
                    Some("response is neither a call tree nor structLogs".into()),
                ),
                Err(e) if e.is_unavailable() => {
                    Capability::unsupported("debug_traceTransaction", "callTracer", Some(e.detail()))
                }
                Err(e) => Capability::unknown("debug_traceTransaction", "callTracer", Some(e.detail())),
            };
            caps.push(call_tracer_cap);

            let struct_logs = client
                .call(
                    "debug_traceTransaction",
                    json!([tx, {"enableMemory": true, "enableStorage": false}]),
                )
                .await;
            let struct_cap = match &struct_logs {
                Ok(v) if v.get("structLogs").and_then(|s| s.as_array()).is_some() => {
                    Capability::supported("debug_traceTransaction", "structLogs", None::<String>)
                }
                Ok(_) => Capability::unsupported(
                    "debug_traceTransaction",
                    "structLogs",
                    Some("response has no structLogs array".into()),
                ),
                Err(e) if e.is_unavailable() => {
                    Capability::unsupported("debug_traceTransaction", "structLogs", Some(e.detail()))
                }
                Err(e) => Capability::unknown("debug_traceTransaction", "structLogs", Some(e.detail())),
            };
            caps.push(struct_cap);

            // prestateTracer powers the state-diff view; probe it with the same
            // sample transaction so the capability table tells the truth.
            let prestate = client
                .call(
                    "debug_traceTransaction",
                    json!([tx, {"tracer": "prestateTracer", "tracerConfig": {"diffMode": true}}]),
                )
                .await;
            let prestate_cap = match &prestate {
                Ok(v) if v.as_object().is_some_and(|o| !o.is_empty())
                    && v.get("structLogs").is_none()
                    && v.get("calls").is_none() =>
                {
                    Capability::supported("debug_traceTransaction", "prestateTracer", None::<String>)
                }
                Ok(_) => Capability::unsupported(
                    "debug_traceTransaction",
                    "prestateTracer",
                    Some("node did not return a prestate state map".into()),
                ),
                Err(e) if e.is_unavailable() => {
                    Capability::unsupported("debug_traceTransaction", "prestateTracer", Some(e.detail()))
                }
                Err(e) => Capability::unknown("debug_traceTransaction", "prestateTracer", Some(e.detail())),
            };
            caps.push(prestate_cap);
        } else {
            caps.push(Capability::unknown(
                "debug_traceTransaction",
                "callTracer",
                Some("no sample transaction available to probe with".into()),
            ));
            caps.push(Capability::unknown(
                "debug_traceTransaction",
                "structLogs",
                Some("no sample transaction available to probe with".into()),
            ));
            caps.push(Capability::unknown(
                "debug_traceTransaction",
                "prestateTracer",
                Some("no sample transaction available to probe with".into()),
            ));
        }

        caps.push(classify("trace_block", "", client.call("trace_block", json!(["latest"])).await, true));
        caps.push(classify(
            "trace_filter",
            "",
            client.call("trace_filter", json!([{"fromBlock": "0x1", "toBlock": "0x1"}])).await,
            true,
        ));
        caps.push(classify(
            "trace_replayTransaction",
            "",
            client.call(
                "trace_replayTransaction",
                json!([
                    head_block
                        .get("transactions")
                        .and_then(|t| t.as_array())
                        .and_then(|t| t.first())
                        .and_then(|t| t.as_str())
                        .unwrap_or("0x0"),
                    ["trace"]
                ]),
            )
            .await,
            true,
        ));
        caps.push(classify(
            "debug_traceBlockByNumber",
            "",
            client
                .call("debug_traceBlockByNumber", json!([format!("0x{n:x}")]))
                .await,
            true,
        ));

        // Historical state / archive access. A node that cannot serve old state
        // fails with a state-unavailable error; that is a real limitation, not a
        // missing method.
        let historical = client
            .call("eth_getBalance", json!(["0x0000000000000000000000000000000000000000", "0x1"]))
            .await;
        caps.push(match &historical {
            Ok(_) => Capability::supported(
                "eth_getBalance",
                "historical",
                Some("served at block 1; archive state may still be limited".into()),
            ),
            Err(e) if e.is_unavailable() => {
                Capability::unsupported("eth_getBalance", "historical", Some(e.detail()))
            }
            Err(e) => Capability::unknown("eth_getBalance", "historical", Some(e.detail())),
        });
        caps.push(classify(
            "eth_getProof",
            "",
            client
                .call(
                    "eth_getProof",
                    json!(["0x0000000000000000000000000000000000000000", [], "latest"]),
                )
                .await,
            true,
        ));
        caps.push(classify(
            "eth_call",
            "historical",
            client
                .call(
                    "eth_call",
                    json!([{"to": "0x0000000000000000000000000000000000000000", "data": "0x"}, "0x1"]),
                )
                .await,
            true,
        ));
        caps.push(classify(
            "eth_getBlockByNumber",
            "pending",
            client.call("eth_getBlockByNumber", json!(["pending", false])).await,
            true,
        ));
    }

    caps
}

/// Summarise the probe list for the API/UI.
pub fn summarise(caps: &[Capability]) -> Value {
    json!({
        "supported": caps.iter().filter(|c| c.status == "supported").count(),
        "unsupported": caps.iter().filter(|c| c.status == "unsupported").count(),
        "unknown": caps.iter().filter(|c| c.status == "unknown").count(),
    })
}
