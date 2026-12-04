//! A small registry of well-known selectors. Selectors are derived from the
//! canonical signature text with keccak256 instead of being transcribed by hand.

use std::collections::HashMap;
use std::sync::LazyLock;

use alloy_primitives::keccak256;

pub fn selector_of(signature: &str) -> [u8; 4] {
    let h = keccak256(signature.as_bytes());
    [h[0], h[1], h[2], h[3]]
}

pub struct Entry {
    pub name: &'static str,
    pub signature: &'static str,
    pub note: Option<&'static str>,
}

/// What a calldata selector means, when it is one of the signatures this
/// explorer understands. A match here is a hint, not proof of the ABI.
pub static SELECTORS: LazyLock<HashMap<[u8; 4], Entry>> = LazyLock::new(|| {
    let items: &[(&str, &str, Option<&str>)] = &[
        ("transfer", "transfer(address,uint256)", Some("ERC-20 transfer")),
        ("transferFrom", "transferFrom(address,address,uint256)", Some("ERC-20 transferFrom")),
        ("approve", "approve(address,uint256)", Some("ERC-20 approve")),
        (
            "permit",
            "permit(address,address,uint256,uint256,uint8,bytes32,bytes32)",
            Some("ERC-2612 permit (off-chain signature authorising an allowance)"),
        ),
        ("balanceOf", "balanceOf(address)", None),
        ("totalSupply", "totalSupply()", None),
        ("decimals", "decimals()", None),
        ("name", "name()", None),
        ("symbol", "symbol()", None),
        ("safeTransferFrom", "safeTransferFrom(address,address,uint256)", Some("ERC-721")),
        (
            "safeTransferFrom",
            "safeTransferFrom(address,address,uint256,bytes)",
            Some("ERC-721"),
        ),
        ("ownerOf", "ownerOf(uint256)", Some("ERC-721")),
        ("tokenURI", "tokenURI(uint256)", Some("ERC-721 metadata")),
        ("setApprovalForAll", "setApprovalForAll(address,bool)", None),
        ("isApprovedForAll", "isApprovedForAll(address,address)", None),
        ("supportsInterface", "supportsInterface(bytes4)", Some("ERC-165")),
        (
            "safeBatchTransferFrom",
            "safeBatchTransferFrom(address,address,uint256[],uint256[],bytes)",
            Some("ERC-1155"),
        ),
        ("balanceOfBatch", "balanceOfBatch(address[],uint256[])", Some("ERC-1155")),
        ("uri", "uri(uint256)", Some("ERC-1155 metadata")),
        ("deposit", "deposit()", Some("wrapped native deposit")),
        ("withdraw", "withdraw(uint256)", Some("wrapped native withdraw")),
        ("deposit", "deposit(uint256,address)", Some("ERC-4626 deposit")),
        (
            "withdraw",
            "withdraw(uint256,address,address)",
            Some("ERC-4626 withdraw"),
        ),
        ("redeem", "redeem(uint256,address,address)", Some("ERC-4626 redeem")),
        ("mint", "mint(address,uint256)", None),
        ("burn", "burn(uint256)", None),
        ("implementation", "implementation()", Some("proxy implementation getter")),
        ("proxiableUUID", "proxiableUUID()", Some("UUPS proxy marker")),
        ("upgradeTo", "upgradeTo(address)", Some("UUPS upgrade")),
        ("upgradeToAndCall", "upgradeToAndCall(address,bytes)", Some("UUPS upgrade")),
        ("owner", "owner()", None),
        ("transferOwnership", "transferOwnership(address)", None),
        ("swapExactTokensForTokens", "swapExactTokensForTokens(uint256,uint256,address[],address,uint256)", Some("Uniswap V2 swap")),
        ("swapTokensForExactTokens", "swapTokensForExactTokens(uint256,uint256,address[],address,uint256)", Some("Uniswap V2 swap")),
        ("swapExactETHForTokens", "swapExactETHForTokens(uint256,address[],address,uint256)", Some("Uniswap V2 swap")),
        ("swapExactTokensForETH", "swapExactTokensForETH(uint256,uint256,address[],address,uint256)", Some("Uniswap V2 swap")),
        ("addLiquidity", "addLiquidity(address,address,uint256,uint256,uint256,uint256,address,uint256)", Some("Uniswap V2 liquidity")),
        ("exactInputSingle", "exactInputSingle((address,address,uint24,address,uint256,uint256,uint256,uint160))", Some("Uniswap V3 swap")),
        ("exactInput", "exactInput((bytes,address,uint256,uint256,uint256))", Some("Uniswap V3 swap")),
        ("multicall", "multicall(bytes[])", Some("batched calls")),
        ("multicall", "multicall(uint256,bytes[])", Some("batched calls with a deadline")),
        ("execute", "execute(bytes,bytes[])", Some("ERC-4337/ERC-7579 execution")),
        ("execute", "execute(address,uint256,bytes)", None),
        ("aggregate", "aggregate((address,bytes)[])", Some("Multicall2")),
        ("tryAggregate", "tryAggregate(bool,(address,bytes)[])", Some("Multicall2")),
        ("flashLoan", "flashLoan(address,address[],uint256[],uint256[],address,bytes,uint16)", None),
        ("repay", "repay(uint256)", None),
        ("borrow", "borrow(uint256)", None),
        ("liquidate", "liquidate(address,uint256)", None),
        ("enter", "enter(uint256)", None),
        ("leave", "leave(uint256)", None),
        ("stake", "stake(uint256)", None),
        ("unstake", "unstake(uint256)", None),
        ("claim", "claim(address,uint256,bytes32[])", Some("merkle claim")),
        ("withdraw", "withdraw()", Some("wrapped native withdraw")),
        ("wrap", "wrap(uint256)", None),
        ("unwrap", "unwrap(uint256)", None),
        ("mint", "mint(uint256,uint256)", Some("position mint")),
        ("burn", "burn(uint256,uint256)", Some("position burn")),
        ("setApprovalForAll", "setApprovalForAll(address,bool)", None),
        ("permit", "permit(address,address,uint256,uint256,bytes)", Some("EIP-4494 permit")),
        (
            "handleOps",
            "handleOps((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)",
            Some("ERC-4337 EntryPoint bundle"),
        ),
        (
            "handleAggregatedOps",
            "handleAggregatedOps(((address,uint256,bytes,bytes,bytes32,uint256,bytes32,bytes,bytes)[],address)[],address)",
            Some("ERC-4337 aggregated bundle"),
        ),
    ];
    items
        .iter()
        .map(|(name, sig, note)| {
            (
                selector_of(sig),
                Entry { name, signature: sig, note: *note },
            )
        })
        .collect()
});

pub fn describe_selector(sel: [u8; 4]) -> Option<&'static Entry> {
    SELECTORS.get(&sel)
}

pub fn signature_for_selector(sel: [u8; 4]) -> Option<&'static str> {
    SELECTORS.get(&sel).map(|e| e.signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_selectors_are_derived_correctly() {
        // These are the widely published values for the canonical signatures.
        assert_eq!(selector_of("transfer(address,uint256)"), [0xa9, 0x05, 0x9c, 0xbb]);
        assert_eq!(selector_of("approve(address,uint256)"), [0x09, 0x5e, 0xa7, 0xb3]);
        assert_eq!(
            selector_of("transferFrom(address,address,uint256)"),
            [0x23, 0xb8, 0x72, 0xdd]
        );
        assert_eq!(selector_of("balanceOf(address)"), [0x70, 0xa0, 0x82, 0x31]);
        assert_eq!(
            selector_of("permit(address,address,uint256,uint256,uint8,bytes32,bytes32)"),
            [0xd5, 0x05, 0xac, 0xcf]
        );
    }

    #[test]
    fn registry_lookup_reports_the_signature() {
        let e = describe_selector(selector_of("ownerOf(uint256)")).unwrap();
        assert_eq!(e.name, "ownerOf");
        assert_eq!(e.note, Some("ERC-721"));
    }
}
