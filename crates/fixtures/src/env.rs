//! JSON-RPC helpers for the fixture tool. Transactions are sent with
//! `eth_sendTransaction` from the node's own unlocked accounts: the tool never
//! holds or transports a private key or a mnemonic.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use alloy_primitives::{Address, B256, U256};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use crate::abi::hex_decode;

pub struct Node {
    client: reqwest::Client,
    url: String,
    id: AtomicU64,
}

impl Node {
    pub async fn connect_from_env() -> Result<Self> {
        let url = std::env::var("FIXTURE_RPC_URL")
            .or_else(|_| std::env::var("RPC_HTTP_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:7545".to_string());
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        let node = Self { client, url, id: AtomicU64::new(1) };
        node.call("eth_chainId", json!([]))
            .await
            .context("the fixture node must be reachable (check FIXTURE_RPC_URL)")?;
        Ok(node)
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": self.id.fetch_add(1, Ordering::Relaxed),
            "method": method,
            "params": params,
        });
        let resp = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .with_context(|| format!("{method}: transport"))?;
        let text = resp.text().await.with_context(|| format!("{method}: body"))?;
        let v: Value = serde_json::from_str(&text).with_context(|| format!("{method}: json"))?;
        if let Some(err) = v.get("error") {
            bail!("{method}: {err}");
        }
        v.get("result")
            .cloned()
            .ok_or_else(|| anyhow!("{method}: no result"))
    }

    pub async fn chain_id(&self) -> Result<u64> {
        let v = self.call("eth_chainId", json!([])).await?;
        Ok(u64::from_str_radix(
            v.as_str().unwrap_or("0x0").trim_start_matches("0x"),
            16,
        )?)
    }

    pub async fn network_id(&self) -> Result<String> {
        let v = self.call("net_version", json!([])).await?;
        Ok(v.as_str().unwrap_or("unknown").to_string())
    }

    pub async fn block_number(&self) -> Result<u64> {
        let v = self.call("eth_blockNumber", json!([])).await?;
        Ok(u64::from_str_radix(
            v.as_str().unwrap_or("0x0").trim_start_matches("0x"),
            16,
        )?)
    }

    pub async fn accounts(&self) -> Result<Vec<Address>> {
        let v = self.call("eth_accounts", json!([])).await?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str().and_then(explorer_core::util::parse_address))
            .collect())
    }

    pub async fn snapshot(&self) -> Result<String> {
        let v = self.call("evm_snapshot", json!([])).await?;
        Ok(v.as_str().unwrap_or("0x0").to_string())
    }

    pub async fn revert(&self, id: &str) -> Result<Value> {
        self.call("evm_revert", json!([id])).await
    }

    pub async fn mine(&self) -> Result<Value> {
        self.call("evm_mine", json!([])).await
    }

    pub async fn set_automine(&self, on: bool) -> Result<()> {
        // Ganache v7 uses miner_start/miner_stop; other nodes use evm_setAutomine.
        let legacy = if on { "miner_start" } else { "miner_stop" };
        if self.call(legacy, json!([])).await.is_ok() {
            return Ok(());
        }
        self.call("evm_setAutomine", json!([on])).await.map(|_| ())
    }

    pub async fn send(
        &self,
        from: Address,
        to: Option<Address>,
        data: Vec<u8>,
        value: U256,
        gas: Option<u64>,
    ) -> Result<String> {
        let mut tx = serde_json::Map::new();
        tx.insert("from".into(), json!(hex_addr(from)));
        if let Some(to) = to {
            tx.insert("to".into(), json!(hex_addr(to)));
        }
        if !data.is_empty() {
            tx.insert("data".into(), json!(format!("0x{}", explorer_core::util::hex::encode(&data))));
        }
        if value > U256::ZERO {
            tx.insert("value".into(), json!(format!("0x{value:x}")));
        }
        tx.insert("gas".into(), json!(format!("0x{:x}", gas.unwrap_or(3_000_000))));
        let hash = self.call("eth_sendTransaction", json!([Value::Object(tx)])).await?;
        let hash: String = hash
            .as_str()
            .ok_or_else(|| anyhow!("eth_sendTransaction returned {hash:?}"))?
            .to_string();
        self.wait_receipt(&hash).await
    }

    pub async fn wait_receipt(&self, hash: &str) -> Result<String> {
        for _ in 0..300 {
            let v = self.call("eth_getTransactionReceipt", json!([hash])).await?;
            if !v.is_null() {
                return Ok(hash.to_string());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        bail!("receipt for {hash} did not appear")
    }

    pub async fn receipt(&self, hash: &str) -> Result<Value> {
        self.call("eth_getTransactionReceipt", json!([hash])).await
    }

    pub async fn send_expect_revert(
        &self,
        from: Address,
        to: Option<Address>,
        data: Vec<u8>,
        value: U256,
        gas: u64,
    ) -> Result<(String, Value)> {
        let hash = self.send(from, to, data, value, Some(gas)).await?;
        let receipt = self.receipt(&hash).await?;
        Ok((hash, receipt))
    }

    pub async fn deploy(
        &self,
        from: Address,
        code: Vec<u8>,
        value: U256,
        gas: u64,
    ) -> Result<(String, Address)> {
        let hash = self.send(from, None, code, value, Some(gas)).await?;
        let receipt = self.receipt(&hash).await?;
        let created = receipt
            .get("contractAddress")
            .and_then(|a| a.as_str())
            .and_then(explorer_core::util::parse_address)
            .ok_or_else(|| anyhow!("deployment {hash} did not create a contract"))?;
        Ok((hash, created))
    }

    pub async fn deploy_expect_failure(
        &self,
        from: Address,
        code: Vec<u8>,
        value: U256,
        gas: u64,
    ) -> Result<(String, Value)> {
        let (hash, receipt) = self.send_expect_revert(from, None, code, value, gas).await?;
        Ok((hash, receipt))
    }

    pub async fn code(&self, address: Address) -> Result<Option<Vec<u8>>> {
        let v = self
            .call("eth_getCode", json!([hex_addr(address), "latest"]))
            .await?;
        let s = v.as_str().unwrap_or("0x");
        if s == "0x" || s.is_empty() {
            return Ok(None);
        }
        Ok(Some(hex_decode(s.trim_start_matches("0x"))?))
    }

    pub async fn tx_count(&self, address: Address) -> Result<U256> {
        let v = self.call("eth_getTransactionCount", json!([hex_addr(address), "latest"])).await?;
        U256::from_str_radix(v.as_str().unwrap_or("0x0").trim_start_matches("0x"), 16)
            .map_err(|e| anyhow!("{e}"))
    }
}

pub fn hex_addr(a: Address) -> String {
    format!("0x{}", explorer_core::util::hex::encode(a.as_slice()))
}

pub fn status_of(receipt: &Value) -> Option<u64> {
    receipt
        .get("status")
        .and_then(|s| s.as_str())
        .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
}

pub fn hash_of(receipt: &Value) -> Option<B256> {
    receipt
        .get("transactionHash")
        .and_then(|s| s.as_str())
        .and_then(explorer_core::util::parse_b256)
}
