//! Token detection using real `eth_call` reads. Every value that cannot be
//! read stays unknown: decimals is never defaulted to 18.

use alloy_primitives::{Address, U256};
use serde_json::{json, Value};

use crate::decode::signatures::selector_of;
use crate::decode::{decode_string_or_bytes32, Standard};
use crate::rpc::RpcClient;
use crate::util::u256_to_dec;

#[derive(Debug, Clone)]
pub struct TokenInfo {
    pub standard: Standard,
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub decimals: Option<u32>,
    pub total_supply: Option<U256>,
    pub metadata_state: String,
    pub detection: Value,
    pub decimals_source: Option<String>,
    pub confidence: String,
    pub entry_point_version: Option<String>,
}

fn call_data(selector: [u8; 4]) -> String {
    format!(
        "0x{}",
        crate::util::hex::encode(&selector)
    )
}

fn call_data_addr(selector: [u8; 4], arg: &Address) -> String {
    let mut data = selector.to_vec();
    data.extend_from_slice(&[0u8; 12]);
    data.extend_from_slice(arg.as_slice());
    format!("0x{}", crate::util::hex::encode(&data))
}

fn call_data_u256(selector: [u8; 4], arg: &U256) -> String {
    let mut data = selector.to_vec();
    data.extend_from_slice(&arg.to_be_bytes::<32>());
    format!("0x{}", crate::util::hex::encode(&data))
}

async fn eth_call(
    rpc: &RpcClient,
    to: &Address,
    data: &str,
    block: u64,
) -> Option<Vec<u8>> {
    let res = rpc
        .call(
            "eth_call",
            json!([{"to": format!("0x{}", crate::util::hex::encode(to.as_slice())), "data": data},
                   format!("0x{block:x}")]),
        )
        .await
        .ok()?;
    let s = res.as_str()?;
    let raw = s.strip_prefix("0x").unwrap_or(s);
    if raw.is_empty() {
        return None;
    }
    crate::util::hex::decode(raw).ok()
}

async fn supports_interface(rpc: &RpcClient, to: &Address, id: [u8; 4], block: u64) -> Option<bool> {
    // bytes4 is left-aligned in its 32-byte ABI word; right-aligning it sends
    // a different value and every probe would answer false.
    let mut data = selector_of("supportsInterface(bytes4)").to_vec();
    data.extend_from_slice(&id);
    data.extend_from_slice(&[0u8; 28]);
    let data = format!("0x{}", crate::util::hex::encode(&data));
    let out = eth_call(rpc, to, &data, block).await?;
    if out.len() < 32 {
        return None;
    }
    Some(out[31] == 1)
}

async fn read_string(rpc: &RpcClient, to: &Address, selector: [u8; 4], block: u64) -> Option<String> {
    let out = eth_call(rpc, to, &call_data(selector), block).await?;
    let s = decode_string_or_bytes32(&out)?;
    let s = s.trim_matches('\0').trim().to_string();
    if s.is_empty() || s.len() > 256 || !s.chars().all(|c| !c.is_control()) {
        return None;
    }
    Some(s)
}

async fn read_u8(rpc: &RpcClient, to: &Address, selector: [u8; 4], block: u64) -> Option<U256> {
    let out = eth_call(rpc, to, &call_data(selector), block).await?;
    if out.len() < 32 {
        return None;
    }
    Some(U256::from_be_slice(&out[..32]))
}

/// Detect what a contract actually is, using ERC-165 where it exists and the
/// canonical getters where it does not.
pub async fn detect(rpc: &RpcClient, address: &Address, block: u64, code_len: usize) -> TokenInfo {
    let erc165 = supports_interface(rpc, address, selector_of("supportsInterface(bytes4)"), block)
        .await
        .unwrap_or(false);
    let erc721 = supports_interface(rpc, address, [0x80, 0xac, 0x58, 0xcd], block)
        .await
        .unwrap_or(false);
    let erc721_meta = supports_interface(rpc, address, [0x5b, 0x5e, 0x13, 0x9f], block)
        .await
        .unwrap_or(false);
    let erc1155 = supports_interface(rpc, address, [0xd9, 0xb6, 0x7a, 0x26], block)
        .await
        .unwrap_or(false);
    let erc1155_meta = supports_interface(rpc, address, [0x0e, 0x89, 0x34, 0x1c], block)
        .await
        .unwrap_or(false);

    let mut evidence: Vec<Value> = Vec::new();
    evidence.push(json!(format!("code length {code_len} bytes")));
    evidence.push(json!(format!("supportsInterface(0x01ffc9a7) = {erc165}")));
    evidence.push(json!(format!("supportsInterface(0x80ac58cd) = {erc721}")));
    evidence.push(json!(format!("supportsInterface(0xd9b67a26) = {erc1155}")));

    let name = read_string(rpc, address, selector_of("name()"), block).await;
    let symbol = read_string(rpc, address, selector_of("symbol()"), block).await;
    let decimals_raw = read_u8(rpc, address, selector_of("decimals()"), block).await;
    let total_supply = read_u8(rpc, address, selector_of("totalSupply()"), block).await;

    let decimals = decimals_raw
        .and_then(|v| u32::try_from(v).ok())
        .filter(|d| *d <= 77);
    let decimals_source = if decimals.is_some() {
        Some("decimals()".to_string())
    } else {
        None
    };
    if decimals.is_none() {
        evidence.push(json!("decimals() returned no usable value"));
    }

    let standard = if erc1155 {
        Standard::Erc1155
    } else if erc721 {
        Standard::Erc721
    } else if decimals.is_some() || total_supply.is_some() || name.is_some() || symbol.is_some()
    {
        // Shape evidence only: an ERC-20-like contract without ERC-165.
        Standard::Erc20
    } else {
        Standard::Unknown
    };
    evidence.push(json!(format!("standard inferred as {}", standard.as_str())));

    let mut erc165_ids: Vec<&str> = Vec::new();
    if erc165 {
        erc165_ids.push("0x01ffc9a7");
    }
    if erc721 {
        erc165_ids.push("0x80ac58cd");
    }
    if erc721_meta {
        erc165_ids.push("0x5b5e139f");
    }
    if erc1155 {
        erc165_ids.push("0xd9b67a26");
    }
    if erc1155_meta {
        erc165_ids.push("0x0e89341c");
    }

    let mut metadata_state = "ok";
    if name.is_none() && symbol.is_none() && decimals.is_none() {
        metadata_state = "unknown";
    } else if name.is_none() || symbol.is_none() {
        metadata_state = "partial";
    }

    let confidence = match (standard, erc165) {
        (Standard::Unknown, _) => "unknown",
        (_, true) if erc721 || erc1155 => "high",
        (Standard::Erc20, _) if decimals.is_some() && total_supply.is_some() && name.is_some() => {
            "medium"
        }
        _ => "low",
    };

    // ERC-4626 is a vault: it exposes asset(), totalAssets() and decimals().
    let mut final_standard = standard;
    if !erc721 && !erc1155 {
        let asset = eth_call(
            rpc,
            address,
            &call_data(selector_of("asset()")),
            block,
        )
        .await;
        if let Some(out) = asset {
            if out.len() >= 32 {
                evidence.push(json!("asset() responded (ERC-4626 shape)"));
                final_standard = Standard::Erc4626;
            }
        }
    }

    // A wrapped native token is an ERC-20 whose deposit()/withdraw(uint256)
    // shape and totalSupply() both answer. The shape is the evidence.
    let mut final_standard = final_standard;
    if final_standard == Standard::Erc20 && looks_wrapped_native(rpc, address, block).await {
        evidence.push(json!("deposit() answered (wrapped-native shape)"));
        final_standard = Standard::WrappedNative;
    }

    TokenInfo {
        standard: final_standard,
        name,
        symbol,
        decimals,
        total_supply,
        metadata_state: metadata_state.to_string(),
        detection: json!({
            // A list of the interface ids that answered true, not a boolean:
            // the UI can render it directly and an empty list means none.
            "erc165": erc165_ids,
            "erc721": erc721,
            "erc721_metadata": erc721_meta,
            "erc1155": erc1155,
            "erc1155_metadata": erc1155_meta,
            "evidence": evidence,
        }),
        decimals_source,
        confidence: confidence.to_string(),
        entry_point_version: None,
    }
}

/// A wrapped native token exposes `deposit()` and `withdraw(uint256)` and is
/// usually named by convention; the ABI shape is the evidence we use.
pub async fn looks_wrapped_native(rpc: &RpcClient, address: &Address, block: u64) -> bool {
    // deposit() returns nothing, so success is "the call did not revert",
    // not "the call returned data".
    let deposit_ok = rpc
        .call(
            "eth_call",
            json!([{"to": format!("0x{}", crate::util::hex::encode(address.as_slice())),
                    "data": call_data(selector_of("deposit()"))},
                   format!("0x{block:x}")]),
        )
        .await
        .is_ok();
    let total = read_u8(rpc, address, selector_of("totalSupply()"), block).await;
    deposit_ok && total.is_some()
}

/// Read a `balanceOf(address)` value for the given token and holder.
pub async fn balance_of(
    rpc: &RpcClient,
    token: &Address,
    holder: &Address,
    block: u64,
) -> Option<U256> {
    let data = call_data_addr(selector_of("balanceOf(address)"), holder);
    let out = eth_call(rpc, token, &data, block).await?;
    if out.len() < 32 {
        return None;
    }
    Some(U256::from_be_slice(&out[..32]))
}

/// Read `ownerOf(uint256)` for ERC-721.
pub async fn owner_of(
    rpc: &RpcClient,
    token: &Address,
    token_id: &U256,
    block: u64,
) -> Option<Address> {
    let data = call_data_u256(selector_of("ownerOf(uint256)"), token_id);
    let out = eth_call(rpc, token, &data, block).await?;
    if out.len() < 32 || out[12..32].iter().all(|b| *b == 0) {
        return None;
    }
    Some(Address::from_slice(&out[12..32]))
}

/// Read `tokenURI(uint256)` for ERC-721 and `uri(uint256)` for ERC-1155.
pub async fn token_uri(
    rpc: &RpcClient,
    token: &Address,
    token_id: &U256,
    block: u64,
    standard: Standard,
) -> Option<String> {
    let selector = match standard {
        Standard::Erc1155 => selector_of("uri(uint256)"),
        _ => selector_of("tokenURI(uint256)"),
    };
    let data = call_data_u256(selector, token_id);
    let out = eth_call(rpc, token, &data, block).await?;
    let s = decode_string_or_bytes32(&out)?;
    let s = s.trim().to_string();
    if s.is_empty() || s.len() > 2048 {
        return None;
    }
    Some(s)
}

pub fn decimals_json(decimals: Option<u32>) -> Value {
    match decimals {
        Some(d) => json!(d),
        None => Value::Null,
    }
}

pub fn supply_json(supply: Option<U256>) -> Value {
    match supply {
        Some(s) => json!(u256_to_dec(s).to_string()),
        None => Value::Null,
    }
}
