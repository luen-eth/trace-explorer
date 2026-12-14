# Explorer HTTP/JSON contract (v1)

All endpoints are served by the Rust backend at `http://backend:8080` inside the
Docker network. The browser never talks to the backend, PostgreSQL or the node:
the Next.js server proxies `/api/v1/*` to the backend.

Conventions:

* Integers that can exceed 2^53 (wei, balances, token amounts, nonces, token ids)
  are **JSON strings in decimal** (`"1234567890000000000"`) and additionally
  offered in hex where marked. Never send them as JSON numbers.
* Block times are unix seconds in `timestamp` and RFC3339 in `iso`.
* Hashes and addresses are lowercase `0x` hex in query params; addresses are
  rendered checksummed in responses (`address` fields). Hashes are lowercase.
* `400` = bad input, `404` = not indexed/found (with `{"error":{"code","message"}}`),
  `503` = backend not ready / database unavailable.
* Every list is keyset paginated: `limit` (1..100, default 25) and an opaque
  `cursor` from the previous response.

Pass `next_cursor` unchanged to the same endpoint and keep the same filters.
Token and address transfer pages use `block:log:batch` so one ERC-1155 log
can span several pages. The transfer CSV header `x-export-next-cursor` uses
the same key. Internal calls use `block:trace-id`, contracts use
`creation-block:address`, and token listings use `address:standard`.
Legacy transfer and contract cursors resume after the entire log or block.
Legacy token cursors identify the first unseen address and resume there.

## GET /api/v1/status

```json
{
  "chain": {"label": "local-ganache", "chain_id": 1337, "network_id": "5777",
            "genesis_hash": "0x…", "client_version": "Ganache/v7.7.3/…",
            "instance_id": 1, "reset_count": 0},
  "head": {"number": 5124, "hash": "0x…", "timestamp": 1700000000, "iso": "2023-11-14T22:13:20Z"},
  "indexed": {"number": 5124, "hash": "0x…", "synced": true, "lag": 0},
  "canonical": {"number": 5124, "hash": "0x…"},
  "sync": {"mode": "live", "backfill_from": 0, "backfill_to": 5124, "progress_pct": 100.0},
  "coverage": [
    {"kind": "trace", "as_of_block": 5124, "complete_through": 5124,
     "pending": 0, "failed": 0, "supported": "supported", "detail": null},
    {"kind": "metadata", "as_of_block": 5124, "complete_through": 5000,
     "pending": 124, "failed": 0, "supported": "supported", "detail": "token metadata backfill"}
  ],
  "capabilities": {"supported": 18, "unsupported": 7, "unknown": 2,
                   "items": [{"method": "debug_traceTransaction", "variant": "structLogs",
                              "status": "supported", "detail": null, "probed_at": "2026-…"}]},
  "stats": {"blocks": 5124, "transactions": 4400, "transfers": 900,
            "contracts": 42, "addresses": 120, "tokens": 6, "is_estimate": true},
  "queues": {"jobs_pending": 3, "jobs_failed": 0, "jobs_running": 1,
             "rpc_ok": true, "last_error": null},
  "confirmation": {"confirmations": 0, "safe": null, "finalized": null}
}
```

## GET /api/v1/blocks?limit=&cursor=

`cursor` is the block number to start *before* (descending order).

```json
{"items": [{
  "number": 30, "hash": "0x…", "parent_hash": "0x…", "timestamp": 1795000000,
  "iso": "2026-…Z", "tx_count": 1, "gas_used": "…", "gas_limit": "…",
  "base_fee": "…", "miner": "0x…", "canonical": true, "size": "…"
}], "next_cursor": "29", "has_more": true}
```

## GET /api/v1/blocks/{numberOrHash}

```json
{"block": {
   "number": 30, "hash": "0x…", "parent_hash": "0x…", "timestamp": 0, "iso": "…",
   "miner": "0x…", "gas_limit": "…", "gas_used": "…", "base_fee": "…",
   "difficulty": "…", "total_difficulty": "…", "size": "…",
   "state_root": "0x…", "transactions_root": "0x…", "receipts_root": "0x…",
   "logs_bloom": "0x…", "extra_data": "0x…", "mix_hash": "0x…",
   "nonce": "0x…", "sha3_uncles": "0x…", "blob_gas_used": null,
   "excess_blob_gas": null, "withdrawals_root": null,
   "tx_count": 1, "canonical": true, "raw": { }
 },
 "transactions": [{"hash": "0x…", "from": "0x…", "to": "0x…", "value": "0",
                   "type": 2, "status": 1, "fee": "…", "tx_index": 0}],
 "neighbors": {"prev": {"number": 29, "hash": "0x…"},
               "next": {"number": 31, "hash": "0x…"}}}
```

`block.raw` is the node's block payload with one deliberate change: its
`transactions` entries are the transactions' hashes, not their bodies — the
full bodies live in the `transactions` rows above (and in `transactions.raw`).
Withdrawals and every other field stay verbatim.

## GET /api/v1/transactions?limit=&cursor=

Cursor format: `<block_number>:<tx_index>` (opaque to the client).

## GET /api/v1/transactions/{hash}

If the same hash exists in an orphaned block and in a canonical block, the
canonical occurrence is returned; `occurrences` lists every block.

```json
{"transaction": {"hash": "0x…", "block_number": 30, "block_hash": "0x…",
   "tx_index": 0, "from": "0x…", "to": null, "created_contract": "0x…",
   "value": "0", "value_hex": "0x0", "nonce": "12", "type": 2,
   "gas_limit": "…", "gas_used": "…", "gas_price": "…",
   "max_fee_per_gas": "…", "max_priority_fee_per_gas": "…",
   "effective_gas_price": "…", "fee": "…", "fee_breakdown": {"gas_used": "…",
   "effective_gas_price": "…", "l1_data_fee": null, "blob_fee": null},
   "input": "0x…", "input_len": 1234, "selector": "0x60806040",
   "status": 1, "confirmations": 5094, "canonical": true,
   "access_list": null, "signature": {"v": "0x1", "r": "0x…", "s": "0x…"},
   "authorization_list": null, "blob_versioned_hashes": null,
   "raw": { }},
 "receipt": {"status": 1, "gas_used": "…", "effective_gas_price": "…",
             "contract_address": "0x…", "logs_count": 3, "raw": { }},
 "occurrences": [{"block_number": 30, "block_hash": "0x…", "canonical": true}],
 "logs": [{"log_index": 0, "address": "0x…", "topics": ["0x…"], "data": "0x…",
           "summary": "ERC-721 Transfer token #1 0x… -> 0x…",
           "standard": "erc721",
           "user_ops": [{"entry_point": "0x…", "user_op_hash": "0x…",
                         "sender": "0x…", "paymaster": null, "nonce": "0",
                         "success": true, "actual_gas_cost": "…",
                         "actual_gas_used": "…"}]}],
 "trace": {"state": "collected", "complete": true, "note": null, "supported": true,
           "frames": [{"path": "root", "parent_path": null, "depth": 1,
             "call_type": "CALL", "from": "0x…", "to": "0x…",
             "value": "0", "input": "0x…", "output": "0x…",
             "gas": "…", "gas_used": "…", "error": null,
             "frame_success": true, "committed_effect": true,
             "created_address": null, "precompile": false, "top_level": true}]},
 "token_transfers": [{"standard": "erc721", "kind": "mint", "token": "0x…",
                      "from": null, "to": "0x…", "amount": "1",
                      "token_id": "1", "batch_index": 0}]}
```

Use `trace.state` to decide how to display internal calls.

| State | Meaning |
| --- | --- |
| `collected` | Frames are available. The first frame is the outer transaction. Check `complete` before counting internal calls. |
| `pending` | Collection is queued or running. |
| `failed` | Collection failed for this transaction. |
| `unsupported` | Tracing is unavailable for this instance. The `note` can explain a configuration setting or a node limitation. |
| `unknown` | No frames or current collection result are available. |

Only a collected trace has frames. An empty `frames` array cannot establish
whether an internal call occurred. `supported` is true for collected traces.
Otherwise it reflects the instance's trace coverage and is null when unknown.
A successful frame with `committed_effect: false` ran before an enclosing
call reverted, so its effects were rolled back.

A log's `user_ops` appears only when that log is a `UserOperationEvent`
emitted by a registered entry point — an event with the same shape from any
other contract stays undecoded. The bundle transaction is the link between
the operation and its execution: the entry point emits the event inside the
`handleOps` transaction, and `user_op_hash` identifies the signed operation.

## GET /api/v1/transactions/{hash}/state-diff

The state diff, straight from the node's `prestateTracer` (queried with
`diffMode`). The explorer never invents a diff: when the node cannot serve one
— no prestate tracer, ignored tracer option, pruned state — the answer is
`{"supported": false, "reason": …}` carrying the node's own words, and the UI
does not show a State tab for that transaction.

```json
{"supported": true, "tracer": "prestateTracer", "diffMode": true,
 "block_number": 30,
 "accounts": [{"address": "0x…",
               "balance": {"before": "0x…", "after": "0x…"},
               "nonce": {"before": "0x…", "after": "0x…"},
               "code": {"before": "0x…", "after": "0x…"},
               "storage": [{"key": "0x…", "before": "0x…", "after": "0x…"}]}]}
```

A node that ignores `tracerConfig` and returns plain prestate values (no
`[before, after]` pairs) is reported with `"diffMode": false` and plain
`{"state": …}` fields; a response that is not a prestate answer at all is
`{"supported": false}`. Nodes also disagree on the diff shape: geth returns a
flat address map of `[before, after]` pairs, Anvil returns separate `pre` and
`post` snapshots. Both are normalised to the account list above; a field
missing on one side is `null`, never invented.

## GET /api/v1/addresses/{address}

```json
{"address": {"address": "0x…", "is_contract": false,
             "first_seen_block": 0, "last_seen_block": 30,
             "code_hash": "0x…", "code_len": 0},
 "native": {"balance": "…", "block_number": 5124, "block_hash": "0x…",
            "source": "eth_getBalance"},
 "counters": {"transactions": 12, "internal": 3, "token_transfers": 4,
              "logs": 9, "creations": 1, "is_estimate": false},
 "contract": null,
 "tokens": [], "nfts": []}
```

`native.balance` is read at the indexed head with block-hash verification.
Values computed from transfers are never shown as a balance.

## Sub-resources (same list envelope as above)

* `GET /api/v1/addresses/{address}/transactions`
* `GET /api/v1/addresses/{address}/internal` → trace frames where the address
  is `from` or `to`, with `tx_hash`, `path`, `call_type`, `value`, `error`
* `GET /api/v1/addresses/{address}/token-transfers`
* `GET /api/v1/addresses/{address}/tokens` → holdings with
  `balance`, `block_number`, `source` (`balanceOf` or `derived`), `standard`
* `GET /api/v1/addresses/{address}/nfts` → ownership rows with ranges
* `GET /api/v1/addresses/{address}/creations` → creation attempts including
  failed ones (`succeeded: false`)
* `GET /api/v1/addresses/{address}/logs`

## Tokens

* `GET /api/v1/tokens?limit=&cursor=` → `{"items":[{...}],"next_cursor":null}`
* `GET /api/v1/tokens/{address}`:
```json
{"token": {"address": "0x…", "standard": "erc20", "name": "Token", "symbol": "TKN",
   "decimals": 18, "total_supply": "1000000000000000000000000",
   "metadata_state": "ok", "detection": {"erc165": ["0x01ffc9a7"],
   "evidence": ["Transfer logs", "supportsInterface(0x80ac58cd)=false"]},
   "confidence": "high", "first_seen_block": 40},
 "holders": [{"address": "0x…", "balance": "…", "source": "balanceOf",
              "block_number": 5124}],
 "supply": {"value": "…", "source": "totalSupply()", "block_number": 5124},
 "transfers_count": 4}
```
* `GET /api/v1/tokens/{address}/transfers`
* `GET /api/v1/tokens/{address}/holders`
* `GET /api/v1/tokens/{address}/transfers.csv` → RFC 4180 CSV export of the
  transfers (same order and filters, `limit` defaults to 10 000 and caps at
  100 000, `cursor` works as on the JSON endpoint). Columns:
  `block_number,tx_hash,log_index,batch_index,kind,from,to,amount,token_id,standard`.
  Amounts are exact decimal integers in base units; a value the backend did not
  report is an empty field. Two identical requests return identical bytes; when
  the export is cut short the response carries `x-export-truncated: true` and
  `x-export-next-cursor`.
* `GET /api/v1/tokens/{address}/holders.csv` → `address,balance` CSV; balances
  are derived from indexed canonical transfers, exactly as the JSON endpoint
  reports them.
* `GET /api/v1/tokens/{address}/dex` → DEX activity, gated on a registry of
  known routers (the Uniswap V2 Router 02, V3 SwapRouter and SwapRouter02
  mainnet addresses). A transfer is listed only when the transaction that
  carried it targeted one of those addresses; no trade is inferred from
  amounts or log patterns, so on a chain without a known router the response
  is `{"items": [], …}`. The response also lists the `known_routers` it gates
  on.

`decimals` is `null` when it cannot be read — it is never defaulted to 18.

## NFTs

* `GET /api/v1/nft/{address}` → collection summary + token list
* `GET /api/v1/nft/{address}/{tokenId}`:
```json
{"nft": {"token": "0x…", "token_id": "1", "standard": "erc721",
   "owner": "0x…", "owned_since_block": 40, "ownership": "known",
   "token_uri": "ipfs://…", "metadata_state": "pending", "metadata": null},
 "transfers": []}
```
ERC-2309 ranges are stored as ranges; the API returns `range_start`/`range_end`
and clamps an expansion request to 1000 ids.

## Contracts

* `GET /api/v1/contracts?tab=recent|verified|all`
* `GET /api/v1/contracts/{address}`:
```json
{"contract": {"address": "0x…", "creator": "0x…", "creation_tx_hash": "0x…",
   "creation_block": 30, "code_len": 2000, "code_hash": "0x…",
   "bytecode": "0x…", "verification": "full",
   "match_type": "full", "abi": [], "source_name": "FixtureErc20.sol",
   "source_code": "// source: FixtureErc20.sol …",
   "compiler_version": "0.8.28", "compiler_settings": {"evm_version": "paris"},
   "library_links": null, "immutable_refs": null,
   "verified_at": "2026-12-05T12:00:00+00:00"},
 "proxy": {"kind": "eip1967", "implementation": "0x…", "beacon": null,
           "admin": null, "uups_candidate": true,
           "implementation_abi": {"address": "0x…",
                                   "abi": [ … ], "verification": "full"},
           "history": [{"kind": "eip1967", "first_seen_block": 30,
                        "last_seen_block": null, "implementation": "0x…"}]},
 "creations": [{"tx_hash": "0x…", "factory": "0x…", "succeeded": true}],
 "is_token": false}
```

A `verification` value is only `full`, `partial` or `unverified`; an ABI alone
never implies source verification. `partial` means the deployed runtime matched
the artifact except inside the recorded `immutable_refs` windows (embedded
addresses); `verified_at` is when that comparison was recorded. Verification
records are produced by `explorer-verify` (see `verifications/*.json`), which
compares the on-chain runtime bytecode with the committed artifact and never
re-runs the compiler.

`proxy.implementation_abi` carries the implementation contract's verified ABI
next to its address, because calls to a proxy are delegated there — that ABI is
the one a caller of the proxy actually interacts with. It is never presented as
the proxy's own source, and an unverified implementation yields `abi: null`.

## Logs

`GET /api/v1/logs?address=&topic0=&topic1=&from_block=&to_block=&limit=&cursor=`

```json
{"items": [{"block_number": 30, "block_hash": "0x…", "tx_hash": "0x…",
            "log_index": 0, "address": "0x…", "topics": ["0x…"],
            "data": "0x…", "block_timestamp": 0, "summary": "…",
            "canonical": true}], "next_cursor": null}
```

## Search

`GET /api/v1/search?q=` → ordered result groups, never a guess:

```json
{"query": "0x…", "kind": "address", "results": [
  {"type": "address", "address": "0x…", "is_contract": true},
  {"type": "transaction", "hash": "0x…", "block_number": 30},
  {"type": "block", "number": 4123, "hash": "0x…"},
  {"type": "token", "address": "0x…", "symbol": "TKN", "name": "Token",
   "standard": "erc20"}
]}
```
`type` is one of `address`, `transaction`, `block`, `token`, `block_number`.

## Frontend meta

`GET /api/v1/meta` → `{"chain_label":"…","chain_id":1337,"capabilities":{…}}`

## Live updates

`GET /api/v1/events` is a `text/event-stream`:

* `event: head` — node tip, `{"number":123,"hash":"0x…"}`
* `event: block` — indexed checkpoint, `{"number":121,"hash":"0x…"}`
* `event: reorg` — lower or replaced checkpoint, `{"number":121,"hash":"0x…","new_head":"0x…"}`
* `event: status` — `{"head_number":123,"indexed_number":121}`

The watcher samples once per second. A fork that advances past the last
sample can escape detection by the stream. The first replaced height is
unknown. Read the indexed chain for authoritative history. The stream
sends a `: ping` comment every 15 seconds. On reconnect, read
`/api/v1/status` to resynchronise.
