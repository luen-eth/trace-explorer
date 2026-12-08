# Trace Explorer

A read-only EVM block explorer: a Rust indexer and API over PostgreSQL, with a
Next.js frontend, running entirely in Docker against Ganache or any JSON-RPC
node.

It is built around one idea: **show what the chain actually says, and say
plainly what it cannot.** Internal calls are rebuilt from raw opcode logs,
uint256 values never touch a float, and a capability the node lacks is reported
as unsupported with the node's own reason instead of being guessed.

![Dashboard](docs/screenshots/dashboard.png)

## Quick start

```bash
python3 scripts/configure_local.py  # once, for a new database
docker compose up --build -d
```

* Frontend — <http://localhost:3000>
* API — <http://localhost:8080/api/v1/status>

The stack is `postgres`, `migrate`, `ganache`, `backend`, `indexer` and
`frontend`. Migrations finish before the backend and indexer start, the
frontend waits for a healthy backend, and every published port is bound to
`127.0.0.1`.

The setup helper requires Python 3.10+ and creates a private, ignored `.env`
with a fresh database password and matching `DATABASE_URL`. It refuses to
overwrite an existing file. For an existing database, keep its current
password and add the matching `DATABASE_URL` to the local configuration;
changing an environment value does not rotate a stored database password.
Do not rerun new-database setup against an existing volume.

The runtime requires Docker; Rust, Node.js and PostgreSQL need not be installed
on the host. For checks against existing images without an application build,
see [Local verification](docs/local-verification.md).

### Ethereum mainnet demo

```bash
START_BLOCK=99000 END_BLOCK=100000 \
  docker compose -f docker-compose.mainnet.yml up --build -d
# frontend http://localhost:3000 · API http://localhost:8082
```

It indexes blocks 99 000 → 100 000 on a public RPC and stops at 100 000
(`sync.mode = complete`, the historical gap is labelled). The full run is
`START_BLOCK=0 END_BLOCK=` with an archive endpoint; what the public node could
and could not do is measured in [docs/mainnet.md](docs/mainnet.md).

### Local post-merge devnet from block 0

```bash
docker compose -f docker-compose.pos.yml up --build -d
# frontend http://localhost:3004 · API http://localhost:8084 · RPC http://localhost:8547
```

Anvil (Foundry) runs a post-merge EVM with the Prague hardfork, mines one block
per second from genesis, and the explorer indexes it from block 0. Unlike
Ganache, this node supports `callTracer`, `trace_*`, `debug_traceBlockByNumber`,
`eth_getBlockReceipts` and `txpool_status`: the capability probe records 26
supported, 0 unsupported. It is an execution-layer devnet, not a beacon chain,
so slots/epochs/finality stay absent. Details in [docs/pos.md](docs/pos.md).

### Point it at an existing node

```bash
EXTERNAL_RPC_URL=http://host.docker.internal:7545 \
  docker compose -f docker-compose.external.yml up --build -d
```

Inside a container `localhost` is the container itself. On Linux a node bound to
`127.0.0.1` is not reachable through `host.docker.internal`; start the node
with `--server.host 0.0.0.0`, use the host-network variant, or run a relay. The
explorer only reads from that node.

## Screenshots

| | |
| --- | --- |
| ![Block](docs/screenshots/block.png) | ![Transaction](docs/screenshots/transaction.png) |
| Block 26,556,326: burnt fees, tips, withdrawals, action filters, Method column | A transaction with decoded ERC-20 movements and its call tree |
| ![Token](docs/screenshots/token.png) | ![Status](docs/screenshots/status.png) |
| Token page: exact supply, decimals, derived holders, detection evidence | System status: capabilities, coverage, queues, node limits |

## What it decodes

| area | coverage |
| --- | --- |
| Blocks | header fields, roots, bloom, extra data, blob gas fields, withdrawals |
| Transactions | legacy, 0x1, 0x2, blob fields and 7702 authorization preserved; fee = `gasUsed × effectiveGasPrice` |
| Internal calls | CALL, STATICCALL, DELEGATECALL, CALLCODE, CREATE, CREATE2, RETURN, REVERT, SELFDESTRUCT, precompiles, with `frame_success` vs `committed_effect` |
| Tokens | ERC-20, ERC-721, ERC-1155, ERC-165, ERC-2309 ranges, ERC-2612, ERC-4626, wrapped native, verified ERC-4337 |
| Contracts | bytecode, creator, proxy detection (EIP-1967, beacon, EIP-1167, UUPS), verification state |
| Reverts | `Error(string)`, `Panic(uint256)`, custom errors only with their ABI |

## Architecture

```
node (Ganache / any JSON-RPC)
  │  read-only, batched, bounded concurrency, retries with jitter
  ▼
indexer ── canonical blocks, receipts, logs, traces, derived events
  │        └── durable enrichment queue + per-kind coverage
  ▼
PostgreSQL ── single source of truth
  ▲
  │ keyset queries, no N+1
backend (Axum) ── /api/v1/* JSON + /api/v1/events SSE
  ▲
  │ server-side fetch only
frontend (Next.js) ── BFF proxy, no browser → node or database access
```

More in [docs/architecture.md](docs/architecture.md).

## Data model and storage

* One raw payload per object (`jsonb`), typed columns for everything that is
  queried, so no request parses JSON.
* Hashes are `bytea(32)`, addresses `bytea(20)`, and every EVM uint256 is
  `NUMERIC(78,0)` with a range check. IDs are 5× smaller than their text form.
* Events are stored once per event identity (`block_hash + tx_hash + log_index`):
  a reorg flips `canonical`, it does not duplicate rows.
* Only one canonical block exists per height (partial unique index); orphaned
  rows are kept and never served.
* Keyset pagination everywhere, composite indexes for chain, address, contract,
  token, block and topic queries. A block-list page is one index scan
  (measured: 0.04 ms, 5 shared buffers).
* Opcode logs are not stored: only the reconstructed frames, with a 250k-step
  cap. Counters come from precomputed aggregates, never from `COUNT(*)` per
  request.

Measured on real mainnet data:

| dataset | size | per block |
| --- | --- | --- |
| 2015 range (1,001 blocks, 729 tx) | 14 MB | ~14 KB |
| busy modern range (324 blocks, 96k tx, 260k logs) | 879 MB | ~2.7 MB |

`blocks.raw`, `transactions.raw`, `receipts.raw` and `logs.raw` are about 86 %
of the busy dataset. The known next step for 100k+ blocks is to stop storing
full transactions inside the block payload, drop the log payload that duplicates
its typed columns, partition by block number, and use `lz4` TOAST compression.
That is written down honestly in [docs/limitations.md](docs/limitations.md).

## Verification

Everything below was run in Docker on the isolated test stack
(`docker-compose.test.yml`), never on a user's chain.

| check | result |
| --- | --- |
| `cargo test --workspace` | **42 passed** |
| integration checks on a real Ganache | **9/9 passed** (identity, fee exactness, idempotent re-ingest, trace commit semantics, decimals=6, ERC-2309 range, search, reorg rollback) |
| Playwright against the real stack | **16 passed, 1 skipped** (the dead-backend test, skipped because the backend was alive) |
| read latency, 200 iterations / 50 concurrent | block list p95 **0.47 ms**, tx detail p95 **2.25 ms**, search p95 **0.27 ms**, address detail p95 **3.8 ms** |
| synthetic write | 1,000 blocks / 100,000 tx / 1,000,000 logs in **50.2 s** (21,940 rows/s) |
| live indexing lag | p50 0.94 s, p95 **1.31 s** |
| frontend (production build) | LCP **52–116 ms**, CLS **0** (`/`) and **0.0515** (`/blocks`) |

Details and the exact commands: [docs/performance.md](docs/performance.md).

## Honest limits

The explorer states what the node cannot do instead of pretending:

* Ganache v7.7.3 ignores the `callTracer` option and answers with
  `structLogs`; the call tree is rebuilt from those logs. Public mainnet RPCs
  usually offer no `debug_traceTransaction` at all, so internal calls are
  reported as unavailable rather than as "no internal calls".
* `safe`/`finalized` are not real finality on these nodes; nothing is labelled
  finalized.
* Old receipts are pruned on public endpoints: the indexer falls back to
  per-transaction receipts and records it.
* Fiat prices, market cap, MEV, beacon slots, curated address labels and source
  verification are not invented. Where the explorer lacks them, it says so.

Full list: [docs/limitations.md](docs/limitations.md), per-requirement status
with evidence in [docs/acceptance.md](docs/acceptance.md).

## Layout

```
crates/core        RPC, capability probe, types, decoding, traces, database
crates/api         Axum HTTP/JSON + SSE
crates/indexer     backfill/live loop, trace and token workers
crates/migrate     migration runner (a compose service)
crates/fixtures    fixture contracts deployment and scenarios
crates/itest       integration checks against the real test stack
crates/bench       read and write benchmarks
migrations         PostgreSQL schema
fixtures/          Solidity sources and compiled artifacts
web                Next.js App Router frontend
docs               architecture, coverage, acceptance, performance, limitations
```

## Documentation

* [Architecture](docs/architecture.md)
* [Data coverage](docs/coverage.md)
* [Acceptance matrix](docs/acceptance.md) — every requirement with status and evidence
* [Performance](docs/performance.md)
* [Limitations](docs/limitations.md)
* [Roadmap](docs/roadmap.md) — what is left, in priority order
* [Mainnet run](docs/mainnet.md)
* [Local post-merge devnet](docs/pos.md)
* [Local verification without builds](docs/local-verification.md)
* [Beacon-backed development network](docs/beacon.md)
* [Multiple networks](docs/multiple-chains.md)
* [HTTP/JSON contract](docs/api.md)

## License

MIT — see [LICENSE](LICENSE).
