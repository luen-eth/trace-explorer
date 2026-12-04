# EVM Explorer

A read-only EVM block explorer: a Rust indexer and API over PostgreSQL, with a
Next.js frontend, running entirely in Docker against Ganache.

Highlights:

* canonical chain indexing with real reorg detection and rollback of every
  derived row (balances, approvals, ownership, creations, traces, caches);
* internal calls rebuilt from `debug_traceTransaction` structLogs, because
  Ganache answers with structLogs even when `callTracer` is requested;
* ERC-20, ERC-721, ERC-1155, ERC-165, ERC-2309, ERC-2612, ERC-4626,
  wrapped-native and (verified) ERC-4337 decoding;
* exact `uint256` arithmetic end to end: `NUMERIC(78,0)` in PostgreSQL and
  decimal strings in JSON, never `f64` or JavaScript `Number`;
* an explicit capability and coverage model: what the node cannot do is shown
  as unsupported instead of being guessed.

## Quick start

```bash
cp .env.example .env          # optional: defaults already work
docker compose up --build -d
```

Then open <http://localhost:3000>. The API is on <http://localhost:8080/api/v1/status>.

The stack contains `postgres`, `migrate`, `ganache`, `backend`, `indexer` and
`frontend`. Migrations must finish before the backend and the indexer start;
the frontend waits for the backend to be healthy. All published ports are
bound to `127.0.0.1`.

## Ethereum mainnet demo

```bash
docker compose -f docker-compose.mainnet.yml up --build -d
# http://localhost:3000  API: http://localhost:8082/api/v1/status
```

By default it indexes blocks 99 000 → 100 000 on a public RPC and stops at
100 000 (`sync.mode = complete`); the historical gap is labelled. The full
history run is `START_BLOCK=0 END_BLOCK=` with an archive endpoint. What the
public node could and could not do is measured in `docs/mainnet.md`.

## Connect to an existing node

```bash
EXTERNAL_RPC_URL=http://host.docker.internal:7545 \
  docker compose -f docker-compose.external.yml up --build -d
```

Note: inside a container `localhost` is the container itself. On Linux, a
Ganache process bound to `127.0.0.1` (the default) is **not** reachable through
`host.docker.internal`, because the host-gateway address is the Docker bridge,
not loopback. Either start the node with `--server.host 0.0.0.0`, or run a
relay on the host, or use the host network for the Rust services. The explorer
never resets or writes to that node.

If your Ganache already uses port 7545 on the host, do not stop it: use the
external compose file above, or set `GANACHE_PORT` to a free port for the
local stack.

## Commands

| command | what it does |
| --- | --- |
| `make up` | build and start the full local stack |
| `make down` | stop it, keeping the PostgreSQL and Ganache volumes |
| `make logs` | follow every service |
| `make config-check` | validate `docker-compose.yml` |
| `make config-check-external` | validate `docker-compose.external.yml` |
| `make config-check-test` | validate `docker-compose.test.yml` |
| `make artifacts` | recompile the Solidity fixtures with the pinned solc image |
| `make test` | `cargo test --workspace` inside the Rust image |
| `make up-test` | start the isolated test stack (own project, volumes, Ganache) |
| `make fixtures` | deploy the fixture contracts and run every scenario |
| `make stress` | add extra transaction load |
| `make itest` | run the integration checks against the test stack |
| `make e2e` | Playwright against the test frontend |
| `make bench` | repeatable read/write benchmarks |

Everything runs in Docker; the host does not need Rust, Node.js or PostgreSQL.

## Layout

```
crates/core       RPC, types, decoding, traces, database access
crates/api        Axum HTTP/JSON + SSE
crates/indexer    backfill/live loop, trace and token workers
crates/migrate    migration runner (a compose service)
crates/fixtures   fixture contracts deployment and scenarios
crates/itest      integration checks against the real test stack
crates/bench      benchmarks
migrations        PostgreSQL schema
fixtures/         Solidity sources and compiled artifacts
web               Next.js frontend
docs              architecture, coverage, acceptance, performance, limitations
```

## Backup and re-index

* Backup: `docker compose exec postgres pg_dump -U explorer explorer > backup.sql`
  (or copy the `pgdata` volume). Ganache data lives in the `ganache-data` volume.
* Re-index from a chosen block: set `START_BLOCK` and restart the indexer:
  `START_BLOCK=1000 docker compose up -d indexer`. The checkpoint is kept, so
  a lower `START_BLOCK` only backfills the gap; a full rebuild needs the
  database volume removed, which is a deliberate, destructive action.
* A node reset with the same genesis is detected at startup: the stored
  checkpoint is verified against the node, and the explorer starts a new epoch
  instance instead of serving stale blocks.

## Troubleshooting

| symptom | cause | fix |
| --- | --- | --- |
| backend not ready | migrations have not finished | `docker compose logs migrate` |
| indexer logs "cannot read the node head" | wrong `RPC_HTTP_URL` | check the URL from inside the network |
| `connection refused` in external mode | node bound to `127.0.0.1` | see "Connect to an existing node" |
| trace pages say "unsupported" | the node has no `debug_traceTransaction` | this is a node limitation, shown honestly |
| port already in use | an existing Ganache or other process | set `GANACHE_PORT`/`API_PORT`/`FRONTEND_PORT`, never kill the other process |

## Evidence

* `docs/acceptance.md` — every requirement with status and evidence path.
* `docs/performance.md` — measured numbers, environment and dataset.
* `docs/coverage.md` — what is decoded at which level.
* `docs/limitations.md` — measured limitations.
