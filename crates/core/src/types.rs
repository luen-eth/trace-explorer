use alloy_primitives::{Address, B256, U256};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;

use crate::util::*;

/// A block exactly as returned by `eth_getBlockBy*`.
#[derive(Debug, Clone)]
pub struct BlockData {
    pub number: u64,
    pub hash: B256,
    pub parent_hash: B256,
    pub timestamp: u64,
    pub miner: Option<Address>,
    pub gas_limit: U256,
    pub gas_used: U256,
    pub base_fee: Option<U256>,
    pub difficulty: Option<U256>,
    pub total_difficulty: Option<U256>,
    pub size: Option<U256>,
    pub state_root: Option<B256>,
    pub transactions_root: Option<B256>,
    pub receipts_root: Option<B256>,
    pub logs_bloom: Option<Vec<u8>>,
    pub extra_data: Option<Vec<u8>>,
    pub mix_hash: Option<B256>,
    pub block_nonce: Option<Vec<u8>>,
    pub sha3_uncles: Option<B256>,
    pub blob_gas_used: Option<U256>,
    pub excess_blob_gas: Option<U256>,
    pub withdrawals_root: Option<B256>,
    pub tx_hashes: Vec<B256>,
    pub raw: Value,
}

impl BlockData {
    pub fn parse(v: &Value) -> Result<Self> {
        let obj = v.as_object().ok_or_else(|| anyhow!("block payload is not an object"))?;
        let number = obj
            .get("number")
            .and_then(hex_u64)
            .ok_or_else(|| anyhow!("block.number missing or malformed"))?;
        let hash = obj
            .get("hash")
            .and_then(hex_b256)
            .ok_or_else(|| anyhow!("block.hash missing or malformed"))?;
        let parent_hash = obj
            .get("parentHash")
            .and_then(hex_b256)
            .ok_or_else(|| anyhow!("block.parentHash missing or malformed"))?;
        let timestamp = obj
            .get("timestamp")
            .and_then(hex_u64)
            .ok_or_else(|| anyhow!("block.timestamp missing or malformed"))?;
        let tx_hashes = match obj.get("transactions") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|item| match item {
                    Value::String(_) => hex_b256(item),
                    Value::Object(o) => o.get("hash").and_then(hex_b256),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        Ok(Self {
            number,
            hash,
            parent_hash,
            timestamp,
            miner: opt_hex_address(obj.get("miner")),
            gas_limit: u256_or_zero(obj.get("gasLimit")),
            gas_used: u256_or_zero(obj.get("gasUsed")),
            base_fee: obj.get("baseFeePerGas").and_then(hex_u256),
            difficulty: obj.get("difficulty").and_then(hex_u256),
            total_difficulty: obj.get("totalDifficulty").and_then(hex_u256),
            size: obj.get("size").and_then(hex_u256),
            state_root: opt_hex_b256(obj.get("stateRoot")),
            transactions_root: opt_hex_b256(obj.get("transactionsRoot")),
            receipts_root: opt_hex_b256(obj.get("receiptsRoot")),
            logs_bloom: obj.get("logsBloom").and_then(hex_bytes),
            extra_data: obj.get("extraData").and_then(hex_bytes),
            mix_hash: opt_hex_b256(obj.get("mixHash")),
            block_nonce: obj.get("nonce").and_then(hex_bytes),
            sha3_uncles: opt_hex_b256(obj.get("sha3Uncles")),
            blob_gas_used: obj.get("blobGasUsed").and_then(hex_u256),
            excess_blob_gas: obj.get("excessBlobGas").and_then(hex_u256),
            withdrawals_root: opt_hex_b256(obj.get("withdrawalsRoot")),
            tx_hashes,
            raw: v.clone(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct AccessListItem {
    pub address: Address,
    pub storage_keys: Vec<B256>,
}

#[derive(Debug, Clone)]
pub struct TxData {
    pub hash: B256,
    pub block_hash: B256,
    pub block_number: u64,
    pub tx_index: u32,
    pub from: Address,
    pub to: Option<Address>,
    pub value: U256,
    pub nonce: U256,
    pub gas_limit: U256,
    pub gas_price: Option<U256>,
    pub max_fee_per_gas: Option<U256>,
    pub max_priority_fee_per_gas: Option<U256>,
    pub tx_type: Option<u16>,
    pub chain_id: Option<U256>,
    pub input: Vec<u8>,
    pub access_list: Option<Value>,
    pub signature: Option<Value>,
    pub authorization_list: Option<Value>,
    pub blob_versioned_hashes: Option<Value>,
    pub max_fee_per_blob_gas: Option<U256>,
    pub raw: Value,
}

impl TxData {
    pub fn parse(v: &Value) -> Result<Self> {
        let obj = v.as_object().ok_or_else(|| anyhow!("transaction payload is not an object"))?;
        let hash = obj
            .get("hash")
            .and_then(hex_b256)
            .ok_or_else(|| anyhow!("transaction.hash missing or malformed"))?;
        let from = obj
            .get("from")
            .and_then(hex_address)
            .ok_or_else(|| anyhow!("transaction.from missing or malformed"))?;
        let block_hash = obj
            .get("blockHash")
            .and_then(hex_b256)
            .ok_or_else(|| anyhow!("transaction.blockHash missing (pending?)"))?;
        let block_number = obj
            .get("blockNumber")
            .and_then(hex_u64)
            .ok_or_else(|| anyhow!("transaction.blockNumber missing (pending?)"))?;
        let tx_index = obj.get("transactionIndex").and_then(hex_u64).unwrap_or(0) as u32;
        let input = obj.get("input").and_then(hex_bytes).unwrap_or_default();
        let signature = {
            let mut sig = serde_json::Map::new();
            for key in ["v", "r", "s", "yParity"] {
                if let Some(val) = obj.get(key) {
                    sig.insert(key.to_string(), val.clone());
                }
            }
            if sig.is_empty() {
                None
            } else {
                Some(Value::Object(sig))
            }
        };
        Ok(Self {
            hash,
            block_hash,
            block_number,
            tx_index,
            from,
            to: opt_hex_address(obj.get("to")),
            value: u256_or_zero(obj.get("value")),
            nonce: u256_or_zero(obj.get("nonce")),
            gas_limit: u256_or_zero(obj.get("gas")),
            gas_price: obj.get("gasPrice").and_then(hex_u256),
            max_fee_per_gas: obj.get("maxFeePerGas").and_then(hex_u256),
            max_priority_fee_per_gas: obj.get("maxPriorityFeePerGas").and_then(hex_u256),
            tx_type: obj.get("type").and_then(hex_u64).map(|v| v as u16),
            chain_id: obj.get("chainId").and_then(hex_u256),
            input,
            access_list: obj.get("accessList").filter(|v| !v.is_null()).cloned(),
            signature,
            authorization_list: obj
                .get("authorizationList")
                .filter(|v| !v.is_null())
                .cloned(),
            blob_versioned_hashes: obj
                .get("blobVersionedHashes")
                .filter(|v| !v.is_null())
                .cloned(),
            max_fee_per_blob_gas: obj.get("maxFeePerBlobGas").and_then(hex_u256),
            raw: v.clone(),
        })
    }

    pub fn selector(&self) -> Option<[u8; 4]> {
        if self.input.len() < 4 {
            return None;
        }
        Some([self.input[0], self.input[1], self.input[2], self.input[3]])
    }
}

#[derive(Debug, Clone)]
pub struct LogData {
    pub address: Address,
    pub topics: Vec<B256>,
    pub data: Vec<u8>,
    pub log_index: u32,
    pub tx_index: u32,
    pub tx_hash: B256,
    pub block_hash: B256,
    pub block_number: u64,
    pub removed: bool,
    pub raw: Value,
}

impl LogData {
    pub fn parse(v: &Value) -> Result<Self> {
        let obj = v.as_object().ok_or_else(|| anyhow!("log payload is not an object"))?;
        let address = obj
            .get("address")
            .and_then(hex_address)
            .ok_or_else(|| anyhow!("log.address missing or malformed"))?;
        let topics = obj
            .get("topics")
            .and_then(|t| t.as_array())
            .map(|items| items.iter().filter_map(hex_b256).collect())
            .unwrap_or_default();
        Ok(Self {
            address,
            topics,
            data: obj.get("data").and_then(hex_bytes).unwrap_or_default(),
            log_index: obj.get("logIndex").and_then(hex_u64).unwrap_or(0) as u32,
            tx_index: obj.get("transactionIndex").and_then(hex_u64).unwrap_or(0) as u32,
            tx_hash: obj
                .get("transactionHash")
                .and_then(hex_b256)
                .ok_or_else(|| anyhow!("log.transactionHash missing"))?,
            block_hash: obj
                .get("blockHash")
                .and_then(hex_b256)
                .ok_or_else(|| anyhow!("log.blockHash missing"))?,
            block_number: obj.get("blockNumber").and_then(hex_u64).unwrap_or(0),
            removed: obj.get("removed").and_then(|r| r.as_bool()).unwrap_or(false),
            raw: v.clone(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct ReceiptData {
    /// Pre-Byzantium receipts carry a post-state root instead of a status.
    pub root: Option<B256>,
    pub status: Option<u16>,
    pub cumulative_gas_used: Option<U256>,
    pub gas_used: Option<U256>,
    pub effective_gas_price: Option<U256>,
    pub contract_address: Option<Address>,
    pub logs_bloom: Option<Vec<u8>>,
    pub blob_gas_used: Option<U256>,
    pub blob_gas_price: Option<U256>,
    pub blob_versioned_hashes: Option<Value>,
    pub logs: Vec<LogData>,
    pub raw: Value,
}

impl ReceiptData {
    pub fn parse(v: &Value) -> Result<Self> {
        let obj = v.as_object().ok_or_else(|| anyhow!("receipt payload is not an object"))?;
        let logs = match obj.get("logs") {
            Some(Value::Array(items)) => items
                .iter()
                .map(LogData::parse)
                .collect::<Result<Vec<_>>>()?,
            _ => Vec::new(),
        };
        Ok(Self {
            root: opt_hex_b256(obj.get("root")),
            status: obj.get("status").and_then(hex_u64).map(|v| v as u16),
            cumulative_gas_used: obj.get("cumulativeGasUsed").and_then(hex_u256),
            gas_used: obj.get("gasUsed").and_then(hex_u256),
            effective_gas_price: obj.get("effectiveGasPrice").and_then(hex_u256),
            contract_address: opt_hex_address(obj.get("contractAddress")),
            logs_bloom: obj.get("logsBloom").and_then(hex_bytes),
            blob_gas_used: obj.get("blobGasUsed").and_then(hex_u256),
            blob_gas_price: obj.get("blobGasPrice").and_then(hex_u256),
            blob_versioned_hashes: obj
                .get("blobVersionedHashes")
                .filter(|v| !v.is_null())
                .cloned(),
            logs,
            raw: v.clone(),
        })
    }
}

/// `net_version` and `eth_chainId` are different identifiers and are never
/// substituted for one another.
#[derive(Debug, Clone)]
pub struct ChainIdentity {
    pub chain_id: u64,
    pub network_id: String,
    pub genesis_hash: B256,
    pub client_version: String,
    pub head_number: u64,
    pub head_hash: B256,
}

pub fn require_str(v: &Value, key: &str) -> Result<String> {
    match v.get(key).and_then(|v| v.as_str()) {
        Some(s) => Ok(s.to_string()),
        None => bail!("missing string field {key}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_block() -> Value {
        json!({
            "number": "0x1e",
            "hash": "0x8bdb2ea0b86c1052857ef8fae732313888866a1075d45038ab93fe53e0eefd12",
            "parentHash": "0x8875625fa9bbcdedf17639bb8f7559b49771ae22569b064fd6a22b1b04d1dff5",
            "timestamp": "0x6b053a3f",
            "miner": "0x0000000000000000000000000000000000000000",
            "gasLimit": "0x6691b7",
            "gasUsed": "0xb60f7",
            "baseFeePerGas": "0x19e0dd5",
            "difficulty": "0x0",
            "size": "0x3e8",
            "stateRoot": "0x9ef2f5ee74228b4944ac89225d91212cb63da13e2b89092676a1686bee1c798b7",
            "logsBloom": "0x00",
            "extraData": "0x",
            "mixHash": "0x0000000000000000000000000000000000000000000000000000000000000000",
            "nonce": "0x0000000000000000",
            "sha3Uncles": "0x1dcc4de8dec75d7aab85b567b6ccd41ad312451b948a7413f0a142fd40d49347",
            "transactions": ["0xd9fe47337371d757940bdcba24cf4b79c22826c566421b52a5e82a37086718b4"]
        })
    }

    #[test]
    fn parses_block_without_inventing_fields() {
        let b = BlockData::parse(&sample_block()).unwrap();
        assert_eq!(b.number, 30);
        assert_eq!(b.timestamp, 0x6b053a3f);
        assert_eq!(b.tx_hashes.len(), 1);
        assert!(b.blob_gas_used.is_none());
        assert!(b.withdrawals_root.is_none());
    }

    #[test]
    fn rejects_block_without_hash() {
        let mut v = sample_block();
        v.as_object_mut().unwrap().remove("hash");
        assert!(BlockData::parse(&v).is_err());
    }

    #[test]
    fn parses_type_2_transaction() {
        let v = json!({
            "hash": "0xd9fe47337371d757940bdcba24cf4b79c22826c566421b52a5e82a37086718b4",
            "blockHash": "0x8bdb2ea0b86c1052857ef8fae732313888866a1075d45038ab93fe53e0eefd12",
            "blockNumber": "0x1e",
            "transactionIndex": "0x0",
            "from": "0xf023e96f1e0def0ea9cfc1b70562544b58458388",
            "to": null,
            "value": "0x0",
            "nonce": "0xc",
            "gas": "0xb60f7",
            "maxFeePerGas": "0x19e0dd5",
            "maxPriorityFeePerGas": "0x3b9aca00",
            "type": "0x2",
            "chainId": "0x539",
            "input": "0x60806040",
            "accessList": [],
            "v": "0x1",
            "r": "0x2f",
            "s": "0x22"
        });
        let t = TxData::parse(&v).unwrap();
        assert_eq!(t.tx_type, Some(2));
        assert_eq!(t.value, U256::ZERO);
        assert_eq!(t.selector(), Some([0x60, 0x80, 0x60, 0x40]));
        assert!(t.to.is_none());
        assert_eq!(t.chain_id, Some(U256::from(1337)));
        assert!(t.signature.is_some());
    }
}
