# Data coverage

What the explorer understands, at what level, and how it was checked. A level of
`raw` means the payload is stored and shown but not interpreted; `semantic`
means the meaning is decoded; `verified` means a live check on the test stack
compared it with an independent node read.

## Blocks and transactions

| data | level | notes |
| --- | --- | --- |
| block header (number, hash, parent, timestamp, miner, gas, base fee, difficulty, roots, bloom, extraData, mixHash, nonce, sha3Uncles) | raw + semantic | known fields have typed columns, and `blocks.raw` retains the header with transaction hashes in place of bodies |
| EIP-4844 `blobGasUsed` / `excessBlobGas` | raw, semantic when present | shown only when the node reports them; Ganache does not |
| withdrawals / `withdrawalsRoot` | raw when present | shown as `null` otherwise, never zero-filled |
| legacy, 0x1, 0x2 transactions | semantic | to/from/value/nonce/gas/fees/access list/signature |
| 0x3 blob transactions | raw, semantic when present | `blobVersionedHashes` stored; no blob contents are fetched |
| 0x4 set-code (EIP-7702) | raw, semantic when present | `authorizationList` is stored and a delegation designator is decoded on the address page. See the [Prague example](pos.md#eip-7702-on-this-devnet) |
| contract creation (`to = null`) | semantic | `createdContract` from the receipt; creator from the trace or the transaction |
| fee | semantic | `gasUsed × effectiveGasPrice`; blob and L1 components shown separately when present |
| revert reason from the receipt | semantic | only when the node returns it; structLogs output is decoded separately and labelled |

## Execution traces

| data | level | notes |
| --- | --- | --- |
| `debug_traceTransaction` with `callTracer` | unsupported on Ganache v7.7.3 | Ganache accepts the option and answers with `structLogs`; the API reports this exactly |
| `debug_traceTransaction` structLogs | semantic | nested CALL, STATICCALL, DELEGATECALL, CALLCODE, CREATE and CREATE2 frames on depth changes. RETURN and REVERT output comes from the frame memory |
| `trace_block`, `trace_filter`, `trace_replayTransaction`, `debug_traceBlockByNumber` | unsupported on Ganache | probed and recorded as unsupported |
| internal value transfer | semantic | only committed effects are counted; a value inside a reverted frame is not a transfer |
| `delegatecall` value | semantic | never counted as a transfer |
| creation address | semantic | the receipt identifies top-level deployments. For internal creation the decoder uses the resumed parent stack when present, with address predictions from CREATE or CREATE2 inputs |
| failed creation | semantic | stored in `creation_attempts` with `succeeded = false` |

The transaction page separates Overview, Internal calls, Logs, Token transfers
and Advanced. A State tab requires a usable `prestateTracer` response. Plain
prestate values are labelled separately from before/after pairs. See the
[state endpoint](api.md) for the response shapes.

For internal calls, `frame_success` describes the frame and
`committed_effect` includes the outcome of its ancestors. The trace state
distinguishes pending, failed, unsupported, unknown and collected data.
Some calls to precompiles or accounts without code have no deeper opcode
steps, so a depth-based tree can miss those calls. Opcode traces alone do
not establish the full effects of SELFDESTRUCT across hardforks.

## Standards

| standard | level | what is decoded |
| --- | --- | --- |
| ERC-20 | semantic | Transfer, Approval (shape disambiguates from ERC-721), mint, burn, `transferFrom` |
| ERC-721 | semantic | Transfer with the token id in `topic3`, Approval, ApprovalForAll, owner and range |
| ERC-721 + ERC-2309 | semantic | ConsecutiveTransfer stored as a range, split by a later single transfer, clamped to 1000 ids per expansion request |
| ERC-1155 | semantic | TransferSingle, TransferBatch (including a repeated id inside one batch), ApprovalForAll, URI |
| ERC-165 | semantic | supportsInterface probe for 721, 721-metadata, 1155, 1155-metadata |
| ERC-2612 | semantic | `permit` calldata decode; an off-chain signature is not an observed approval until it lands |
| ERC-4626 | semantic | Deposit/Withdraw, assets vs shares kept apart |
| wrapped native | semantic | Deposit/Withdrawal, only when the contract shape (deposit/withdraw/totalSupply) is proven |
| ERC-4337 | raw + semantic on a verified EntryPoint | the fixture registers an EntryPoint after comparing its runtime to the v0.7.0 artifact, allowing recorded differences for embedded values. Only registered emitters supply decoded UserOperationEvent rows |
| ERC-6909, ERC-777 and other ABI-extensible standards | raw | logs and calldata are visible; no semantic claim |

## Address, token and contract pages

| data | level | notes |
| --- | --- | --- |
| native balance | verified read | `eth_getBalance` at the indexed head, block hash re-checked |
| nonce | verified read | `eth_getTransactionCount` |
| token balance shown on the address page | derived | labelled "derived from logs" |
| token balance on demand | verified read | `eth_call balanceOf` at the indexed head |
| NFT owner | derived | labelled; `ownerOf` is available as an independent read |
| holder list | derived | ERC-20/4626 balances aggregated from canonical transfers |
| decimals | verified read | `decimals()`; `null` when unreadable, never 18 |
| name/symbol | verified read | `string` and `bytes32` variants; partial metadata is labelled |
| curated labels | local metadata | [Migration 0002](../migrations/0002_labels.sql) stores a source for each label. The lookup uses the address alone |
| token activity | derived | holders and 24-hour transfer counts cover indexed canonical data. Transfer and holder CSV exports retain decimal precision |
| DEX activity | filtered | transfers through a [known router](../crates/core/src/decode/routers.rs) are candidates. Router activity alone cannot prove a specific trade |
| proxy | semantic | EIP-1967 implementation and beacon slots, EIP-1167 minimal proxy, UUPS candidate flag, history |
| verification | unverified / partial / full | [explorer-verify](../crates/fixtures/src/bin/verify.rs) compares indexed runtime bytecode to an artifact. Full means byte-for-byte equality. Partial records tolerated differences. Source and compiler settings are imported without recompilation |
| proxy implementation ABI | when available | the contract page links the implementation and shows its ABI when indexed. Historical calls require the implementation active at the time |
| NFT metadata | raw | HTTP(S) and an IPFS gateway with timeout, size limit and no private address; failures are cached as errors |

## Signed operation fixture

On the isolated test stack, the same public test signer owns the fixture
account on Ganache and Anvil. The fixture calls `getUserOpHash`, signs the
operation and submits `handleOps` through a local bundler account.
Check `scenarios.erc4337.user_operation` in the fixture manifest. An
`executed` result requires a successful bundle and a matching successful
event for the operation hash and sender from the registered EntryPoint.
A second fixture emits the same event shape from an unregistered contract.
There is no separate bundler service or mempool.

## Remaining limits

* A partial index may omit transfers before the start block. Holder totals
  and token lists can also miss changes that produce no event.
* A full archive backfill and cross-network UI remain open. See the
  [roadmap](roadmap.md) for profile coverage and testing gaps.
