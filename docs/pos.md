# Local post-merge (Ethereum 2.0 era) devnet

Set up the private database environment as described in the
[quick start](../README.md#quick-start) before starting a new stack.
Preserve the credentials of any existing database volume.

```bash
docker compose -f docker-compose.pos.yml up --build -d
# frontend http://localhost:3004 · API http://localhost:8084 · RPC http://localhost:8547
```

Anvil (Foundry 1.10.1) runs a **post-merge EVM with the Prague hardfork**,
mines one block per second from genesis, and starts at block 0. The explorer
indexes it from block 0 (`START_BLOCK=0`, `backfill_from: 0`).

## What this devnet gives that Ganache could not

| capability | Ganache 7.7.3 | Anvil 1.10.1 (Prague) |
| --- | --- | --- |
| `debug_traceTransaction` `callTracer` | ignored, answered with structLogs | **supported** (real call tree) |
| `debug_traceTransaction` structLogs | supported | supported |
| `trace_block`, `trace_filter` | missing | **supported** |
| `debug_traceBlockByNumber` | missing | **supported** |
| `eth_getBlockReceipts` | missing | **supported** |
| `txpool_status`, pending transactions | missing | **supported** |
| `eth_feeHistory` | partial | supported |
| blob gas fields in the block | absent | present (`blobGasUsed`) |
| EIP-7702 (Prague) | impossible | **verified**: a real type-4 tx `0xf0364ad7…` on block 18 048 and the sender's `0xef0100…` code |

The explorer's capability probe recorded **26 supported, 0 unsupported, 1
unknown** (`trace_replayTransaction`) on this node, and the trace coverage
reaches the head with 0 pending jobs.

## Result of the run

* 304+ blocks indexed from block 0 (genesis `0x0be0640c…`, parent hash `0x0`).
* Fixtures deployed: 25 contracts (ERC-20 6/18, ERC-721, ERC-1155, ERC-4626,
  wrapped native, ERC-2309, factory, nested, official EntryPoint v0.7.0).
* 7 tokens detected with their own decimals; 25 token transfers.
* Internal calls: the nested fixture transaction shows a reverted root with a
  successful inner call that was **not committed** (`frame_success=true`,
  `committed_effect=false`), rebuilt from structLogs.
* Integration checks (`explorer-itest`, with `ALLOW_CHAIN_MUTATION=1` because
  Anvil supports `evm_snapshot`/`evm_revert`): **9/9 passed**, including the
  reorg rollback with occurrences, exact fees, idempotent re-ingest and
  ERC-2309 ranges.

## EIP-7702 on this devnet

A type-4 transaction was signed by a freshly generated test key, funded from an
Anvil account, and mined; the key was never written to any file.

* Transaction `0xf0364ad7ebd2252cb42f55fffe18e109e0e24c51237a86e102894bfa5e868b59`
  (type 4) carries its authorization list: chain 1337, nonce 1, delegate
  `0xa82fF9aFd8f496c3d6ac40E2a0F282E47488CFc9`.
* The sender `0xf79c7d71b5f46566a14D1Cb3862b3728e1853E4A` now holds 23 bytes of
  code, `0xef0100` + the delegate; the address page decodes it as
  **EIP-7702 delegation → 0xa82f…** and the transaction page lists the
  authorization.

## Honest boundary

Anvil is a post-merge **execution** devnet, not a beacon-chain devnet. There is
no consensus layer, so slots, epochs, proposer duties and real finality remain
absent; the explorer shows `safe —`, `finalized —` and `Finality: not
available`. A full beacon devnet (Prysm/Lighthouse + Geth) needs a Kurtosis
ethereum-package run; this file covers the execution-layer PoS devnet.
