# Architecture

The explorer is a three-process system around PostgreSQL:

```
Ganache (or any JSON-RPC node)
   │  read-only JSON-RPC (HTTP polling, bounded concurrency, batch, retries)
   ▼
indexer ── canonical blocks, transactions, receipts, logs, traces, derived events
   │           │
   │           └── durable enrichment queue (index_jobs) + coverage
   ▼
PostgreSQL ── single source of truth
   ▲
   │ SQL (keyset pagination, no N+1)
backend (Axum) ── /api/v1/* JSON + /api/v1/events SSE
   ▲
   │ server-side fetch only
frontend (Next.js App Router) ── /api/v1/* BFF proxy
   ▲
browser
```

## Modules

| module | responsibility |
| --- | --- |
| `crates/core/src/rpc.rs` | JSON-RPC transport: batching, bounded concurrency, timeout, retry with jitter, capability classification |
| `crates/core/src/capabilities.rs` | probes the node and records supported / unsupported / unknown per method and variant |
| `crates/core/src/types.rs` | block, transaction, receipt and log parsing without invented fields |
| `crates/core/src/decode` | ERC event decoding, calldata selectors, revert decoding, proxy detection |
| `crates/core/src/trace.rs` | builds a call tree from `debug_traceTransaction` structLogs |
| `crates/core/src/tokens.rs` | token detection and on-chain balance reads (`balanceOf`, `ownerOf`, `tokenURI`) |
| `crates/core/src/db/ingest.rs` | atomic per-block writes, reorg orphaning, checkpoints |
| `crates/core/src/db/read` | all API queries, keyset pagination, derived balances |
| `crates/indexer` | backfill + live loop, trace worker, token/proxy worker, stats worker |
| `crates/api` | Axum routes, SSE head stream, liveness/readiness |
| `crates/fixtures` | deploys the Solidity fixture contracts and runs every scenario on a test chain |
| `crates/itest` | integration checks against the real test stack |
| `crates/bench` | repeatable read and write benchmarks |
| `web` | Next.js dashboard, block/transaction/address/token/NFT/contract pages |

## Canonical chain and reorgs

* `blocks` keeps every observed block, with a partial unique index on
  `(instance_id, number) WHERE canonical` so only one block per height is served.
* `transactions` are occurrences: the primary key is
  `(instance_id, hash, block_hash)`, because the same transaction hash may
  legitimately appear in more than one block across a reorg.
* Every derived row (logs, transfers, approvals, NFT ownership, traces,
  creation attempts, user operations) carries `block_hash` and `canonical`.
  Orphaning a block flips every one of those rows in one transaction; nothing is
  deleted, so history is preserved.
* The indexer checks `parent_hash` continuity on every inserted block and runs a
  full ancestor walk (bounded by `REORG_DEPTH`) before extending the chain. On a
  reorg it orphans the old branch, resets the checkpoint to the common ancestor
  and re-indexes the new branch.
* Enrichment workers re-check that the source block is still canonical inside the
  write transaction. A trace that arrives after a reorg is dropped, never
  attached to the orphaned branch.

## Idempotency

Ingesting the same block hash twice is a no-op. The initial insert carries the
whole block (block, transactions, receipts, logs, derived events) in one
PostgreSQL transaction, and the checkpoint moves in that same transaction. If
the process dies before the commit, the block is re-fetched and retried; if it
dies after, the job is already durable. Rows that are per-event (logs,
transfers, approvals, ownership, traces) are unique on their event identity, so a
re-canonicalised block replaces them instead of duplicating them.

## Enrichment is asynchronous and visible

A landed block is not a complete block. `index_jobs` is a durable queue
(`pending` → `running` → `done`, or `failed` after `max_attempts`), claimed with
`FOR UPDATE SKIP LOCKED`. `enrichment_coverage` reports, per kind, the block
through which enrichment is complete, plus pending and failed counts. The API and
the UI read these numbers instead of claiming completeness.

## Numbers

* EVM uint256 values are stored as `NUMERIC(78,0)` with a range check and are
  rendered as decimal strings in JSON. Nothing passes through `f64`, `Number` or
  `parseFloat`.
* Native balances and token balances are read from the node at a block whose hash
  is verified before and after the read. Log-derived balances are always labelled
  as derived and never presented as a verified balance.

## Why not `alloy-provider`

The Alloy primitive types (`alloy-primitives`) are used for every address, hash
and integer (`U256`, `B256`, `Address`, `keccak256`). The transport itself is a
small `reqwest` JSON-RPC client because the explorer needs raw payload
pass-through, JSON-RPC batching, per-method capability probing and a separate
concurrency budget for traces; the typed `alloy-provider` layer does not expose
those without losing the raw request. This is a documented, deliberate choice,
and the HTTP/JSON format is the same one Alloy speaks.
