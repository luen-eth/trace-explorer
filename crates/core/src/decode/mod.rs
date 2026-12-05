//! Pure decoding of chain data: standard events, calldata, revert reasons and
//! proxy patterns. Nothing here invents information that is not on chain.

pub mod proxy;
pub mod revert;
pub mod routers;
pub mod signatures;

use std::collections::HashMap;
use std::sync::LazyLock;

use alloy_primitives::{keccak256, Address, B256, U256};

use crate::types::LogData;
use crate::util::hex;

pub use proxy::{ProxyKind, ProxyProbe};
pub use revert::{decode_revert, RevertInfo};
pub use signatures::{describe_selector, signature_for_selector};

fn topic(sig: &str) -> B256 {
    keccak256(sig.as_bytes())
}

pub static TOPIC_ERC20_TRANSFER: LazyLock<B256> = LazyLock::new(|| {
    topic("Transfer(address,address,uint256)")
});
pub static TOPIC_ERC721_APPROVAL: LazyLock<B256> = LazyLock::new(|| {
    topic("Approval(address,address,uint256)")
});
pub static TOPIC_APPROVAL_FOR_ALL: LazyLock<B256> = LazyLock::new(|| {
    topic("ApprovalForAll(address,address,bool)")
});
pub static TOPIC_TRANSFER_SINGLE: LazyLock<B256> = LazyLock::new(|| {
    topic("TransferSingle(address,address,address,uint256,uint256)")
});
pub static TOPIC_TRANSFER_BATCH: LazyLock<B256> = LazyLock::new(|| {
    topic("TransferBatch(address,address,address,uint256[],uint256[])")
});
pub static TOPIC_URI: LazyLock<B256> = LazyLock::new(|| {
    topic("URI(string,uint256)")
});
pub static TOPIC_CONSECUTIVE_TRANSFER: LazyLock<B256> = LazyLock::new(|| {
    topic("ConsecutiveTransfer(uint256,uint256,address,address)")
});
pub static TOPIC_VAULT_DEPOSIT: LazyLock<B256> = LazyLock::new(|| {
    topic("Deposit(address,address,uint256,uint256)")
});
pub static TOPIC_VAULT_WITHDRAW: LazyLock<B256> = LazyLock::new(|| {
    topic("Withdraw(address,address,address,uint256,uint256)")
});
pub static TOPIC_WRAPPED_DEPOSIT: LazyLock<B256> = LazyLock::new(|| {
    topic("Deposit(address,uint256)")
});
pub static TOPIC_WRAPPED_WITHDRAWAL: LazyLock<B256> = LazyLock::new(|| {
    topic("Withdrawal(address,uint256)")
});
pub static TOPIC_USER_OPERATION: LazyLock<B256> = LazyLock::new(|| {
    topic("UserOperationEvent(bytes32,address,address,uint256,bool,uint256,uint256)")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    Erc20,
    Erc721,
    Erc1155,
    Erc1155Batch,
    Erc4626,
    WrappedNative,
    Erc4337,
    Unknown,
}

impl Standard {
    pub fn as_str(self) -> &'static str {
        match self {
            Standard::Erc20 => "erc20",
            Standard::Erc721 => "erc721",
            Standard::Erc1155 => "erc1155",
            Standard::Erc1155Batch => "erc1155",
            Standard::Erc4626 => "erc4626",
            Standard::WrappedNative => "wrapped_native",
            Standard::Erc4337 => "erc4337",
            Standard::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferKind {
    Transfer,
    Mint,
    Burn,
    VaultDeposit,
    VaultWithdraw,
    WrappedDeposit,
    WrappedWithdraw,
}

impl TransferKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TransferKind::Transfer => "transfer",
            TransferKind::Mint => "mint",
            TransferKind::Burn => "burn",
            TransferKind::VaultDeposit => "vault_deposit",
            TransferKind::VaultWithdraw => "vault_withdraw",
            TransferKind::WrappedDeposit => "wrap",
            TransferKind::WrappedWithdraw => "unwrap",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Transfer {
    pub standard: Standard,
    pub kind: TransferKind,
    pub token: Address,
    pub from: Option<Address>,
    pub to: Option<Address>,
    pub amount: U256,
    pub token_id: Option<U256>,
    pub operator: Option<Address>,
    pub batch_index: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalKind {
    Approval,
    ApprovalForAll,
    Permit,
}

impl ApprovalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalKind::Approval => "approval",
            ApprovalKind::ApprovalForAll => "approvalForAll",
            ApprovalKind::Permit => "permit",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Approval {
    pub standard: Standard,
    pub kind: ApprovalKind,
    pub token: Address,
    pub owner: Option<Address>,
    pub spender: Option<Address>,
    pub operator: Option<Address>,
    pub amount: Option<U256>,
    pub approved: Option<bool>,
    pub token_id: Option<U256>,
    pub deadline: Option<U256>,
}

#[derive(Debug, Clone)]
pub struct UserOpEvent {
    pub entry_point: Address,
    pub user_op_hash: B256,
    pub sender: Option<Address>,
    pub paymaster: Option<Address>,
    pub nonce: U256,
    pub success: bool,
    pub actual_gas_cost: U256,
    pub actual_gas_used: U256,
}

#[derive(Debug, Clone)]
pub struct DecodedLog {
    pub summary: String,
    pub standard: Option<Standard>,
    pub transfers: Vec<Transfer>,
    pub approvals: Vec<Approval>,
    pub user_ops: Vec<UserOpEvent>,
    /// Present when a range event (ERC-2309) was seen; ranges are stored as
    /// ranges so a mint of 1e9 tokens never becomes 1e9 rows.
    pub consecutive_range: Option<(U256, U256)>,
}

/// What the indexer already knows about a token contract. It is used to break
/// real ambiguities (ERC-20 and ERC-721 share the Transfer topic) and is never
/// used to guess a standard that cannot be established.
#[derive(Debug, Clone, Default)]
pub struct TokenHints {
    pub standards: HashMap<Address, Vec<Standard>>,
    pub entry_points: HashMap<Address, String>,
    pub wrapped_native: HashMap<Address, Address>,
}

impl TokenHints {
    pub fn standard_of(&self, address: &Address) -> Option<Standard> {
        self.standards.get(address).and_then(|v| {
            v.iter()
                .copied()
                .find(|s| !matches!(s, Standard::Unknown))
                .or_else(|| v.first().copied())
        })
    }

    pub fn is_entry_point(&self, address: &Address) -> bool {
        self.entry_points.contains_key(address)
    }
}

fn word(data: &[u8], index: usize) -> Option<U256> {
    let start = index * 32;
    let end = start + 32;
    if data.len() < end {
        return None;
    }
    Some(U256::from_be_slice(&data[start..end]))
}

fn addr_from_topic(t: &B256) -> Address {
    Address::from_slice(&t.0[12..])
}

pub fn is_zero_addr(a: &Address) -> bool {
    a.0.iter().all(|b| *b == 0)
}

/// Decode a log into standard events. Ambiguity is resolved from log shape first
/// and from indexed token metadata second; when neither settles it, the log stays
/// a generic event instead of being mislabelled.
pub fn decode_log(log: &LogData, hints: &TokenHints) -> DecodedLog {
    let t0 = log.topics.first().copied();
    let mut out = DecodedLog {
        summary: String::new(),
        standard: None,
        transfers: Vec::new(),
        approvals: Vec::new(),
        user_ops: Vec::new(),
        consecutive_range: None,
    };

    let Some(t0) = t0 else {
        out.summary = "Log without topics".to_string();
        return out;
    };

    if t0 == *TOPIC_ERC20_TRANSFER || t0 == *TOPIC_ERC721_APPROVAL {
        let known = hints.standard_of(&log.address);
        // Shape discriminator:
        //   3 topics + 32 bytes data -> ERC-20 amount
        //   4 topics + empty data   -> ERC-721 token id
        if log.topics.len() == 4 && log.data.is_empty() {
            let from = addr_from_topic(&log.topics[1]);
            let to = addr_from_topic(&log.topics[2]);
            let token_id = U256::from_be_slice(&log.topics[3].0);
            if t0 == *TOPIC_ERC20_TRANSFER {
                let (kind, from, to) = transfer_endpoints(from, to);
                out.standard = Some(Standard::Erc721);
                out.summary = format!(
                    "ERC-721 {} token #{} {} -> {}",
                    kind.as_str(),
                    token_id,
                    short(&from),
                    short(&to)
                );
                out.transfers.push(Transfer {
                    standard: Standard::Erc721,
                    kind,
                    token: log.address,
                    from: (!is_zero_addr(&from)).then_some(from),
                    to: (!is_zero_addr(&to)).then_some(to),
                    amount: U256::from(1u8),
                    token_id: Some(token_id),
                    operator: None,
                    batch_index: 0,
                });
                return out;
            }
            out.standard = Some(Standard::Erc721);
            out.summary = format!(
                "ERC-721 Approval token #{} owner {} spender {}",
                token_id,
                short(&from),
                short(&to)
            );
            out.approvals.push(Approval {
                standard: Standard::Erc721,
                kind: ApprovalKind::Approval,
                token: log.address,
                owner: Some(from),
                spender: Some(to),
                operator: None,
                amount: None,
                approved: None,
                token_id: Some(token_id),
                deadline: None,
            });
            return out;
        }

        if log.topics.len() == 3 && log.data.len() == 32 {
            let from = addr_from_topic(&log.topics[1]);
            let to = addr_from_topic(&log.topics[2]);
            let amount = word(&log.data, 0).unwrap_or(U256::ZERO);
            if t0 == *TOPIC_ERC20_TRANSFER {
                let (kind, from, to) = transfer_endpoints(from, to);
                let standard = match known {
                    Some(Standard::WrappedNative) => Standard::WrappedNative,
                    Some(Standard::Erc4626) => Standard::Erc4626,
                    Some(Standard::Erc1155) => Standard::Unknown,
                    Some(s) => s,
                    None => Standard::Erc20,
                };
                out.standard = Some(standard);
                out.summary = format!(
                    "{} {} {} {} -> {}",
                    standard.as_str().to_uppercase().replace('_', "-"),
                    kind.as_str(),
                    amount,
                    short(&from),
                    short(&to)
                );
                out.transfers.push(Transfer {
                    standard,
                    kind,
                    token: log.address,
                    from: (!is_zero_addr(&from)).then_some(from),
                    to: (!is_zero_addr(&to)).then_some(to),
                    amount,
                    token_id: None,
                    operator: None,
                    batch_index: 0,
                });
            } else {
                out.standard = Some(Standard::Erc20);
                out.summary = format!(
                    "ERC-20 Approval owner {} spender {} amount {}",
                    short(&from),
                    short(&to),
                    amount
                );
                out.approvals.push(Approval {
                    standard: Standard::Erc20,
                    kind: ApprovalKind::Approval,
                    token: log.address,
                    owner: Some(from),
                    spender: Some(to),
                    operator: None,
                    amount: Some(amount),
                    approved: None,
                    token_id: None,
                    deadline: None,
                });
            }
            return out;
        }

        // Shape is neither ERC-20 nor ERC-721 (e.g. a sybil event reusing the
        // topic). Keep it generic rather than guessing.
        out.summary = "Transfer-shaped event with an unexpected shape".to_string();
        return out;
    }

    if t0 == *TOPIC_TRANSFER_SINGLE && log.topics.len() == 4 && log.data.len() >= 64 {
        let operator = addr_from_topic(&log.topics[1]);
        let from = addr_from_topic(&log.topics[2]);
        let to = addr_from_topic(&log.topics[3]);
        let id = word(&log.data, 0).unwrap_or(U256::ZERO);
        let value = word(&log.data, 1).unwrap_or(U256::ZERO);
        let (kind, from, to) = transfer_endpoints(from, to);
        out.standard = Some(Standard::Erc1155);
        out.summary = format!(
            "ERC-1155 {} id {} amount {} {} -> {}",
            kind.as_str(),
            id,
            value,
            short(&from),
            short(&to)
        );
        out.transfers.push(Transfer {
            standard: Standard::Erc1155,
            kind,
            token: log.address,
            from: (!is_zero_addr(&from)).then_some(from),
            to: (!is_zero_addr(&to)).then_some(to),
            amount: value,
            token_id: Some(id),
            operator: Some(operator),
            batch_index: 0,
        });
        return out;
    }

    if t0 == *TOPIC_TRANSFER_BATCH && log.topics.len() == 4 {
        let operator = addr_from_topic(&log.topics[1]);
        let from = addr_from_topic(&log.topics[2]);
        let to = addr_from_topic(&log.topics[3]);
        match abi_decode_uint_array_pair(&log.data) {
            Some((ids, values)) => {
                let (kind, from, to) = transfer_endpoints(from, to);
                out.standard = Some(Standard::Erc1155);
                out.summary = format!(
                    "ERC-1155 batch {} {} items {} -> {}",
                    kind.as_str(),
                    ids.len(),
                    short(&from),
                    short(&to)
                );
                // A token id may repeat inside one batch; batch_index keeps
                // each element distinct and the unique key uses it.
                for (i, (id, amount)) in ids.into_iter().zip(values).enumerate() {
                    out.transfers.push(Transfer {
                        standard: Standard::Erc1155,
                        kind,
                        token: log.address,
                        from: (!is_zero_addr(&from)).then_some(from),
                        to: (!is_zero_addr(&to)).then_some(to),
                        amount,
                        token_id: Some(id),
                        operator: Some(operator),
                        batch_index: i as i32,
                    });
                }
            }
            None => {
                out.summary = "ERC-1155 TransferBatch with undecodable arrays".to_string();
            }
        }
        return out;
    }

    if t0 == *TOPIC_APPROVAL_FOR_ALL && log.topics.len() == 3 {
        let account = addr_from_topic(&log.topics[1]);
        let operator = addr_from_topic(&log.topics[2]);
        let approved = word(&log.data, 0).map(|w| !w.is_zero()).unwrap_or(false);
        let standard = hints.standard_of(&log.address).unwrap_or(Standard::Unknown);
        out.standard = Some(standard);
        out.summary = format!(
            "{} ApprovalForAll owner {} operator {} approved {}",
            standard.as_str().to_uppercase().replace('_', "-"),
            short(&account),
            short(&operator),
            approved
        );
        out.approvals.push(Approval {
            standard,
            kind: ApprovalKind::ApprovalForAll,
            token: log.address,
            owner: Some(account),
            spender: None,
            operator: Some(operator),
            amount: None,
            approved: Some(approved),
            token_id: None,
            deadline: None,
        });
        return out;
    }

    if t0 == *TOPIC_CONSECUTIVE_TRANSFER && log.topics.len() == 4 && log.data.len() >= 32 {
        let from_id = U256::from_be_slice(&log.topics[1].0);
        let to_id = word(&log.data, 0).unwrap_or(from_id);
        let from = addr_from_topic(&log.topics[2]);
        let to = addr_from_topic(&log.topics[3]);
        let (kind, from, to) = transfer_endpoints(from, to);
        out.standard = Some(Standard::Erc721);
        out.consecutive_range = Some((from_id, to_id));
        out.summary = format!(
            "ERC-2309 consecutive {} ids {}..{} {} -> {}",
            kind.as_str(),
            from_id,
            to_id,
            short(&from),
            short(&to)
        );
        // The range is persisted as an ownership range; a single row is also
        // emitted for the first id so list views have a concrete anchor.
        out.transfers.push(Transfer {
            standard: Standard::Erc721,
            kind,
            token: log.address,
            from: (!is_zero_addr(&from)).then_some(from),
            to: (!is_zero_addr(&to)).then_some(to),
            amount: to_id.saturating_sub(from_id).saturating_add(U256::from(1u8)),
            token_id: Some(from_id),
            operator: None,
            batch_index: 0,
        });
        return out;
    }

    if t0 == *TOPIC_VAULT_DEPOSIT && log.topics.len() == 3 && log.data.len() >= 64 {
        let sender = addr_from_topic(&log.topics[1]);
        let owner = addr_from_topic(&log.topics[2]);
        let assets = word(&log.data, 0).unwrap_or(U256::ZERO);
        let shares = word(&log.data, 1).unwrap_or(U256::ZERO);
        out.standard = Some(Standard::Erc4626);
        out.summary = format!(
            "ERC-4626 Deposit {} assets {} shares by {}",
            assets,
            shares,
            short(&owner)
        );
        out.transfers.push(Transfer {
            standard: Standard::Erc4626,
            kind: TransferKind::VaultDeposit,
            token: log.address,
            from: Some(sender),
            to: Some(owner),
            // Shares are the ERC-20 movement, assets are the vault amount.
            amount: shares,
            token_id: None,
            operator: Some(owner),
            batch_index: 0,
        });
        return out;
    }

    if t0 == *TOPIC_VAULT_WITHDRAW && log.topics.len() == 4 && log.data.len() >= 64 {
        let sender = addr_from_topic(&log.topics[1]);
        let receiver = addr_from_topic(&log.topics[2]);
        let owner = addr_from_topic(&log.topics[3]);
        let assets = word(&log.data, 0).unwrap_or(U256::ZERO);
        let shares = word(&log.data, 1).unwrap_or(U256::ZERO);
        out.standard = Some(Standard::Erc4626);
        out.summary = format!(
            "ERC-4626 Withdraw {} assets {} shares owner {} to {}",
            assets,
            shares,
            short(&owner),
            short(&receiver)
        );
        out.transfers.push(Transfer {
            standard: Standard::Erc4626,
            kind: TransferKind::VaultWithdraw,
            token: log.address,
            from: Some(owner),
            to: Some(receiver),
            amount: shares,
            token_id: None,
            operator: Some(sender),
            batch_index: 0,
        });
        return out;
    }

    if t0 == *TOPIC_WRAPPED_DEPOSIT && log.topics.len() == 2 && log.data.len() >= 32 {
        let dst = addr_from_topic(&log.topics[1]);
        let wad = word(&log.data, 0).unwrap_or(U256::ZERO);
        if hints.wrapped_native.contains_key(&log.address) {
            out.standard = Some(Standard::WrappedNative);
            out.summary = format!("Wrapped deposit {} by {}", wad, short(&dst));
            out.transfers.push(Transfer {
                standard: Standard::WrappedNative,
                kind: TransferKind::WrappedDeposit,
                token: log.address,
                from: None,
                to: Some(dst),
                amount: wad,
                token_id: None,
                operator: None,
                batch_index: 0,
            });
            return out;
        }
    }

    if t0 == *TOPIC_WRAPPED_WITHDRAWAL && log.topics.len() == 2 && log.data.len() >= 32 {
        let src = addr_from_topic(&log.topics[1]);
        let wad = word(&log.data, 0).unwrap_or(U256::ZERO);
        if hints.wrapped_native.contains_key(&log.address) {
            out.standard = Some(Standard::WrappedNative);
            out.summary = format!("Wrapped withdrawal {} by {}", wad, short(&src));
            out.transfers.push(Transfer {
                standard: Standard::WrappedNative,
                kind: TransferKind::WrappedWithdraw,
                token: log.address,
                from: Some(src),
                to: None,
                amount: wad,
                token_id: None,
                operator: None,
                batch_index: 0,
            });
            return out;
        }
    }

    if t0 == *TOPIC_USER_OPERATION && log.topics.len() == 4 && log.data.len() >= 128 {
        // Only a registered EntryPoint may produce UserOperations; a lookalike
        // contract emitting the same event is not one.
        if let Some(version) = hints.entry_points.get(&log.address).cloned() {
            let hash = log.topics[1];
            let sender = addr_from_topic(&log.topics[2]);
            let paymaster = addr_from_topic(&log.topics[3]);
            let nonce = word(&log.data, 0).unwrap_or(U256::ZERO);
            let success = word(&log.data, 1).map(|w| !w.is_zero()).unwrap_or(false);
            let cost = word(&log.data, 2).unwrap_or(U256::ZERO);
            let used = word(&log.data, 3).unwrap_or(U256::ZERO);
            out.standard = Some(Standard::Erc4337);
            out.summary = format!(
                "ERC-4337 UserOperation {} success {} (entry point v{})",
                short(&sender),
                success,
                version
            );
            out.user_ops.push(UserOpEvent {
                entry_point: log.address,
                user_op_hash: hash,
                sender: (!is_zero_addr(&sender)).then_some(sender),
                paymaster: (!is_zero_addr(&paymaster)).then_some(paymaster),
                nonce,
                success,
                actual_gas_cost: cost,
                actual_gas_used: used,
            });
            return out;
        }
    }

    out.summary = format!("Event 0x{}", hex::encode(&t0.0[..4]));
    out
}

fn transfer_endpoints(from: Address, to: Address) -> (TransferKind, Address, Address) {
    if is_zero_addr(&from) && is_zero_addr(&to) {
        (TransferKind::Transfer, from, to)
    } else if is_zero_addr(&from) {
        (TransferKind::Mint, from, to)
    } else if is_zero_addr(&to) {
        (TransferKind::Burn, from, to)
    } else {
        (TransferKind::Transfer, from, to)
    }
}

fn short(a: &Address) -> String {
    let s = a.to_checksum(None);
    format!("{}…{}", &s[..8], &s[s.len() - 4..])
}

/// Decode `(uint256[] a, uint256[] b)` as used by TransferBatch. Returns None
/// on any malformed offset or length instead of guessing.
pub fn abi_decode_uint_array_pair(data: &[u8]) -> Option<(Vec<U256>, Vec<U256>)> {
    let off_a = word(data, 0)?.try_into().ok()?;
    let off_b = word(data, 1)?.try_into().ok()?;
    let a = abi_decode_uint_array(data, off_a)?;
    let b = abi_decode_uint_array(data, off_b)?;
    if a.len() != b.len() {
        return None;
    }
    Some((a, b))
}

fn abi_decode_uint_array(data: &[u8], offset: usize) -> Option<Vec<U256>> {
    let len_word = read_word_at(data, offset)?;
    let len: usize = len_word.try_into().ok()?;
    if len > 10_000 {
        return None;
    }
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        out.push(read_word_at(data, offset + 32 * (i + 1))?);
    }
    Some(out)
}

fn read_word_at(data: &[u8], offset: usize) -> Option<U256> {
    let end = offset.checked_add(32)?;
    if data.len() < end {
        return None;
    }
    Some(U256::from_be_slice(&data[offset..end]))
}

/// Decode a single ABI `string` value at `offset` (standalone, not in a tuple).
pub fn abi_decode_string_at(data: &[u8], offset: usize) -> Option<String> {
    let len_word = read_word_at(data, offset)?;
    let len: usize = len_word.try_into().ok()?;
    let start = offset.checked_add(32)?;
    let end = start.checked_add(len)?;
    if data.len() < end || len > 4096 {
        return None;
    }
    String::from_utf8(data[start..end].to_vec()).ok()
}

/// Decode a string return value that may be either `string` or `bytes32`.
pub fn decode_string_or_bytes32(data: &[u8]) -> Option<String> {
    if data.len() == 32 {
        let trimmed: Vec<u8> = data.iter().copied().take_while(|b| *b != 0).collect();
        return String::from_utf8(trimmed).ok();
    }
    if data.len() >= 64 {
        let offset: usize = word(data, 0)?.try_into().ok()?;
        if offset == 32 {
            return abi_decode_string_at(data, offset);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LogData;
    use serde_json::json;

    fn log(address: &str, topics: Vec<B256>, data: Vec<u8>) -> LogData {
        LogData {
            address: crate::util::parse_address(address).unwrap(),
            topics,
            data,
            log_index: 0,
            tx_index: 0,
            tx_hash: B256::ZERO,
            block_hash: B256::ZERO,
            block_number: 1,
            removed: false,
            raw: json!({}),
        }
    }

    fn word_of(v: u64) -> Vec<u8> {
        let mut buf = vec![0u8; 32];
        buf[24..].copy_from_slice(&v.to_be_bytes());
        buf
    }

    #[test]
    fn erc20_transfer_shape() {
        let from = crate::util::parse_address("0x00000000000000000000000000000000000000aa").unwrap();
        let to = crate::util::parse_address("0x00000000000000000000000000000000000000bb").unwrap();
        let topics = vec![
            *TOPIC_ERC20_TRANSFER,
            B256::left_padding_from(from.as_slice()),
            B256::left_padding_from(to.as_slice()),
        ];
        let d = decode_log(&log("0x00000000000000000000000000000000000000cc", topics, word_of(1000)), &TokenHints::default());
        assert_eq!(d.transfers.len(), 1);
        assert_eq!(d.transfers[0].standard, Standard::Erc20);
        assert_eq!(d.transfers[0].amount, U256::from(1000u64));
        assert_eq!(d.transfers[0].kind, TransferKind::Transfer);
    }

    #[test]
    fn erc721_transfer_shape_uses_token_id() {
        let from = crate::util::parse_address("0x00000000000000000000000000000000000000aa").unwrap();
        let to = crate::util::parse_address("0x00000000000000000000000000000000000000bb").unwrap();
        let mut id = [0u8; 32];
        id[31] = 7;
        let topics = vec![
            *TOPIC_ERC20_TRANSFER,
            B256::left_padding_from(from.as_slice()),
            B256::left_padding_from(to.as_slice()),
            B256::from(id),
        ];
        let d = decode_log(&log("0x00000000000000000000000000000000000000cc", topics, vec![]), &TokenHints::default());
        assert_eq!(d.transfers[0].standard, Standard::Erc721);
        assert_eq!(d.transfers[0].token_id, Some(U256::from(7u8)));
        assert_eq!(d.transfers[0].amount, U256::from(1u8));
    }

    #[test]
    fn mint_and_burn_are_not_confused_with_transfer() {
        let zero = crate::util::parse_address("0x0000000000000000000000000000000000000000").unwrap();
        let to = crate::util::parse_address("0x00000000000000000000000000000000000000bb").unwrap();
        let mut topics = vec![
            *TOPIC_ERC20_TRANSFER,
            B256::left_padding_from(zero.as_slice()),
            B256::left_padding_from(to.as_slice()),
        ];
        let d = decode_log(&log("0x00000000000000000000000000000000000000cc", topics.clone(), word_of(5)), &TokenHints::default());
        assert_eq!(d.transfers[0].kind, TransferKind::Mint);
        assert!(d.transfers[0].from.is_none());
        assert_eq!(d.transfers[0].to, Some(to));

        topics[1] = B256::left_padding_from(to.as_slice());
        topics[2] = B256::left_padding_from(zero.as_slice());
        let d = decode_log(&log("0x00000000000000000000000000000000000000cc", topics, word_of(5)), &TokenHints::default());
        assert_eq!(d.transfers[0].kind, TransferKind::Burn);
        assert!(d.transfers[0].to.is_none());
    }

    #[test]
    fn transfer_batch_allows_repeated_ids_and_keeps_batch_index() {
        let a = crate::util::parse_address("0x00000000000000000000000000000000000000aa").unwrap();
        let b = crate::util::parse_address("0x00000000000000000000000000000000000000bb").unwrap();
        let op = crate::util::parse_address("0x00000000000000000000000000000000000000dd").unwrap();
        let topics = vec![
            *TOPIC_TRANSFER_BATCH,
            B256::left_padding_from(op.as_slice()),
            B256::left_padding_from(a.as_slice()),
            B256::left_padding_from(b.as_slice()),
        ];
        // ids = [1,1], values = [10,20]
        let mut data = Vec::new();
        data.extend(word_of(64));
        data.extend(word_of(160));
        data.extend(word_of(2));
        data.extend(word_of(1));
        data.extend(word_of(1));
        data.extend(word_of(2));
        data.extend(word_of(10));
        data.extend(word_of(20));
        let d = decode_log(&log("0x00000000000000000000000000000000000000cc", topics, data), &TokenHints::default());
        assert_eq!(d.transfers.len(), 2);
        assert_eq!(d.transfers[0].batch_index, 0);
        assert_eq!(d.transfers[1].batch_index, 1);
        assert_eq!(d.transfers[0].token_id, d.transfers[1].token_id);
    }

    #[test]
    fn erc20_and_erc721_approval_are_distinguished_by_shape() {
        let owner = crate::util::parse_address("0x00000000000000000000000000000000000000aa").unwrap();
        let spender = crate::util::parse_address("0x00000000000000000000000000000000000000bb").unwrap();
        let base = vec![
            *TOPIC_ERC721_APPROVAL,
            B256::left_padding_from(owner.as_slice()),
            B256::left_padding_from(spender.as_slice()),
        ];
        let erc20 = decode_log(&log("0x00000000000000000000000000000000000000cc", base.clone(), word_of(5)), &TokenHints::default());
        assert_eq!(erc20.approvals[0].standard, Standard::Erc20);
        assert_eq!(erc20.approvals[0].amount, Some(U256::from(5u8)));

        let mut topics = base;
        let mut id = [0u8; 32];
        id[31] = 9;
        topics.push(B256::from(id));
        let erc721 = decode_log(&log("0x00000000000000000000000000000000000000cc", topics, vec![]), &TokenHints::default());
        assert_eq!(erc721.approvals[0].standard, Standard::Erc721);
        assert_eq!(erc721.approvals[0].token_id, Some(U256::from(9u8)));
    }

    #[test]
    fn consecutive_transfer_keeps_range() {
        let from = crate::util::parse_address("0x00000000000000000000000000000000000000aa").unwrap();
        let to = crate::util::parse_address("0x00000000000000000000000000000000000000bb").unwrap();
        let mut from_id = [0u8; 32];
        from_id[31] = 1;
        let topics = vec![
            *TOPIC_CONSECUTIVE_TRANSFER,
            B256::from(from_id),
            B256::left_padding_from(from.as_slice()),
            B256::left_padding_from(to.as_slice()),
        ];
        let d = decode_log(&log("0x00000000000000000000000000000000000000cc", topics, word_of(100)), &TokenHints::default());
        assert_eq!(d.consecutive_range, Some((U256::from(1u8), U256::from(100u64))));
        assert_eq!(d.transfers[0].amount, U256::from(100u64));
    }

    #[test]
    fn user_operation_requires_registered_entry_point() {
        let ep = crate::util::parse_address("0x00000000000000000000000000000000000000ee").unwrap();
        let sender = crate::util::parse_address("0x00000000000000000000000000000000000000aa").unwrap();
        let topics = vec![
            *TOPIC_USER_OPERATION,
            B256::ZERO,
            B256::left_padding_from(sender.as_slice()),
            B256::ZERO,
        ];
        let mut data = Vec::new();
        for v in [1u64, 1, 1000, 900] {
            data.extend(word_of(v));
        }
        let mut hints = TokenHints::default();
        let imposter = decode_log(&log("0x00000000000000000000000000000000000000ff", topics.clone(), data.clone()), &hints);
        assert!(imposter.user_ops.is_empty());

        hints.entry_points.insert(ep, "0.7".into());
        let real = decode_log(&log("0x00000000000000000000000000000000000000ee", topics, data), &hints);
        assert_eq!(real.user_ops.len(), 1);
        assert_eq!(real.user_ops[0].actual_gas_cost, U256::from(1000u64));
    }

    #[test]
    fn string_decoding_handles_bytes32_and_string() {
        let mut b32 = [0u8; 32];
        b32[..3].copy_from_slice(b"USD");
        assert_eq!(decode_string_or_bytes32(&b32), Some("USD".into()));

        let mut s = Vec::new();
        s.extend(word_of(32));
        s.extend(word_of(4));
        let mut body = vec![0u8; 32];
        body[..4].copy_from_slice(b"USDC");
        s.extend(body);
        assert_eq!(decode_string_or_bytes32(&s), Some("USDC".into()));
    }
}
