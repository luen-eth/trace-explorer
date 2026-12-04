# Data coverage

What the explorer understands, at what level, and how it was checked. A level of
`raw` means the payload is stored and shown but not interpreted; `semantic`
means the meaning is decoded; `verified` means a live check on the test stack
compared it with an independent node read.

## Blocks and transactions

| data | level | notes |
| --- | --- | --- |
| block header (number, hash, parent, timestamp, miner, gas, base fee, difficulty, roots, bloom, extraData, mixHash, nonce, sha3Uncles) | raw + semantic | every field the node returns is stored verbatim in `raw` and the known ones are typed |
| EIP-4844 `blobGasUsed` / `excessBlobGas` | raw, semantic when present | shown only when the node reports them; Ganache does not |
| withdrawals / `withdrawalsRoot` | raw when present | shown as `null` otherwise, never zero-filled |
| legacy, 0x1, 0x2 transactions | semantic | to/from/value/nonce/gas/fees/access list/signature |
| 0x3 blob transactions | raw, semantic when present | `blobVersionedHashes` stored; no blob contents are fetched |
| 0x4 set-code (EIP-7702) | raw, semantic when present | `authorizationList` stored; delegation effects are not merged into balance rows, which stay on-chain reads |
| contract creation (`to = null`) | semantic | `createdContract` from the receipt; creator from the trace or the transaction |
| fee | semantic | `gasUsed × effectiveGasPrice`; blob and L1 components shown separately when present |
| revert reason from the receipt | semantic | only when the node returns it; structLogs output is decoded separately and labelled |

## Execution traces

| data | level | notes |
| --- | --- | --- |
| `debug_traceTransaction` with `callTracer` | unsupported on Ganache v7.7.3 | Ganache accepts the option and answers with `structLogs`; the API reports this exactly |
| `debug_traceTransaction` structLogs | semantic | CALL, STATICCALL, DELEGATECALL, CALLCODE, CREATE, CREATE2, SELFDESTRUCT, RETURN, REVERT, precompiles |
| `trace_block`, `trace_filter`, `trace_replayTransaction`, `debug_traceBlockByNumber` | unsupported on Ganache | probed and recorded as unsupported |
| internal value transfer | semantic | only committed effects are counted; a value inside a reverted frame is not a transfer |
| `delegatecall` value | semantic | never counted as a transfer |
| creation address | semantic | derived from `rlp([sender, nonce])` or CREATE2, then confirmed with `eth_getCode` where available |
| failed creation | semantic | stored in `creation_attempts` with `succeeded = false` |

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
| ERC-4337 | raw + semantic on a verified EntryPoint | UserOperationEvent is decoded only from an address whose deployed bytecode matches the official artifact hash |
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
| proxy | semantic | EIP-1967 implementation and beacon slots, EIP-1167 minimal proxy, UUPS candidate flag, history |
| verification | unverified / partial / full | an ABI alone is not source verification |
| NFT metadata | raw | HTTP(S) and an IPFS gateway with timeout, size limit and no private address; failures are cached as errors |

## Not claimed

* A complete holder list from logs alone: only transfers that were indexed are
  seen, and a token whose supply pre-dates the start block is reported as such.
* A complete token list: a collection whose constructor minted tokens emits no
  event, so the explorer says it has seen fewer tokens than the collection has.
* ERC-4337 end-to-end: there is no bundler. The official EntryPoint artifact is
  deployed on the test chain and its bytecode hash is verified, but a
  UserOperation is not submitted.
