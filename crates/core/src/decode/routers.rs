//! The registry of DEX routers this explorer is willing to name.
//!
//! A transfer is only ever presented as DEX activity when the transaction that
//! carried it targeted one of these addresses. Nothing is inferred from
//! amounts, token pairs or log patterns: on a chain where one of these
//! addresses has no contract, or where a swap happened through some other
//! contract, no DEX label appears at all. The addresses below are the ones the
//! protocols themselves publish for Ethereum mainnet; a router on another
//! chain is only "known" once it is listed here.

use alloy_primitives::Address;
use std::sync::LazyLock;

pub struct KnownRouter {
    pub address: Address,
    pub name: &'static str,
    pub protocol: &'static str,
}

/// Ethereum mainnet routers published by the protocols. Case-checked in tests.
static ROUTERS: LazyLock<Vec<KnownRouter>> = LazyLock::new(|| {
    vec![
        KnownRouter {
            address: parse("7a250d5630B4cF539739dF2C5dAcb4c659F2488D"),
            name: "Uniswap V2: Router 02",
            protocol: "uniswap-v2",
        },
        KnownRouter {
            address: parse("E592427A0AEce92De3Edee1F18E0157C05861564"),
            name: "Uniswap V3: SwapRouter",
            protocol: "uniswap-v3",
        },
        KnownRouter {
            address: parse("68b3465833fb72A70ecDF485E0e4C7bD8665Fc45"),
            name: "Uniswap V3: SwapRouter02",
            protocol: "uniswap-v3",
        },
    ]
});

fn parse(hex_str: &str) -> Address {
    let stripped = hex_str
        .strip_prefix("0x")
        .or_else(|| hex_str.strip_prefix("0X"))
        .unwrap_or(hex_str);
    let bytes = crate::util::hex::decode(stripped).expect("router addresses are valid hex");
    Address::from_slice(&bytes)
}

pub fn all() -> &'static [KnownRouter] {
    &ROUTERS
}

/// The router a transaction target names, if it is one of the known ones.
pub fn by_address(target: &Address) -> Option<&'static KnownRouter> {
    ROUTERS.iter().find(|r| &r.address == target)
}

/// Every known router address as raw bytes, for `= ANY($n::bytea[])` queries.
pub fn address_bytes() -> Vec<Vec<u8>> {
    ROUTERS
        .iter()
        .map(|r| r.address.as_slice().to_vec())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::keccak256;

    #[test]
    fn published_mainnet_addresses_are_pinned() {
        // The values the protocols publish; a typo here would mislabel swaps.
        let v2 = by_address(&parse("0x7a250d5630b4cf539739df2c5dacb4c659f2488d")).unwrap();
        assert_eq!(v2.name, "Uniswap V2: Router 02");
        let v3 = by_address(&parse("0xe592427a0aece92de3edee1f18e0157c05861564")).unwrap();
        assert_eq!(v3.name, "Uniswap V3: SwapRouter");
        let v3_02 = by_address(&parse("0x68b3465833fb72a70ecdf485e0e4c7bd8665fc45")).unwrap();
        assert_eq!(v3_02.name, "Uniswap V3: SwapRouter02");
    }

    #[test]
    fn an_unknown_target_is_never_a_router() {
        // Gating is exact: anything not on the list yields no DEX label.
        let other = Address::from_slice(&keccak256(b"not a router")[0..20]);
        assert!(by_address(&other).is_none());
        assert_eq!(address_bytes().len(), ROUTERS.len());
    }
}
