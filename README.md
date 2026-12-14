<p align="center">
  <img src="web/public/assets/trace.png" alt="" width="56">
</p>

<h1 align="center">Trace Explorer</h1>

<p align="center">
  A self-hosted, read-only block explorer for EVM chains.<br>
  Follow a transaction through nested calls and see which effects survived a revert.
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#follow-a-transaction">Trace walkthrough</a> ·
  <a href="#connect-a-node">Connect a node</a> ·
  <a href="docs/api.md">API</a> ·
  <a href="web/README.md">Frontend</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/dashboard-dark.png">
  <img src="docs/screenshots/dashboard.png" width="100%" alt="Trace Explorer on Ganache with chain search, four network metrics, recent blocks and recent transactions">
</picture>

<p align="center">
  <a href="docs/screenshots/dashboard.png">Light theme</a> ·
  <a href="docs/screenshots/dashboard-dark.png">Dark theme</a> ·
  <a href="docs/screenshots/mobile.png">Mobile view</a> ·
  <a href="docs/screenshots/status.png">Indexer status</a>
</p>

## Quick start

Run the commands from the repository root with Docker and Docker Compose.
Each deployment follows one chain. Choose the test stack to explore the
examples in this guide, or start a fresh local chain for your own transactions.

### Explore sample transactions

With Make installed, start an isolated Ganache instance and deploy the
[fixture contracts](fixtures/contracts).

```bash
make up-test
make fixtures
```

Open [the test dashboard](http://localhost:3001). On the
[status page](http://localhost:3001/status), wait for the indexed head to
catch up and the trace queue to drain. Then run `make verify` to compare
deployed bytecode with the included artifacts.

The screenshots show this test network. Block numbers, hashes and counts
can differ between runs. Use `make down-test` to stop the stack and keep its
volumes. Running `make fixtures` again submits another set of transactions.

### Start a fresh local chain

```bash
docker compose up --build -d
```

Open [the dashboard](http://localhost:3000) or [the status API](http://localhost:8080/api/v1/status).
The default Ganache instance starts without sample transactions. Its RPC
listens on port `7545`. Published ports bind to `127.0.0.1` by default.

Compose starts PostgreSQL and Ganache, runs migrations, and starts the
Rust indexer and API. The frontend waits for the API to become ready.
Configuration is optional. See [the environment variables](.env.example)
to change ports or the indexed range.

## Follow a transaction

Press <kbd>/</kbd> to search for a block, address, token or transaction.
For a reproducible example, run the following command after `make fixtures`.
It uses `jq` to find a transaction in your local fixture manifest.

```bash
jq -r '.scenarios.nested.transactions[] | select(.note | startswith("inner success, outer revert")) | .hash' .runtime/fixtures.json
```

Paste the hash into the [test dashboard](http://localhost:3001). Open
**Internal calls** and compare the two rows.

![The outer call reverted. Its child succeeded, but the explorer marks its effects as rolled back.](docs/screenshots/transaction.png)

- **`root/0`** finished successfully. The trace records `frame_success = true`.
- **`root`** reverted after the child returned. The child's changes were rolled
  back, so its trace records `committed_effect = false`.

Expand either call to inspect its input, output, gas and error. The
**State** tab appears when the node supplies usable prestate data.
See [execution trace coverage](docs/coverage.md#execution-traces) for the
distinction between a missing trace and a transaction with no internal calls.

### Check what the node supports

![Data coverage through block 66 and a breakdown of 26 node checks into 14 supported, 7 unsupported and 5 unknown](docs/screenshots/coverage.png)

**Data coverage** shows how far the indexer has processed each kind of data.
**Node capabilities** counts RPC method and variant pairs. Expand a status
to see the methods it includes. An **Unknown** check can mean the probe
lacked a sample transaction. **Unsupported** means the node reported a
limitation. **Full status** opens the [individual probe results](http://localhost:3001/status#node-capabilities)
with their timestamps and explanations.

### Explore blocks and tokens

| [Block details](docs/screenshots/block.png) | [Token supply and holders](docs/screenshots/token.png) |
| --- | --- |
| ![Block header, gas usage, base fee, burnt fees and tips](docs/screenshots/block.png) | ![FX18 supply at its detection block and six holders derived from transfer logs](docs/screenshots/token.png) |
| Compare gas usage with the block limit and inspect the fee breakdown. | Check when supply was read. Export holder balances derived from indexed transfers as CSV. |

## Connect a node

Use one of the following configurations instead of the default stack. The
default, external and mainnet configurations share frontend port `3000`
unless you override it.

| Network | Frontend | API | RPC |
| --- | --- | --- | --- |
| Local Ganache | 3000 | 8080 | 7545 |
| Ganache with test fixtures | 3001 | 8081 | 7546 |
| External node | 3000 | 8080 | `EXTERNAL_RPC_URL` |
| Ethereum mainnet demo | 3000 | 8082 | `MAINNET_RPC_URL` or the configured public endpoint |
| Prague devnet with Anvil | 3004 | 8084 | 8547 |

### Existing JSON-RPC node

```bash
EXTERNAL_RPC_URL=http://host.docker.internal:7545 \
  docker compose -f docker-compose.external.yml up --build -d
```

Choose an address the containers can reach. Inside a container,
`localhost` refers to that container. On Linux, a host service bound only
to loopback may require a relay or host networking. Keep fixture and reorg
tests on the isolated test chain.

### Ethereum mainnet demo

```bash
START_BLOCK=99000 END_BLOCK=100000 \
  docker compose -f docker-compose.mainnet.yml up --build -d
```

The explicit bounds keep the demo at 1,001 blocks even if a local `.env`
sets `START_BLOCK=0`. A complete backfill here covers only that range.
Full mainnet history remains unverified. Read the [mainnet guide](docs/mainnet.md)
for archive requirements and public RPC limits.

### Prague devnet

```bash
docker compose -f docker-compose.pos.yml up --build -d
```

Anvil mines one block per second from genesis. This profile runs the
execution layer only. The [recorded devnet run](docs/pos.md) shows a type-4
transaction, delegation decoding and RPC capability results.

## What the explorer decodes

| Area | Coverage |
| --- | --- |
| Blocks | Headers, roots, bloom, extra data, blob gas fields and withdrawals |
| Transactions | Legacy and typed transactions, blob fields, EIP-7702 authorizations and fees calculated as `gasUsed × effectiveGasPrice` |
| Internal calls | Nested `CALL`, `STATICCALL`, `DELEGATECALL`, `CALLCODE`, `CREATE` and `CREATE2` frames reconstructed from opcode traces |
| Tokens | ERC-20, ERC-721, ERC-1155, ERC-165, ERC-2309 ranges, ERC-2612, ERC-4626, wrapped native assets and CSV exports |
| ERC-4337 | User operations linked to bundle transactions for registered EntryPoints |
| Contracts | Creation, runtime bytecode comparison, proxy detection and implementation ABI when available |
| Reverts | `Error(string)`, `Panic(uint256)` and custom errors when the ABI is available |

Ganache v7.7.3 can return opcode logs when asked for a call tracer.
Trace Explorer reconstructs frames from those logs and marks incomplete
traces. A public RPC may lack historical receipts or tracing methods.
Holder counts depend on indexed transfers. Fiat prices, market caps, MEV
classification and beacon-chain finality are outside the current coverage.

## Architecture

```mermaid
flowchart LR
    Browser --> Web["Next.js"]
    Web -->|HTTP and SSE| API["Axum API"]
    API -->|Reads| DB[(PostgreSQL)]
    API -->|On demand| Node["EVM node"]
    Indexer["Rust indexer"] -->|Writes| DB
    Indexer -->|JSON-RPC| Node
```

The indexer stores canonical blocks and receipts first. Workers process
trace, token and metadata jobs independently. The API exposes progress for
each kind of data. The browser talks only to Next.js. See the
[architecture guide](docs/architecture.md) and [HTTP API](docs/api.md).

<details>
<summary><strong>Storage, migrations and upgrades</strong></summary>

- Hashes and addresses use length-checked `bytea`. EVM amounts use
  `NUMERIC(78,0)` and travel as decimal strings in JSON.
- [Migration 0002](migrations/0002_labels.sql) adds curated address labels
  with source references.
- [Migration 0003](migrations/0003_storage.sql) partitions blocks,
  transactions and logs by height. The migration runner enables LZ4
  compression for eligible values.
- A partial unique index permits one canonical block per height and chain
  instance. [Migration 0004](migrations/0004_orphaned_at.sql) records when
  blocks leave the canonical chain. [Cleanup](docs/architecture.md#canonical-chain-and-reorgs)
  defaults to a dry run.
- [Migration 0005](migrations/0005_job_indexes.sql) adds partial indexes
  for pending and incomplete jobs. It leaves historical trace frames unchanged.

To replace frames produced by the old operand decoder, re-index the affected
range against a trace-capable node in a separate database. Use a separate
Compose project name and unused host ports. Keep the original database
until you have compared the results.

</details>

## Verification

[CI](.github/workflows/ci.yml) covers the Rust tests, Clippy, web lint,
production build, TypeScript, fixture artifacts, selected Compose files
and Python tests for the performance checks. Run the following separately
against the populated test stack after `make verify`.

```bash
(cd web && npm ci && npx playwright install chromium)
make itest
make e2e
make perf-gate
```

`make itest` changes the test chain through snapshots and reverts.
`make verify` compares runtime bytecode and imports available source and
compiler settings. It does not recompile the contracts. Check its per-contract
results for missing or unmatched artifacts. The performance checks use
Python 3 and Playwright. See [budgets and recorded results](docs/performance.md).

## Project guide

| Source | Purpose |
| --- | --- |
| [Core](crates/core) · [Indexer](crates/indexer) · [API](crates/api) | RPC access, trace decoding, backfill, live indexing and HTTP endpoints |
| [Migrations](migrations) · [Migration runner](crates/migrate) · [Cleanup](crates/cleanup) | PostgreSQL schema and orphan retention |
| [Fixtures](crates/fixtures) · [Contracts](fixtures) · [Integration tests](crates/itest) · [Benchmarks](crates/bench) | Reproducible scenarios, checks and performance measurements |
| [Frontend](web/README.md) | Next.js development, routes, tests and deployment |

Read the [coverage guide](docs/coverage.md), [acceptance matrix](docs/acceptance.md),
[known limitations](docs/limitations.md) and [roadmap](docs/roadmap.md)
for the status of each feature.

## License

[MIT](LICENSE)
