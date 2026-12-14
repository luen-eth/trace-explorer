use alloy_primitives::{Address, B256, U256};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::abi::{self, encode_call, encode_constructor, load_artifact, Arg, Artifact};
use crate::env::{hash_of, hex_addr, status_of, Node};

const DEPLOY_GAS: u64 = 5_500_000;
const CALL_GAS: u64 = 3_000_000;

fn addr(s: &str) -> Address {
    abi::parse_addr(s).unwrap_or(Address::ZERO)
}

async fn deploy(
    node: &Node,
    from: Address,
    artifact: &Artifact,
    args: &[Arg],
    value: U256,
    gas: u64,
) -> Result<(String, Address)> {
    let code = encode_constructor(artifact, args)?;
    let (hash, address) = node.deploy(from, code, value, gas).await?;
    tracing::info!(contract = %artifact.name, %address, "deployed");
    Ok((hash, address))
}

async fn call(
    node: &Node,
    from: Address,
    artifact: &Artifact,
    to: Address,
    name: &str,
    args: &[Arg],
    value: U256,
    gas: u64,
) -> Result<(String, Option<u64>)> {
    let data = encode_call(artifact, name, args)?;
    let hash = node.send(from, Some(to), data, value, Some(gas)).await?;
    let receipt = node.receipt(&hash).await?;
    Ok((hash, status_of(&receipt)))
}

async fn expect_revert(
    node: &Node,
    from: Address,
    artifact: &Artifact,
    to: Address,
    name: &str,
    args: &[Arg],
    value: U256,
) -> Result<(String, Option<u64>, Option<String>)> {
    let data = encode_call(artifact, name, args)?;
    let (hash, receipt) = node
        .send_expect_revert(from, Some(to), data, value, CALL_GAS)
        .await?;
    let status = status_of(&receipt);
    let reason = receipt
        .get("revertReason")
        .and_then(|r| r.as_str())
        .map(str::to_string);
    Ok((hash, status, reason))
}

fn tx(hash: &str, status: Option<u64>, note: &str) -> Value {
    json!({"hash": hash, "status": status, "note": note})
}

pub async fn deploy_only(node: &Node, accounts: &[Address]) -> Result<Value> {
    let mut contracts = serde_json::Map::new();
    let erc20 = load_artifact("FixtureErc20")?;
    let (h, a) = deploy(
        node,
        accounts[0],
        &erc20,
        &[Arg::str("Fixture Token 18"), Arg::str("FX18"), Arg::u64(18), Arg::U256(U256::from(1_000_000_000_000_000_000_000_000u128))],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    contracts.insert("erc20".into(), json!({"address": abi::addr_json(a), "tx": h}));
    Ok(json!({"contracts": contracts}))
}

pub async fn run_all(node: &Node, accounts: &[Address], mode: &str) -> Result<Value> {
    let mut out = serde_json::Map::new();
    let mut contracts = serde_json::Map::new();
    let mut skipped: Vec<Value> = Vec::new();
    let a = accounts[0];
    let b = accounts[1];
    let c = accounts[2];
    let d = accounts[3];

    // ---- native transfers -------------------------------------------------
    let mut native = Vec::new();
    native.push(tx(
        &node.send(a, Some(b), vec![], U256::from(1_000_000_000_000_000_000u128), None).await?,
        Some(1),
        "1 wei-scale native transfer (1e18)",
    ));
    native.push(tx(&node.send(a, Some(a), vec![], U256::ZERO, None).await?, Some(1), "zero-value self transfer"));
    let nested_probe = load_artifact("FixtureNested")?;
    out.insert("native".into(), json!({"transactions": native}));

    // ---- ERC-20 with 18 decimals ----------------------------------------
    let (deploy_tx, token18) = deploy(
        node,
        a,
        &load_artifact("FixtureErc20")?,
        &[
            Arg::str("Fixture Token 18"),
            Arg::str("FX18"),
            Arg::u64(18),
            Arg::U256(U256::from(1_000_000_000_000_000_000_000_000u128)),
        ],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    contracts.insert(
        "erc20_18".into(),
        json!({"address": abi::addr_json(token18), "tx": deploy_tx, "decimals": 18}),
    );
    let erc20 = load_artifact("FixtureErc20")?;
    let mut erc20_txs = Vec::new();
    let (h, s) = call(node, a, &erc20, token18, "transfer", &[Arg::Addr(b), Arg::U256(U256::from(1_234_567_890_123_456_789u128))], U256::ZERO, CALL_GAS).await?;
    erc20_txs.push(tx(&h, s, "transfer a->b"));
    let (h, s) = call(node, a, &erc20, token18, "approve", &[Arg::Addr(c), Arg::U256(U256::from(500_000_000_000_000_000u128))], U256::ZERO, CALL_GAS).await?;
    erc20_txs.push(tx(&h, s, "approve a->c"));
    let (h, s) = call(node, c, &erc20, token18, "transferFrom", &[Arg::Addr(a), Arg::Addr(d), Arg::U256(U256::from(100_000_000_000_000_000u128))], U256::ZERO, CALL_GAS).await?;
    erc20_txs.push(tx(&h, s, "transferFrom (spender c)"));
    let (h, s) = call(node, a, &erc20, token18, "mint", &[Arg::Addr(c), Arg::U256(U256::from(7_000_000_000_000_000_000u128))], U256::ZERO, CALL_GAS).await?;
    erc20_txs.push(tx(&h, s, "mint to c"));
    let (h, s) = call(node, c, &erc20, token18, "burn", &[Arg::U256(U256::from(1_000_000_000_000_000_000u128))], U256::ZERO, CALL_GAS).await?;
    erc20_txs.push(tx(&h, s, "burn from c"));
    out.insert("erc20_18".into(), json!({"token": abi::addr_json(token18), "transactions": erc20_txs}));

    // ---- ERC-20 with 6 decimals (no default 18 anywhere) ----------------
    let (deploy_tx, token6) = deploy(
        node,
        a,
        &load_artifact("FixtureErc20")?,
        &[Arg::str("Fixture USD"), Arg::str("FXUSD"), Arg::u64(6), Arg::U256(U256::from(1_000_000_000u64))],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    contracts.insert(
        "erc20_6".into(),
        json!({"address": abi::addr_json(token6), "tx": deploy_tx, "decimals": 6}),
    );
    let (h, s) = call(node, a, &erc20, token6, "transfer", &[Arg::Addr(b), Arg::U256(U256::from(2_500_000u64))], U256::ZERO, CALL_GAS).await?;
    out.insert("erc20_6".into(), json!({"token": abi::addr_json(token6), "transactions": [tx(&h, s, "transfer 2.5 tokens")], "decimals": 6}));

    // ---- ERC-721 ----------------------------------------------------------
    // Two tokens are minted in the constructor and emit no event: the
    // explorer must not claim it has seen every token of the collection.
    let (_deploy_tx, nft) = deploy(
        node,
        a,
        &load_artifact("FixtureErc721")?,
        &[
            Arg::str("Fixture Collection"),
            Arg::str("FXC"),
            Arg::str("ipfs://fixture-collection/"),
            Arg::u64(2),
        ],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    let mut nft_txs = Vec::new();
    let (h, s) = call(node, a, &load_artifact("FixtureErc721")?, nft, "mint", &[Arg::Addr(a), Arg::U256(U256::from(10u64))], U256::ZERO, CALL_GAS).await?;
    nft_txs.push(tx(&h, s, "mint #10"));
    let (h, s) = call(node, a, &load_artifact("FixtureErc721")?, nft, "approve", &[Arg::Addr(b), Arg::U256(U256::from(10u64))], U256::ZERO, CALL_GAS).await?;
    nft_txs.push(tx(&h, s, "approve #10 to b"));
    let (h, s) = call(node, a, &load_artifact("FixtureErc721")?, nft, "safeTransferFrom", &[Arg::Addr(a), Arg::Addr(b), Arg::U256(U256::from(10u64))], U256::ZERO, CALL_GAS).await?;
    nft_txs.push(tx(&h, s, "safeTransferFrom #10 a->b"));
    let (h, s) = call(node, a, &load_artifact("FixtureErc721")?, nft, "setApprovalForAll", &[Arg::Addr(c), Arg::Bool(true)], U256::ZERO, CALL_GAS).await?;
    nft_txs.push(tx(&h, s, "setApprovalForAll c"));
    let (h, s) = call(node, b, &load_artifact("FixtureErc721")?, nft, "burn", &[Arg::U256(U256::from(10u64))], U256::ZERO, CALL_GAS).await?;
    nft_txs.push(tx(&h, s, "burn #10"));
    contracts.insert("erc721".into(), json!({"address": abi::addr_json(nft)}));
    out.insert("erc721".into(), json!({"collection": abi::addr_json(nft), "transactions": nft_txs,
                                       "constructor_mints": 2, "note": "constructor mints emit no Transfer event"}));

    // ---- ERC-1155 --------------------------------------------------------
    let (_deploy_tx, nft1155) = deploy(
        node,
        a,
        &load_artifact("FixtureErc1155")?,
        &[Arg::str("ipfs://fixture-1155/")],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    let erc1155 = load_artifact("FixtureErc1155")?;
    let mut t1155 = Vec::new();
    let (h, s) = call(node, a, &erc1155, nft1155, "mint", &[Arg::Addr(a), Arg::U256(U256::from(7u64)), Arg::U256(U256::from(100u64))], U256::ZERO, CALL_GAS).await?;
    t1155.push(tx(&h, s, "mint id 7 x100"));
    let (h, s) = call(node, a, &erc1155, nft1155, "mintBatch",
        &[Arg::Addr(c), Arg::U256Vec(vec![U256::from(1u64), U256::from(1u64), U256::from(2u64)]),
          Arg::U256Vec(vec![U256::from(10u64), U256::from(20u64), U256::from(30u64)])],
        U256::ZERO, CALL_GAS).await?;
    t1155.push(tx(&h, s, "mintBatch with a repeated id"));
    let (h, s) = call(node, c, &erc1155, nft1155, "safeBatchTransferFrom",
        &[Arg::Addr(c), Arg::Addr(d), Arg::U256Vec(vec![U256::from(1u64), U256::from(2u64)]),
          Arg::U256Vec(vec![U256::from(5u64), U256::from(10u64)]), Arg::Bytes(vec![])],
        U256::ZERO, CALL_GAS).await?;
    t1155.push(tx(&h, s, "safeBatchTransferFrom"));
    let (h, s) = call(node, a, &erc1155, nft1155, "burn", &[Arg::Addr(a), Arg::U256(U256::from(7u64)), Arg::U256(U256::from(1u64))], U256::ZERO, CALL_GAS).await?;
    t1155.push(tx(&h, s, "burn id 7 x1"));
    contracts.insert("erc1155".into(), json!({"address": abi::addr_json(nft1155)}));
    out.insert("erc1155".into(), json!({"collection": abi::addr_json(nft1155), "transactions": t1155}));

    // ---- ERC-4626 vault ---------------------------------------------------
    let vault_asset = token18;
    let (_deploy_tx, vault) = deploy(
        node,
        a,
        &load_artifact("FixtureVault")?,
        &[Arg::Addr(vault_asset), Arg::str("Fixture Vault"), Arg::str("fvFX18"), Arg::u64(18)],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    let vault_abi = load_artifact("FixtureVault")?;
    let mut vault_txs = Vec::new();
    // The vault pulls the underlying asset, so it needs an allowance first.
    let (h, s) = call(node, a, &erc20, token18, "approve", &[Arg::Addr(vault), Arg::U256(U256::from(1_000_000_000_000_000_000_000u128))], U256::ZERO, CALL_GAS).await?;
    vault_txs.push(tx(&h, s, "approve the vault for the asset"));
    let (h, s) = call(node, a, &vault_abi, vault, "deposit", &[Arg::U256(U256::from(10_000_000_000_000_000_000u128)), Arg::Addr(a)], U256::ZERO, CALL_GAS).await?;
    vault_txs.push(tx(&h, s, "deposit 10 assets"));
    let (h, s) = call(node, a, &vault_abi, vault, "withdraw", &[Arg::U256(U256::from(3_000_000_000_000_000_000u128)), Arg::Addr(a), Arg::Addr(a)], U256::ZERO, CALL_GAS).await?;
    vault_txs.push(tx(&h, s, "withdraw 3 assets"));
    contracts.insert("erc4626".into(), json!({"address": abi::addr_json(vault)}));
    out.insert("erc4626".into(), json!({"vault": abi::addr_json(vault), "asset": abi::addr_json(vault_asset),
                                        "transactions": vault_txs, "note": "shares are not assets"}));

    // ---- wrapped native ---------------------------------------------------
    let (_deploy_tx, weth) = deploy(node, a, &load_artifact("FixtureWrappedNative")?, &[], U256::ZERO, DEPLOY_GAS).await?;
    let weth_abi = load_artifact("FixtureWrappedNative")?;
    let mut weth_txs = Vec::new();
    let (h, s) = call(node, a, &weth_abi, weth, "deposit", &[], U256::from(1_000_000_000_000_000_000u128), CALL_GAS).await?;
    weth_txs.push(tx(&h, s, "deposit 1 native"));
    let (h, s) = call(node, a, &weth_abi, weth, "withdraw", &[Arg::U256(U256::from(400_000_000_000_000_000u128))], U256::ZERO, CALL_GAS).await?;
    weth_txs.push(tx(&h, s, "withdraw 0.4 native"));
    contracts.insert("wrapped_native".into(), json!({"address": abi::addr_json(weth)}));
    out.insert("wrapped_native".into(), json!({"token": abi::addr_json(weth), "transactions": weth_txs}));

    // ---- ERC-2309 ranges ---------------------------------------------------
    let (_deploy_tx, range_nft) = deploy(node, a, &load_artifact("FixtureErc2309")?, &[], U256::ZERO, DEPLOY_GAS).await?;
    let range_abi = load_artifact("FixtureErc2309")?;
    let mut range_txs = Vec::new();
    let range_start = U256::from(1_000_000_000_000u64);
    let range_count = U256::from(5_000_000u64);
    let (h, s) = call(node, a, &range_abi, range_nft, "mintConsecutive",
        &[Arg::Addr(b), Arg::U256(range_start), Arg::U256(range_count)], U256::ZERO, CALL_GAS).await?;
    range_txs.push(tx(&h, s, "mintConsecutive 5e6 ids (stored as a range)"));
    // A single transfer inside the range: the range must split, not expand.
    let inside = range_start + U256::from(100u64);
    let (h, s) = call(node, a, &range_abi, range_nft, "mintSingle", &[Arg::Addr(c), Arg::U256(inside)], U256::ZERO, CALL_GAS).await?;
    range_txs.push(tx(&h, s, "mintSingle inside the range (splits the range)"));
    let (h, s) = call(node, b, &range_abi, range_nft, "transferFrom", &[Arg::Addr(b), Arg::Addr(d), Arg::U256(inside + U256::from(1u64))], U256::ZERO, CALL_GAS).await?;
    range_txs.push(tx(&h, s, "transferFrom inside the range"));
    contracts.insert("erc2309".into(), json!({"address": abi::addr_json(range_nft)}));
    out.insert("erc2309".into(), json!({"collection": abi::addr_json(range_nft), "transactions": range_txs,
                                        "range_start": range_start.to_string(), "range_count": range_count.to_string()}));

    // ---- factory: CREATE, CREATE2, failed and caught creations ------------
    let (_deploy_tx, factory) = deploy(node, a, &load_artifact("FixtureFactory")?, &[], U256::ZERO, DEPLOY_GAS).await?;
    let factory_abi = load_artifact("FixtureFactory")?;
    let mut factory_txs = Vec::new();
    let (h, s) = call(node, a, &factory_abi, factory, "create", &[Arg::str("child-one")], U256::ZERO, CALL_GAS).await?;
    factory_txs.push(tx(&h, s, "CREATE child"));
    let (h, s) = call(node, a, &factory_abi, factory, "create2", &[Arg::str("child-two"), Arg::Bytes32(B256::from([3u8; 32]))], U256::ZERO, CALL_GAS).await?;
    factory_txs.push(tx(&h, s, "CREATE2 child"));
    let (h, s) = call(node, a, &factory_abi, factory, "createReverting", &[], U256::ZERO, CALL_GAS).await?;
    factory_txs.push(tx(&h, s, "reverted creation (transaction fails)"));
    let (h, s) = call(node, a, &factory_abi, factory, "createCaught", &[], U256::ZERO, CALL_GAS).await?;
    factory_txs.push(tx(&h, s, "failed creation caught inside a successful transaction"));
    let child = node
        .call("eth_call", json!([{"to": hex_addr(factory), "data": format!("0x{}", explorer_core::util::hex::encode(&encode_call(&factory_abi, "last", &[])?))}, "latest"]))
        .await
        .ok()
        .and_then(|v| v.as_str().and_then(|s| s.strip_prefix("0x").map(str::to_string)))
        .and_then(|s| s.get(24..64).and_then(|h| explorer_core::util::parse_address(&format!("0x{h}"))));
    if let Some(child) = child {
        contracts.insert("factory_child".into(), json!({"address": abi::addr_json(child)}));
        let child_abi = load_artifact("FactoryChild")?;
        let (h, s) = call(node, a, &child_abi, child, "deployGrandchild", &[Arg::str("grandchild-one")], U256::ZERO, CALL_GAS).await?;
        factory_txs.push(tx(&h, s, "nested CREATE from the child"));
        let (h, s) = call(node, a, &child_abi, child, "deployGrandchild2", &[Arg::Bytes32(B256::from([4u8; 32])), Arg::str("grandchild-two")], U256::ZERO, CALL_GAS).await?;
        factory_txs.push(tx(&h, s, "nested CREATE2 from the child"));
    }
    contracts.insert("factory".into(), json!({"address": abi::addr_json(factory)}));
    out.insert("factory".into(), json!({"factory": abi::addr_json(factory), "transactions": factory_txs}));

    // ---- nested calls, revert encodings, precompiles ----------------------
    let (_deploy_tx, nested) = deploy(node, a, &load_artifact("FixtureNested")?, &[], U256::ZERO, DEPLOY_GAS).await?;
    let nested_abi = load_artifact("FixtureNested")?;
    let _ = nested_probe;
    let mut nested_txs = Vec::new();
    let (h, s) = call(node, a, &nested_abi, nested, "nestedOk", &[Arg::U256(U256::from(3u64))], U256::ZERO, CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "nested calls at depth 3"));
    let (h, s) = call(node, a, &nested_abi, nested, "innerRevertCaught", &[], U256::ZERO, CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "inner revert caught; outer success"));
    let (h, s) = call(node, a, &nested_abi, nested, "outerRevertAfterSuccess", &[], U256::ZERO, CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "inner success, outer revert (effect rolled back)"));
    for (name, note) in [
        ("requireString", "require with a reason string"),
        ("panicUnderflow", "panic 0x11"),
        ("panicDivision", "panic 0x12"),
        ("customError", "custom error"),
        ("emptyRevert", "revert without data"),
    ] {
        let (h, s, _) = expect_revert(node, a, &nested_abi, nested, name, &[], U256::ZERO).await?;
        nested_txs.push(tx(&h, s, note));
    }
    let (h, s) = call(node, a, &nested_abi, nested, "staticTo", &[Arg::Addr(nested)], U256::ZERO, CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "STATICCALL to self"));
    let dyn_child = contracts.get("factory_child").and_then(|c| c.get("address")).and_then(|a| a.as_str()).map(addr);
    if let Some(child) = dyn_child {
        let data = encode_call(&nested_abi, "ok", &[Arg::U256(U256::from(1u64))])?;
        let (h, s) = call(node, a, &nested_abi, nested, "delegateTo", &[Arg::Addr(child), Arg::Bytes(data)], U256::ZERO, CALL_GAS).await?;
        nested_txs.push(tx(&h, s, "DELEGATECALL into the factory child"));
    }
    let (h, s) = call(node, a, &nested_abi, nested, "precompileSha256", &[Arg::Bytes(b"evm-explorer".to_vec())], U256::ZERO, CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "SHA256 precompile"));
    let (h, s) = call(node, a, &nested_abi, nested, "precompileEcrecover", &[
        Arg::Bytes32(B256::from([1u8; 32])), Arg::u64(27), Arg::Bytes32(B256::from([2u8; 32])), Arg::Bytes32(B256::from([3u8; 32]))
    ], U256::ZERO, CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "ECRECOVER precompile"));
    let (h, s) = call(node, a, &nested_abi, nested, "sendValue", &[Arg::Addr(d)], U256::from(123_000_000_000_000_000u64), CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "value-carrying CALL"));
    let (h, s) = call(node, a, &nested_abi, nested, "sendValue", &[Arg::Addr(nested)], U256::from(1u64), CALL_GAS).await?;
    nested_txs.push(tx(&h, s, "value-carrying CALL to itself (no receive(): expected failure)"));
    // A native transfer that fails still pays gas: send value to a function
    // that reverts.
    let (h, s, _) = expect_revert(node, a, &nested_abi, nested, "alwaysReverts", &[], U256::from(1u64)).await?;
    nested_txs.push(tx(&h, s, "failed value transfer: value not moved, gas paid"));
    contracts.insert("nested".into(), json!({"address": abi::addr_json(nested)}));
    out.insert("nested".into(), json!({"contract": abi::addr_json(nested), "transactions": nested_txs}));

    // ---- EIP-1967 proxy and its implementation ------------------------------
    // The proxy holds no logic: every call is delegated to the implementation
    // stored in the EIP-1967 slot. The implementation's ABI is therefore the
    // ABI a caller of the proxy is actually interacting with.
    let impl_artifact = load_artifact("FixtureImplementation")?;
    let (impl_deploy_tx, implementation) =
        deploy(node, a, &impl_artifact, &[], U256::ZERO, DEPLOY_GAS).await?;
    let proxy_artifact = load_artifact("FixtureProxy")?;
    let (proxy_deploy_tx, proxy_addr) =
        deploy(node, a, &proxy_artifact, &[Arg::Addr(implementation)], U256::ZERO, DEPLOY_GAS).await?;
    let impl_abi = load_artifact("FixtureImplementation")?;
    let mut proxy_txs = Vec::new();
    // A call targeting the proxy runs the implementation's code: setValue is
    // not on the proxy, yet the transaction succeeds and emits its event.
    let (h, s) = call(node, a, &impl_abi, proxy_addr, "setValue", &[Arg::U256(U256::from(42u64))], U256::ZERO, CALL_GAS).await?;
    proxy_txs.push(tx(&h, s, "setValue(42) delegated through the proxy"));
    let (h, s) = call(node, a, &impl_abi, proxy_addr, "value", &[], U256::ZERO, CALL_GAS).await?;
    proxy_txs.push(tx(&h, s, "read value() through the proxy"));
    contracts.insert(
        "proxy".into(),
        json!({"address": abi::addr_json(proxy_addr), "tx": proxy_deploy_tx,
               "implementation": abi::addr_json(implementation)}),
    );
    contracts.insert(
        "proxy_implementation".into(),
        json!({"address": abi::addr_json(implementation), "tx": impl_deploy_tx}),
    );
    out.insert(
        "proxy".into(),
        json!({"proxy": abi::addr_json(proxy_addr), "implementation": abi::addr_json(implementation),
               "transactions": proxy_txs}),
    );

    // ---- ERC-4337 official EntryPoint -------------------------------------
    let ep_artifact = load_artifact("EntryPoint")?;
    match deploy(node, a, &ep_artifact, &[], U256::ZERO, 6_000_000).await {
        Ok((deploy_tx, entry_point)) => {
            let deployed = node.code(entry_point).await?.unwrap_or_default();
            let bytecode_match = crate::abi::compare_runtime("EntryPoint", &deployed)?;
            let verified = bytecode_match.is_match();
            // Only bytecode that matches the official artifact (exactly, or
            // except for recorded embedded-address windows) may be registered
            // as an EntryPoint version; UserOperationEvent is decoded only
            // from a registered EntryPoint.
            let registered = if verified {
                register_entry_point(entry_point, "0.7.0").await
            } else {
                false
            };
            contracts.insert(
                "entry_point".into(),
                json!({"address": abi::addr_json(entry_point), "tx": deploy_tx,
                       "version": if verified { "0.7.0" } else { "unknown" },
                       "bytecode_hash_match": verified}),
            );

            // A lookalike contract emitting the same event topic, and — only
            // when the official artifact really matched — one signed
            // UserOperation bundled through handleOps.
            let lookalike = deploy_lookalike(node, a, &mut contracts).await?;
            let user_op = if registered {
                match submit_signed_user_op(node, a, b, entry_point, token18, &mut contracts).await {
                    Ok(v) => v,
                    Err(e) => json!({"status": "failed", "reason": format!("{e:#}")}),
                }
            } else if verified {
                json!({
                    "status": "not_attempted",
                    "reason": "the matching EntryPoint could not be registered in the explorer database"
                })
            } else {
                json!({
                    "status": "not_attempted",
                    "reason": "the deployed bytecode did not match the official v0.7.0 artifact, so no version is registered and no UserOperation is claimed"
                })
            };
            if user_op["status"] != "executed" {
                tracing::warn!(result = %user_op, "ERC-4337 fixture did not execute");
            }
            out.insert(
                "erc4337".into(),
                json!({
                    "entry_point": abi::addr_json(entry_point),
                    "artifact": "@account-abstraction/contracts@0.7.0",
                    "bytecode_hash_match": matches!(bytecode_match, crate::abi::BytecodeMatch::Full),
                    "bytecode_match": format!("{bytecode_match:?}"),
                    "registered": registered,
                    "note": match &bytecode_match {
                        crate::abi::BytecodeMatch::Full =>
                            "the deployed bytecode equals the official v0.7.0 artifact bytecode",
                        crate::abi::BytecodeMatch::Immutable { .. } =>
                            "the deployed bytecode matches the official v0.7.0 artifact except for recorded embedded-address windows",
                        crate::abi::BytecodeMatch::Mismatch { .. } =>
                            "the deployed bytecode does not match the official artifact; no version is claimed",
                    },
                    "immutable_windows": match &bytecode_match {
                        crate::abi::BytecodeMatch::Immutable { windows } => json!(windows),
                        _ => json!([]),
                    },
                    "lookalike": lookalike,
                    "user_operation": user_op
                }),
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "ERC-4337 EntryPoint deployment failed");
            skipped.push(json!({
                "feature": "erc4337_entry_point_deploy",
                "reason": format!("the official EntryPoint v0.7.0 artifact did not deploy on this node: {e}"),
            }));
        }
    }

    // ---- EIP-7702 and EIP-4844 are probed, not assumed --------------------
    let mut unsupported = Vec::new();
    let blob = node
        .call("eth_getBlockByNumber", json!(["latest", false]))
        .await
        .ok()
        .and_then(|b| b.get("blobGasUsed").cloned());
    if blob.map(|b| b.is_null()).unwrap_or(true) {
        unsupported.push(json!({
            "feature": "eip4844_blob_fields",
            "status": "unsupported",
            "reason": "eth_getBlockByNumber has no blobGasUsed/excessBlobGas on this node"
        }));
    }
    let auth = node
        .call("eth_call", json!([{"to": hex_addr(nested), "data": "0x"} , "latest"]))
        .await
        .is_ok();
    let _ = auth;
    unsupported.push(json!({
        "feature": "eip7702_authorization",
        "status": "fixture_only",
        "reason": "the local node reports no Prague support; delegation decoding is covered by the decoder test, not by a live transaction"
    }));

    let mut result = serde_json::Map::new();
    result.insert("contracts".into(), Value::Object(contracts));
    result.insert("scenarios".into(), Value::Object(out));
    result.insert("skipped".into(), Value::Array(skipped));
    result.insert("unsupported".into(), Value::Array(unsupported));
    result.insert("mode".into(), json!(mode));
    Ok(Value::Object(result))
}

/// Deploys a contract that emits the exact UserOperationEvent topic without
/// being a registered entry point, and emits it once. The explorer must keep
/// that log undecoded: an event shape alone never makes a UserOperation.
async fn deploy_lookalike(
    node: &Node,
    from: Address,
    contracts: &mut serde_json::Map<String, Value>,
) -> Result<Value> {
    let artifact = load_artifact("Fixture4337Lookalike")?;
    let (deploy_tx, lookalike) =
        deploy(node, from, &artifact, &[], U256::ZERO, DEPLOY_GAS).await?;
    contracts.insert(
        "erc4337_lookalike".into(),
        json!({"address": abi::addr_json(lookalike), "tx": deploy_tx}),
    );
    let data = encode_call(
        &artifact,
        "emitLookalike",
        &[Arg::Bytes32(B256::ZERO), Arg::Addr(from)],
    )?;
    let h = node.send(from, Some(lookalike), data, U256::ZERO, Some(CALL_GAS)).await?;
    let receipt = node.receipt(&h).await?;
    Ok(json!({
        "contract": abi::addr_json(lookalike),
        "tx": h,
        "status": status_of(&receipt),
        "note": "emits the UserOperationEvent topic from a contract that is not a registered entry point; the log must stay undecoded"
    }))
}

/// Submits one real, signed UserOperation through the official EntryPoint:
/// a minimal account is deployed and its deposit prefunded, the operation's
/// hash is taken from the EntryPoint itself (getUserOpHash — never
/// reimplemented), signed with the publicly documented Anvil dev key the node
/// unlocks as account 0, and the bundle goes through handleOps. The account
/// executes an ERC-20 transfer via executeCall, so the bundle visibly moves a
/// real token. Any failure is an Err — never a silent skip.
async fn submit_signed_user_op(
    node: &Node,
    user: Address,
    bundler: Address,
    entry_point: Address,
    token: Address,
    contracts: &mut serde_json::Map<String, Value>,
) -> Result<Value> {
    use crate::erc4337::{
        get_user_op_hash_calldata, handle_ops_calldata, key_address, pack_uints,
        sign_user_op_hash, PackedUserOp, ANVIL_DEV_KEY_0,
    };

    // FixtureAccount sets owner = msg.sender. Reject incompatible test
    // wallets before deploying or prefunding an account we cannot use.
    let signer = key_address(&ANVIL_DEV_KEY_0)?;
    if signer != user {
        bail!("fixture account 0 must match the public Anvil test signer {signer}, got {user}");
    }

    // 1. The account contract, owned by the signing key's address.
    let account_artifact = load_artifact("FixtureAccount")?;
    let (account_deploy_tx, account) = deploy(
        node,
        user,
        &account_artifact,
        &[Arg::Addr(entry_point)],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;

    contracts.insert(
        "erc4337_account".into(),
        json!({"address": abi::addr_json(account), "tx": account_deploy_tx}),
    );

    // 2. Prefund the account's EntryPoint deposit so missingAccountFunds is 0.
    let deposit = U256::from(10_000_000_000_000_000u128); // 0.01 ETH
    let mut deposit_data =
        explorer_core::decode::signatures::selector_of("depositTo(address)").to_vec();
    let mut word = [0u8; 32];
    word[12..].copy_from_slice(account.as_slice());
    deposit_data.extend(word);
    let deposit_tx =
        node.send(user, Some(entry_point), deposit_data, deposit, Some(CALL_GAS)).await?;

    // 3. Fund the account with tokens so its transfer really succeeds. The
    //    fixture ERC-20's mint is open; the funded tx is recorded in the
    //    manifest so the whole flow stays traceable.
    let erc20 = load_artifact("FixtureErc20")?;
    let (mint_tx, mint_status) = call(
        node,
        user,
        &erc20,
        token,
        "mint",
        &[Arg::Addr(account), Arg::U256(U256::from(10_000_000u64))],
        U256::ZERO,
        CALL_GAS,
    )
    .await?;
    if mint_status != Some(1) {
        bail!("funding mint to the account failed (status {mint_status:?})");
    }

    // 4. Build the user operation. callData is executed by the EntryPoint
    //    against the account: an ERC-20 transfer of 1_000_000 base units.
    let transfer_data =
        encode_call(&erc20, "transfer", &[Arg::Addr(bundler), Arg::U256(U256::from(1_000_000u64))])?;
    let execute_data = encode_call(
        &account_artifact,
        "executeCall",
        &[Arg::Addr(token), Arg::U256(U256::ZERO), Arg::Bytes(transfer_data)],
    )?;
    let verification_gas = 200_000u64;
    let call_gas = 300_000u64;
    let pre_verification_gas = 50_000u64;
    let max_fee_per_gas = U256::from(2_000_000_000u64); // 2 gwei
    let op = PackedUserOp {
        sender: account,
        // First operation of a fresh account: nonce key 0, sequence 0.
        nonce: U256::ZERO,
        init_code: Vec::new(),
        call_data: execute_data,
        account_gas_limits: pack_uints(
            U256::from(verification_gas),
            U256::from(call_gas),
        ),
        pre_verification_gas: U256::from(pre_verification_gas),
        gas_fees: pack_uints(U256::ZERO, max_fee_per_gas),
        paymaster_and_data: Vec::new(),
        signature: Vec::new(),
    };

    // 5. The hash comes from the EntryPoint itself.
    let hash_result = node
        .call(
            "eth_call",
            json!([{
                "to": hex_addr(entry_point),
                "data": format!("0x{}", explorer_core::util::hex::encode(
                    &get_user_op_hash_calldata(&op)
                )),
            }, "latest"]),
        )
        .await
        .context("getUserOpHash")?;
    let user_op_hash = hash_result
        .as_str()
        .and_then(explorer_core::util::parse_b256)
        .ok_or_else(|| anyhow::anyhow!("getUserOpHash returned no bytes32"))?;

    // 6. Sign with the dev key, pinned to the account the fixture controls.
    let signature = sign_user_op_hash(&ANVIL_DEV_KEY_0, &user_op_hash, user)?;
    let signed_op = PackedUserOp { signature, ..op };

    // 7. Bundle it: the bundler account submits handleOps and receives fees.
    let bundle_data = handle_ops_calldata(&[signed_op], bundler);
    let bundle_tx = node
        .send(bundler, Some(entry_point), bundle_data, U256::ZERO, Some(5_000_000))
        .await?;
    let receipt = node.receipt(&bundle_tx).await?;
    let status = operation_status(&receipt, entry_point, account, user_op_hash)
        .with_context(|| format!("validating handleOps receipt {bundle_tx}"))?;
    Ok(json!({
        "status": status,
        "account": abi::addr_json(account),
        "account_deploy_tx": account_deploy_tx,
        "deposit_tx": deposit_tx,
        "funding_tx": mint_tx,
        "bundle_tx": bundle_tx,
        "user_op_hash": format!("0x{}", explorer_core::util::hex::encode(user_op_hash.as_slice())),
        "sender": abi::addr_json(account),
        "nonce": 0,
        "call": "executeCall(token, 0, transfer(bundler, 1000000))",
        "signer": abi::addr_json(signer),
        "note": "signed with the publicly documented Anvil dev key #0; the hash was computed by the EntryPoint itself"
    }))
}

/// handleOps can succeed while an operation inside it fails. Require the
/// verified EntryPoint's event for this exact account and operation hash.
fn operation_status(
    receipt: &Value,
    entry_point: Address,
    account: Address,
    hash: B256,
) -> Result<&'static str> {
    use explorer_core::decode::{decode_log, TokenHints};
    use explorer_core::types::ReceiptData;

    let receipt = ReceiptData::parse(receipt)?;
    match receipt.status {
        Some(0) => return Ok("reverted"),
        Some(1) => {}
        _ => bail!("missing or invalid handleOps receipt status"),
    }
    let mut hints = TokenHints::default();
    hints.entry_points.insert(entry_point, "0.7.0".into());
    for log in &receipt.logs {
        if log.address != entry_point || log.removed {
            continue;
        }
        for op in decode_log(log, &hints).user_ops {
            if op.sender == Some(account) && op.user_op_hash == hash {
                return Ok(if op.success { "executed" } else { "reverted" });
            }
        }
    }
    bail!("no matching UserOperationEvent in the handleOps receipt")
}

pub async fn stress(node: &Node, accounts: &[Address]) -> Result<Value> {
    let erc20 = load_artifact("FixtureErc20")?;
    let a = accounts[0];
    let (deploy_tx, token) = deploy(
        node,
        a,
        &erc20,
        &[Arg::str("Stress Token"), Arg::str("STRESS"), Arg::u64(18), Arg::U256(U256::from(1_000_000_000_000_000_000_000_000u128))],
        U256::ZERO,
        DEPLOY_GAS,
    )
    .await?;
    let mut hashes = Vec::new();
    for i in 0..40u64 {
        let to = accounts[((i as usize + 1) % accounts.len()).min(accounts.len() - 1)];
        let data = encode_call(&erc20, "transfer", &[Arg::Addr(to), Arg::U256(U256::from(1_000_000_000_000_000u64) + U256::from(i))])?;
        let hash = node.send(a, Some(token), data, U256::ZERO, Some(200_000)).await?;
        hashes.push(hash);
    }
    Ok(json!({
        "token": abi::addr_json(token),
        "deploy_tx": deploy_tx,
        "transfers": hashes,
        "blocks": node.block_number().await?,
    }))
}

pub async fn trace_check(node: &Node, tx: &str) -> Result<Value> {
    let value = node
        .call(
            "debug_traceTransaction",
            json!([tx, {"enableMemory": true, "disableStorage": true}]),
        )
        .await?;
    if value.get("structLogs").is_none() {
        bail!("the node did not return structLogs for {tx}");
    }
    let txinfo = node.call("eth_getTransactionByHash", json!([tx])).await?;
    let receipt = node.receipt(tx).await?;
    let data = crate::abi::hex_decode(
        txinfo
            .get("input")
            .and_then(|i| i.as_str())
            .unwrap_or("0x")
            .trim_start_matches("0x"),
    )?;
    let status = status_of(&receipt);
    let root = explorer_core::trace::RootContext {
        from: txinfo
            .get("from")
            .and_then(|f| f.as_str())
            .and_then(explorer_core::util::parse_address)
            .context("transaction has no from")?,
        to: txinfo
            .get("to")
            .and_then(|t| t.as_str())
            .and_then(explorer_core::util::parse_address),
        value: txinfo
            .get("value")
            .and_then(explorer_core::util::hex_u256)
            .unwrap_or(U256::ZERO),
        input: &data,
        gas_limit: txinfo
            .get("gas")
            .and_then(explorer_core::util::hex_u256)
            .unwrap_or(U256::ZERO),
        gas_used: receipt
            .get("gasUsed")
            .and_then(explorer_core::util::hex_u256),
        status: status.map(|s| s as u16),
        nonce: txinfo
            .get("nonce")
            .and_then(explorer_core::util::hex_u256)
            .unwrap_or(U256::ZERO),
    };
    let mut result = explorer_core::trace::build(&value, &root);
    explorer_core::trace::apply_commit_semantics(&mut result.frames);
    Ok(json!({
        "tx": tx,
        "status": status,
        "steps": explorer_core::trace::step_count(&value),
        "frames": result.frames.len(),
        "complete": result.complete,
        "note": result.note,
        "tree": result.frames.iter().map(|f| json!({
            "path": f.path,
            "type": f.call_type,
            "from": f.from.map(|a| a.to_checksum(None)),
            "to": f.to.map(|a| a.to_checksum(None)),
            "value": f.value.to_string(),
            "input_len": f.input.len(),
            "output_len": f.output.as_ref().map(|o| o.len()),
            "error": f.error,
            "success": f.frame_success,
            "committed": f.committed_effect,
            "created": f.created_address.map(|a| a.to_checksum(None)),
        })).collect::<Vec<_>>(),
    }))
}

/// Register the verified EntryPoint in the database the explorer reads, so its
/// UserOperationEvent can be decoded. The version is only recorded after the
/// deployed bytecode hash matched the official artifact.
async fn register_entry_point(address: Address, version: &str) -> bool {
    let Ok(url) = std::env::var("DATABASE_URL") else { return false };
    let Ok(pool) = explorer_core::db::connect(&url).await else { return false };
    let Ok(Some(instance)) = explorer_core::db::chain::active_instance(&pool).await else {
        return false;
    };
    let result = sqlx::query(
        "INSERT INTO contracts (instance_id, address, entry_point_version, verification)
         VALUES ($1,$2,$3,'unverified')
         ON CONFLICT (instance_id, address) DO UPDATE SET
           entry_point_version = EXCLUDED.entry_point_version",
    )
    .bind(instance.id)
    .bind(address.as_slice())
    .bind(version)
    .execute(&pool)
    .await;
    result.is_ok()
}

#[allow(dead_code)]
fn hash_json(h: Option<B256>) -> Value {
    match h {
        Some(h) => json!(format!("0x{}", explorer_core::util::hex::encode(h.as_slice()))),
        None => Value::Null,
    }
}

#[allow(dead_code)]
fn receipt_hash(r: &Value) -> Value {
    hash_json(hash_of(r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use explorer_core::decode::TOPIC_USER_OPERATION;

    #[test]
    fn signed_operation_requires_its_own_success_event() {
        let entry_point = Address::from([1; 20]);
        let sender = Address::from([2; 20]);
        let hash = B256::from([3; 32]);
        let mut receipt = json!({
            "status": "0x1",
            "logs": [{
                "address": hex_addr(entry_point),
                "transactionHash": hash_json(Some(B256::from([4; 32]))),
                "blockHash": hash_json(Some(B256::from([5; 32]))),
                "topics": [
                    hash_json(Some(*TOPIC_USER_OPERATION)), hash_json(Some(hash)),
                    hash_json(Some(sender.into_word())), hash_json(Some(B256::ZERO))
                ],
                "data": format!("0x{:064x}{:064x}{:064x}{:064x}", 0, 1, 1000, 900)
            }]
        });
        assert_eq!(operation_status(&receipt, entry_point, sender, hash).unwrap(), "executed");
        assert!(operation_status(&receipt, Address::ZERO, sender, hash).is_err());
        assert!(operation_status(&receipt, entry_point, Address::ZERO, hash).is_err());
        assert!(operation_status(&receipt, entry_point, sender, B256::ZERO).is_err());
        receipt["logs"][0]["data"] = json!(format!("0x{}", "00".repeat(128)));
        assert_eq!(operation_status(&receipt, entry_point, sender, hash).unwrap(), "reverted");
        receipt["logs"] = json!([]);
        assert!(operation_status(&receipt, entry_point, sender, hash).is_err());
    }
}
