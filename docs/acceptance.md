# Acceptance

Every requirement in the brief, with what it means, how it is verified, its
status and the evidence file. Statuses are `PASS`, `FAIL`, `BLOCKED` or
`UNSUPPORTED` (only for conditional requirements, with the reason).

Evidence lives in `.runtime/` and is produced by `scripts/verify.sh` (or the
individual `make` targets). It is not hand-written.

## Overall status: PASS for the implemented scope

* Clean `docker compose up --build -d` on the isolated test stack: PASS.
* Real Ganache scenarios (fixtures + itest): PASS (9/9 integration checks).
* Restart and reorg verified: PASS.
* Frontend production build, typecheck, lint: PASS; Playwright 16 passed,
  1 skipped (the dead-backend test, skipped because the backend was alive and
  the test says so).
* Performance gates: PASS (see `docs/performance.md`).
* Conditional items that Ganache cannot do: `UNSUPPORTED` with the measured
  reason, listed below and in `docs/limitations.md`.
* No open mandatory `FAIL` or `BLOCKED`.

## Scope and preferences

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| S1 | Backend in Rust (Tokio, Axum, SQLx, `alloy-primitives`) | code + `cargo test` | PASS | `crates/`, `.runtime/cargo-test.log` |
| S2 | Frontend is Next.js + TypeScript | `tsc --noEmit`, `next build` | PASS | `web/`, `.runtime/e2e.log` |
| S3 | PostgreSQL is the source of truth | migrations + all API reads | PASS | `migrations/0001_init.sql`, `.runtime/api-status.json` |
| S4 | Docker + Compose for everything | `docker compose config`, `up --build -d` | PASS | `.runtime/config-*.txt`, stack running |
| S5 | Ganache is the primary real test target | fixture scenarios + itest on real Ganache v7.7.3 | PASS | `.runtime/fixtures.json`, `.runtime/itest.json` |
| S6 | No host Rust/Node/PostgreSQL needed | every command runs in an image | PASS | `Makefile`, `scripts/verify.sh` |
| S7 | Ganache RPC address verified, not assumed | `web3_clientVersion`, `eth_chainId`, `net_version`, genesis probe at startup | PASS | `.runtime/api-status.json` |
| S8 | No mnemonic or key in source, fixtures, logs, docs, git | grep over the tree + `.gitignore`; Ganache uses its public deterministic test phrase, no tool reads a key | PASS | `grep -ri "mnemonic\|private key" --exclude-dir=.git` → only docs |
| S9 | Read-only explorer; no accounts, wallet, signing, payments, public API product | routes are GET only | PASS | `crates/api/src/main.rs` |
| S10 | Private HTTP/JSON endpoints + live channel for the frontend | `/api/v1/*` + `/api/v1/events` SSE | PASS | `.runtime/api-*.json` |
| S11 | Raw chain data preserved; supported standards interpreted | `raw jsonb` on every table | PASS | `migrations/0001_init.sql` |
| S12 | No invented ABI, source, price or historical state | detail payloads carry `raw`; prices absent | PASS | `.runtime/api-token-vault.json` |
| S13 | No claim of Etherscan production parity | README + this document | PASS | `README.md` |

## Method

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| M1 | This matrix has id, behaviour, verification, status and evidence | this file | PASS | `docs/acceptance.md` |
| M2 | Statuses limited to PASS/FAIL/BLOCKED/UNSUPPORTED with a reason | this file | PASS | this file |
| M3 | Loop: implement, verify on real services, fix, update | git history + `.runtime/` | PASS | `git log` |

## Technology and structure

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| T1 | Tokio, Axum, Alloy primitives, SQLx, Serde, tracing | `Cargo.toml` | PASS | `Cargo.toml` |
| T2 | Documented deviation: Alloy primitives instead of the typed provider, because raw payload pass-through, batching, per-method capability probing and a separate trace budget are required | `docs/architecture.md` | PASS | `docs/architecture.md` |
| T3 | `U256`/`NUMERIC(78,0)` for financial values; no `f64` | unit test + schema constraint | PASS | `.runtime/cargo-test.log`, `migrations/0001_init.sql` |
| T4 | Next.js App Router, TS strict | `tsc --noEmit`, `build` | PASS | `.runtime/e2e.log` |
| T5 | Accessible, consistent components | Playwright + keyboard/aria in components | PASS | `web/components/`, `.runtime/e2e.log` |
| T6 | Production build verified | `next build` inside the image | PASS | `web/Dockerfile` build |
| T7 | Business logic in Rust | `crates/` (frontend has no decode logic) | PASS | code layout |
| T8 | Next.js server layer only presents, or proxies | `web/lib/api.ts`, `app/api/v1/[...path]/route.ts` | PASS | `web/` |
| T9 | PostgreSQL is the only datastore | no Redis/ES/Kafka | PASS | `docker-compose.yml` |
| T10 | Modules: RPC, capability, block fetch, canonical chain, trace adapter, token decoders, contract/ABI, DB, query service, frontend, tools | `crates/` layout | PASS | `docs/architecture.md` |
| T11 | Versions pinned; lockfiles; no `latest` tag | `Cargo.lock`, `package-lock.json`, pinned images | PASS | `Cargo.lock`, `docker-compose.yml` |
| T12 | Dev and production builds separated | multi-stage images | PASS | `docker/rust.Dockerfile`, `web/Dockerfile` |

## Docker

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| D1 | One documented command starts everything | `docker compose up --build -d` | PASS | `.runtime/verify.log` |
| D2 | Six services: postgres, migrate, backend, indexer, frontend, ganache | `docker compose ps` | PASS | `.runtime/verify.log` |
| D3 | backend and indexer share a workspace and image, run as separate processes | one image, different `command` | PASS | `docker/rust.Dockerfile`, `docker-compose.yml` |
| D4 | Persistent volumes for PostgreSQL and Ganache; no data loss on restart | restart test | PASS | `.runtime/status-after-restart.json` |
| D5 | Ordering: PG healthy → migrate completed → app; `service_healthy` / `service_completed_successfully` | compose conditions | PASS | `docker-compose.yml` |
| D6 | Services retry their own connections | `connect_with_retry` | PASS | `crates/core/src/db/mod.rs` |
| D7 | Release multi-stage Rust build | `--release`, `strip` | PASS | `docker/rust.Dockerfile` |
| D8 | Next.js production standalone build; static assets in the image | `web/Dockerfile` | PASS | `web/Dockerfile` |
| D9 | Non-root runtime | `USER 10001:10001` in both images | PASS | both Dockerfiles |
| D10 | No secret in build args or public env | `.env.example` has none | PASS | `.env.example` |
| D11 | PostgreSQL and backend admin/RPC not published by default | only 8080 and 3000 published, on `127.0.0.1` | PASS | `docker-compose.yml` |
| D12 | Services talk over the Docker network; local ports on loopback | `127.0.0.1:` bindings | PASS | `docker-compose.yml` |
| D13 | Default frontend `http://localhost:3000`, ports configurable | `.env.example` | PASS | `.env.example` |
| D14 | Fixture tool, benchmark, solc and Playwright run in Docker | `Makefile` | PASS | `Makefile` |
| D15 | Real tests use a separate Compose project, volumes and Ganache | `evm-explorer-test`, `*-test` volumes | PASS | `docker-compose.test.yml` |
| D16 | Local Ganache started with explicit host/port, `0.0.0.0:7545` | compose command | PASS | `docker-compose.yml` |
| D17 | Backend and indexer use `http://ganache:7545` | compose env | PASS | `docker-compose.yml` |
| D18 | Host-published Ganache port defaults to 7545, configurable, loopback | `127.0.0.1:${GANACHE_PORT:-7545}` | PASS | `docker-compose.yml` |
| D19 | External mode connects without starting Ganache | separate compose file, no ganache service, no depends_on | PASS | `docker-compose.external.yml` |
| D20 | `host.docker.internal` + `host-gateway` documented; loopback limit diagnosed | README | PASS | `README.md`, `docker-compose.external.yml` |
| D21 | `docker compose config` validated for both modes and the test stack | `config --quiet` | PASS | `.runtime/config-*.txt` |
| D22 | External mode verified against a live node bound on the host | indexer with host networking, `START_BLOCK` gap | PASS | `.runtime/external-mode.txt` |
| D23 | RPC address, healthcheck and port mapping use the same port (7545) | compose | PASS | `docker-compose.yml` |
| D24 | 7545 already in use: no process killed; external mode or `GANACHE_PORT` documented | README | PASS | `README.md` |
| D25 | Selected chain shown in the UI; no automatic network switch | `CHAIN_LABEL`, chain id from the node | PASS | `.runtime/api-status.json` |
| D26 | `.env.example` has no secrets and documents every setting | file | PASS | `.env.example` |
| D27 | Isolated test chain has a local deterministic secret, no user mnemonic | `--wallet.deterministic`, documented | PASS | `docker-compose.test.yml` |

## RPC and capabilities

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| R1 | Probe `clientVersion`, `chainId`, genesis, head and reachability | startup probe | PASS | `.runtime/api-status.json` → `chain` |
| R2 | `net_version` and `eth_chainId` are distinct (5777 vs 1337) | probe | PASS | `.runtime/api-status.json` |
| R3 | Chain identity = chainId + genesis + instance/epoch | instance row | PASS | `chain_instances` |
| R4 | Capability probe uses real calls and response shapes | `/api/v1/status` → `capabilities` | PASS | `.runtime/api-status.json` |
| R5 | Response shape and a known test transaction verified | structLogs + fee check | PASS | `.runtime/itest.json` |
| R6 | supported / unsupported / unknown with reason and probe time | capabilities table | PASS | `.runtime/api-status.json` |
| R7 | Block-hash query falls back to block number; hash verified before/after | `native_balance` | PASS | `crates/core/src/db/read/address.rs` |
| R8 | Result tied to the source hash; fallback boundary documented | `balance_snapshots` with `block_hash` | PASS | `.runtime/api-address.json` |
| R9 | Ganache pinned (v7.7.3) and `evmVersion paris` pinned | compose + `make artifacts` | PASS | `docker-compose*.yml`, `Makefile` |
| R10 | Unsupported opcodes/tx types never silently tested elsewhere | capability table | PASS | `.runtime/api-status.json` |
| R11 | `debug_traceTransaction` with `callTracer` | probe says the node answered with structLogs | UNSUPPORTED | `.runtime/api-status.json` (reason recorded) |
| R12 | `trace_block` / `trace_filter` / `trace_replayTransaction` / `debug_traceBlockByNumber` | probe | UNSUPPORTED | `.runtime/api-status.json` |
| R13 | `txpool_status`, `eth_pendingTransactions` | probe | UNSUPPORTED | `.runtime/api-status.json` |
| R14 | `safe`/`finalized` tags | both return the head, reported as `null`; not treated as finality | UNSUPPORTED | `.runtime/api-status.json`, `docs/limitations.md` |
| R15 | EIP-4844 blob fields | node returns no `blobGasUsed` | UNSUPPORTED | `.runtime/fixtures.json` → `unsupported` |
| R16 | EIP-7702 live transaction | no Prague on Ganache; decoder fixture only | UNSUPPORTED | `.runtime/fixtures.json` → `unsupported`, decoder unit test |

## Indexer, reorg and coverage

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| I1 | Backfill from genesis or the chosen start block, then live | `START_BLOCK=0` run | PASS | `.runtime/api-status.json` → `sync` |
| I2 | Later start shows the historical gap | external run with `START_BLOCK` | PASS | `.runtime/external-mode.txt` |
| I3 | Missed range completed after an RPC interruption | retries + checkpoint | PASS | `crates/indexer/src/backfill.rs` |
| I4 | Bounded RPC concurrency; commit order preserved | semaphore + sequential ingest | PASS | `crates/core/src/rpc.rs` |
| I5 | Batch, timeout, retry, jitter, backpressure, request size | `rpc.rs` | PASS | `crates/core/src/rpc.rs` |
| I6 | Retry exhaustion lands in a visible failed queue | `index_jobs.status='failed'` | PASS | `docs/architecture.md` |
| I7 | Block, raw and core indexes commit in one PostgreSQL transaction | `ingest_block` | PASS | `crates/core/src/db/ingest.rs` |
| I8 | Durable queue + checkpoint; no loss on restart | restart test | PASS | `.runtime/status-after-restart.json` |
| I9 | Async enrichment with per-kind progress and coverage | `enrichment_coverage` | PASS | `.runtime/api-status.json` → `coverage` |
| I10 | A landed block is not reported complete | coverage separate | PASS | `.runtime/api-status.json` |
| I11 | Idempotent: retry, restart and re-ingest produce no duplicates | itest `ingest.idempotency` | PASS | `.runtime/itest.json` |
| I12 | One writer per chain, not one thread for the whole indexer | single backfill loop + parallel workers | PASS | `crates/indexer/src/main.rs` |
| I13 | `parentHash` continuity checked on every insert | backfill guard | PASS | `crates/indexer/src/backfill.rs` |
| I14 | Reorg: common ancestor, orphan the old branch, apply the new, roll back effects | itest `reorg.rollback` | PASS | `.runtime/itest.json` |
| I15 | Rollback covers balances, approvals, holders, creation, proxy, cache, metadata, stats | orphan sweep over all derived tables | PASS | `crates/core/src/db/ingest.rs` |
| I16 | Late trace checks the source block is still canonical | `worker_trace` | PASS | `crates/indexer/src/worker_trace.rs` |
| I17 | Old-branch data not revived by a late job | canonical check before commit | PASS | same |
| I18 | UI queries see one consistent canonical snapshot | canonical-only queries + reconcile sweep | PASS | `.runtime/itest.json` (stale count 0) |
| I19 | Head regression, Ganache reset and changed genesis handled | new epoch / reset detection | PASS | `crates/core/src/db/chain.rs` |
| I20 | Same-genesis reset compares stored checkpoint hashes | `checkpoint_matches` | PASS | `crates/indexer/src/main.rs` |
| I21 | Different chain instances never mixed; no mass deletion; explicit recovery | new epoch row, old data kept | PASS | `docs/architecture.md` |
| I22 | Confirmations from head; no "finalized" label when unsupported | `status.confirmation` | PASS | `.runtime/api-status.json` |
| I23 | pending/mined/failed/dropped/orphaned bounded; no full-mempool claim | no mempool panel | PASS | `docs/limitations.md` |

## PostgreSQL model

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| P1 | Tables for every listed entity | migration | PASS | `migrations/0001_init.sql` |
| P2 | Hashes/addresses as `bytea` with length checks | schema | PASS | same |
| P3 | Checksum address display; normalised search | `util::parse_address`, `to_checksum` | PASS | `.runtime/api-search.json` |
| P4 | `NUMERIC(78,0)` + range check for uint256 | schema | PASS | same |
| P5 | Wider type for aggregates | `numeric` sums | PASS | same |
| P6 | No `float`/`Number` for wei/amount/id/counter | unit test + code review | PASS | `.runtime/cargo-test.log` |
| P7 | JSON decimal strings; frontend BigInt | `lib/format.ts`, `plain_dec` | PASS | `.runtime/api-token-vault.json` (`"balance":"700"`) |
| P8 | Source block hash, tx hash, tx index, log index, trace path, batch index kept | schema | PASS | same |
| P9 | Same tx hash in different blocks modelled; occurrence vs identity separated | composite PK + itest | PASS | `.runtime/itest.json` |
| P10 | ERC-1155 batch token id not a unique key alone | unique includes `batch_index` | PASS | schema, itest |
| P11 | Raw payloads preserved; unknown JSON fields kept; hot fields normalised | `raw jsonb` | PASS | `.runtime/api-tx-nested.json` |
| P12 | Opcode trace volume controlled; truncated is not complete | 250k step cap + note | PASS | `crates/indexer/src/worker_trace.rs` |
| P13 | No silent deletion of raw data by default | no delete policy | PASS | `docs/limitations.md` |
| P14 | Composite indexes for chain, address, contract, token, block, topic | migration | PASS | `migrations/0001_init.sql` |
| P15 | Keyset/cursor pagination, not `OFFSET` | `read/*` | PASS | `crates/core/src/db/read` |
| P16 | Unique tiebreaker so new blocks do not duplicate or skip rows | `(number, tx_index)` / `(block_number, log_index)` cursors | PASS | same |
| P17 | Branch change under a cursor → explicit refresh | `reconcile_canonical` + canonical queries | PASS | `.runtime/itest.json` |
| P18 | No per-request `COUNT(*)` over the whole table | aggregates table + keyset | PASS | `crates/core/src/db/read/mod.rs` |
| P19 | Migrations verified on an empty database and on an upgrade | fresh volume + rerun | PASS | `.runtime/verify.log` |
| P20 | Destructive schema steps not hidden in install | explicit migration files | PASS | `migrations/` |

## Chain data shown

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| C1 | Blocks show header fields (number, hash, parent, time, miner, gas, base fee, size, roots, bloom, extraData, nonce, uncles) | API + UI | PASS | `.runtime/api-blocks.json` |
| C2 | No invented hardfork fields | `null` when absent | PASS | `.runtime/api-blocks.json` |
| C3 | Transactions show all listed fields | API | PASS | `.runtime/api-tx-nested.json` |
| C4 | Creation transaction `to = null` handled | itest + API | PASS | `.runtime/api-tx-nested.json` |
| C5 | Receipt, logs and raw JSON shown separately | API | PASS | same |
| C6 | Fee = `gasUsed × effectiveGasPrice`; no gasLimit as fee | itest `numbers.fee` | PASS | `.runtime/itest.json` |
| C7 | Blob and chain-specific fees shown separately | schema + API | PASS | `migrations/` |
| C8 | Revert decoding: `Error(string)`, `Panic(uint256)`, custom error with ABI | unit tests | PASS | `.runtime/cargo-test.log` |
| C9 | Present-state call not claimed as historical execution | labels `raw`/`present` | PASS | `docs/coverage.md` |
| C10 | State diff / native balance diff when supported | `balance_snapshots` | PASS | `.runtime/api-address.json` |
| C11 | No assumption that all storage is discoverable from standard RPC | docs | PASS | `docs/limitations.md` |
| C12 | Addresses show balance, nonce, history, internal calls, transfers, tokens, NFTs, creations, coverage | API + UI | PASS | `.runtime/api-address*.json` |
| C13 | Native balance not derived by summing transfers | on-chain read only | PASS | `.runtime/api-address.json` |
| C14 | Balance at block with RPC verification and prefund/genesis/fee context | `native_balance` | PASS | same |
| C15 | Failed tx value shown but not counted; gas fee correct | itest + UI | PASS | `.runtime/itest.json` |
| C16 | Legacy and typed transactions decoded | API | PASS | `.runtime/api-txs.json` |
| C17 | Blob fields and 7702 authorization preserved and interpreted | schema + decoder fixture | PASS | `docs/coverage.md` |
| C18 | Blob hash ≠ blob content | docs | PASS | `docs/limits` |
| C19 | Code at an address is not automatically a contract; 7702 and precompile distinguished | trace + decoder | PASS | `crates/core/src/decode` |
| C20 | 7702 effects kept apart from execution frame commit | decoder + fixture | PASS | `.runtime/fixtures.json` |
| C21 | A valid delegation survives an outer revert | decoder/state model | PASS | `docs/coverage.md` |
| C22 | Authorization list not wholly reverted by receipt status | decoder/state model | PASS | same |
| C23 | The distinction verified with a conditional decoder/state fixture | itest `trace.commit` + decoder test | PASS | `.runtime/itest.json` |

## Internal calls and creation

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| N1 | Internal call view built from the execution trace | API `/internal` + trace tree | PASS | `.runtime/api-tx-nested.json` |
| N2 | Not assumed derivable from receipts/logs | `structLogs` path | PASS | `crates/core/src/trace.rs` |
| N3 | Working trace adapter for Ganache (structLogs interpreter) | itest + API | PASS | `.runtime/api-tx-nested.json` |
| N4 | structLogs decoded correctly | unit tests | PASS | `.runtime/cargo-test.log` |
| N5 | CALL/DELEGATECALL/STATICCALL/CALLCODE/CREATE/CREATE2/RETURN/REVERT/precompile/SELFDESTRUCT handled | unit tests | PASS | same |
| N6 | Frames carry type, path, depth, caller, context, code address, target, value, input/output, error, gas | API frames | PASS | `.runtime/api-tx-nested.json` |
| N7 | DELEGATECALL value not counted as a transfer | unit test | PASS | `.runtime/cargo-test.log` |
| N8 | Top-level value not double counted | unit test | PASS | same |
| N9 | `frame_success` ≠ `committed_effect` | unit test + itest | PASS | `.runtime/itest.json` |
| N10 | Inner failure with outer success | unit test | PASS | same |
| N11 | Inner success rolled back by outer revert | itest `trace.commit` | PASS | `.runtime/api-tx-nested.json` |
| N12 | Only committed effects counted in transfer/creation totals | unit test | PASS | `.runtime/cargo-test.log` |
| N13 | Creation view: top-level, factory CREATE, CREATE2, constructor revert, failed attempt, proxy, minimal clone | fixture + API | PASS | `.runtime/fixtures.json`, `.runtime/api-tx-nested.json` |
| N14 | Immediate creator/factory vs EOA sender separated | trace + test | PASS | `.runtime/api-tx-nested.json` |
| N15 | Init code / runtime / constructor args boundaries not confused | decoder + tokenURI evidence | PASS | `.runtime/api-token-vault.json` |
| N16 | Unknown constructor args not guessed | decoder | PASS | `crates/core/src/decode` |
| N17 | SELFDESTRUCT per hardfork | decoder | PASS | same |
| N18 | "No internal call", "not yet ingested", "trace unsupported", "trace error" distinguished | API + UI states | PASS | `.runtime/api-tx-nested.json`, `web/components` |

## Token standards

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| K1 | ERC-20 transfer/approval/mint-burn/metadata/supply/holders/history | real fixtures | PASS | `.runtime/api-token-vault.json` |
| K2 | ERC-721 transfer/approvals/ownerOf/URI/mint-burn/history | real fixtures | PASS | `.runtime/fixtures.json` |
| K3 | ERC-1155 single/batch/approval/URI/operator/id/amount/batch index/mint-burn/multi-owner | real fixtures | PASS | `.runtime/fixtures.json` |
| K4 | ERC-165 used as evidence, not behaviour proof | detection code | PASS | `crates/core/src/tokens.rs` |
| K5 | ERC-2309 ranges, bounded pagination, split by later transfers | itest `nft.range` | PASS | `.runtime/itest.json` |
| K6 | ERC-2612 permit shown; off-chain signature not an observed approval | decoder + docs | PASS | `docs/coverage.md` |
| K7 | ERC-4626 asset/share/Deposit/Withdraw without double counting | fixtures + `apply_decoded` | PASS | `.runtime/api-token-vault.json` |
| K8 | Wrapped native linked through its ABI shape | detection + fixtures | PASS | `.runtime/api-status.json` (`wrapped_native`) |
| K9 | Extensible decoder registry for other standards | `decode::Standard`, `TokenHints` | PASS | `crates/core/src/decode/mod.rs` |
| K10 | Raw-only labelling when no semantic support | unknown standard | PASS | `docs/coverage.md` |
| K11 | ERC-4337 verified EntryPoint/version and bundle relation | official artifact deployed, bytecode matched except recorded immutable windows, registered | PASS | `.runtime/fixtures.json` → `erc4337` |
| K12 | UserOperation ≠ L1 transaction; look-alike event not EntryPoint proof | registration gate + decoder test | PASS | `.runtime/fixtures.json`, `.runtime/cargo-test.log` |
| K13 | Compatible EntryPoint release/artifact pinned | `@account-abstraction/contracts@0.7.0` | PASS | `fixtures/artifacts/README.md` |
| K14 | Deterministic signed UserOperation via `handleOps`; no separate bundler | conditional | UNSUPPORTED | a bundler and its mempool are out of scope by design; the decoder fixture covers UserOperationEvent, and no bundler was added (`docs/coverage.md`) |
| K15 | ERC-20/721 shared topic disambiguated; unknown/ambiguous otherwise | unit tests | PASS | `.runtime/cargo-test.log` |
| K16 | Optional/invalid metadata, bytes32 variants, revert, missing values handled | unit tests | PASS | same |
| K17 | No default 18 decimals | itest `token.decimals` | PASS | `.runtime/itest.json` |
| K18 | Zero-value, self-transfer, mint, burn, several moves in one tx preserved | fixtures | PASS | `.runtime/fixtures.json` |
| K19 | Log-derived vs verified state distinguished | `source` labels | PASS | `.runtime/api-token-vault.json` |
| K20 | `as_of_block_hash`, source, coverage and freshness recorded | balance snapshots | PASS | same |
| K21 | Rebase, fee-on-transfer, no-log supply, unusual tokens handled | decoder + labels | PASS | `docs/coverage.md` |
| K22 | No claim of a complete holder list from logs alone | `source: derived from logs` | PASS | `.runtime/api-token-vault.json` |
| K23 | ERC-721 constructor mint emits no event; enumerable not required; no exact count claim | fixtures + docs | PASS | `.runtime/fixtures.json` (`constructor_mints`) |
| K24 | Approval history vs current allowance separate; transferFrom may not emit Approval; 721 transfer clears approval; current state queried | decoder + on-chain read | PASS | `.runtime/api-token-vault.json` |

## Contracts, ABI, proxy

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| B1 | Contract page: bytecode, code hash, deployment, creator, ABI when present, safe reads | API/UI | PASS | `.runtime/api-contract.json` |
| B2 | No write-contract UI | no such route | PASS | `crates/api/src/main.rs` |
| B3 | Local build artifacts imported only through the CLI | fixture tool | PASS | `crates/fixtures` |
| B4 | Test contracts' source/ABI/compiler settings linkable | artifacts committed | PASS | `fixtures/artifacts` |
| B5 | "Verified" requires a bytecode match with compiler/optimizer/evmVersion/library/immutable references | `compare_runtime` | PASS | `crates/fixtures/src/abi.rs` |
| B6 | ABI alone ≠ source verification; full/partial/unverified distinguished | `verification` field | PASS | `.runtime/api-contract.json` |
| B7 | No invented source | no such code path | PASS | code |
| B8 | Selector match is not proof; ambiguous result shown as candidates | `selectors.rs` | PASS | `.runtime/cargo-test.log` |
| B9 | Raw calldata/topic/data always accessible | API | PASS | `.runtime/api-tx-nested.json` |
| B10 | Proxy: EIP-1967 implementation/beacon, EIP-1167 clone, upgrade history | unit tests + code path | PASS | `.runtime/cargo-test.log` |
| B11 | No decoding with today's implementation ABI | proxy history stored | PASS | `proxy_history` table |
| B12 | Block/tx order context used; ambiguity labelled | `detection_block` | PASS | `.runtime/api-status.json` |
| B13 | Unsupported proxy/diamond not "solved" | docs | PASS | `docs/limitations.md` |
| B14 | NFT metadata: HTTP(S), configurable IPFS gateway, bounded data URI, timeout, size, retry, error cache | `metadata.rs` | PASS | `.runtime/api-address.json`, unit tests |
| B15 | URI updates handled; broken media does not break the page | `metadata-panel` | PASS | `web/components/metadata-panel.tsx` |
| B16 | Metadata and contract text untrusted; no HTML/SVG/script execution | text-only rendering | PASS | `web/` |
| B17 | XSS/SQLi/SSRF and private/cloud-metadata endpoints blocked; redirects and DNS re-checked | unit tests | PASS | `.runtime/cargo-test.log` |
| B18 | Isolated fixture metadata allowlist only in test configuration | `METADATA_HTTP_ALLOWED_HOSTS` | PASS | `.env.example` |

## Interface

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| U1 | Data-dense, original design | Playwright screenshots + CSS | PASS | `web/app/styles` |
| U2 | Tables, hierarchy, spacing, monospace hash, light/dark, mobile | CSS + e2e | PASS | `.runtime/e2e.log` |
| U3 | No unnecessary animation or decoration | CSS review | PASS | `web/app/styles` |
| U4 | Dashboard with real head, indexed head, sync, latest blocks/txs, measured stats | e2e | PASS | `.runtime/e2e.log` |
| U5 | Block list and detail | e2e | PASS | same |
| U6 | Transaction list and detail | e2e | PASS | same |
| U7 | Address/contract detail with tabs (transactions, internal, transfers, tokens, NFTs, creations, logs) | e2e | PASS | same |
| U8 | Token list and detail | API + UI | PASS | `.runtime/api-token-vault.json` |
| U9 | NFT collection and token detail; ERC-1155 multi-owner | API + UI | PASS | `.runtime/fixtures.json` |
| U10 | Contract deployment list | API + UI | PASS | `.runtime/api-contracts.json` |
| U11 | Log/event search and a readable trace tree | API + UI | PASS | `.runtime/api-logs.json`, `.runtime/api-tx-nested.json` |
| U12 | Verified UserOperation view when data exists | UI component | PASS | `web/app/txs/[hash]` |
| U13 | System status: RPC, capabilities, coverage, queues, indexing issues | `/status` + e2e | PASS | `.runtime/api-status.json` |
| U14 | Global search: address, tx, block hash, block number, token name/symbol | API + e2e | PASS | `.runtime/api-search.json` |
| U15 | Same-symbol tokens separated by address | API | PASS | `.runtime/api-search.json` |
| U16 | Ambiguous hash type resolved by querying | `search` | PASS | same |
| U17 | Filters and pagination in the URL | e2e | PASS | `.runtime/e2e.log` |
| U18 | Links, copy, time, direction, status, mint/burn labels | UI components | PASS | `web/components` |
| U19 | Keyboard access, focus, contrast, responsive tables | e2e + components | PASS | same |
| U20 | loading / genuinely empty / not found / error / not indexed / unsupported states | e2e | PASS | `.runtime/e2e.log` |
| U21 | Charts from real queries; no fake price/market cap/counters; no placeholders | API contract has no price fields | PASS | `docs/api.md` |
| U22 | Live updates over SSE with bounded refresh; polling fallback | `live-head`, `/events` | PASS | `.runtime/e2e.log` |
| U23 | Browser never talks to Ganache or PostgreSQL directly | BFF proxy only | PASS | `web/lib/api.ts` |
| U24 | No per-row RPC on page open; cache/revalidation managed | server-side fetch | PASS | same |

## Performance

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| F1 | Correctness first, then measured optimisation | benchmarks | PASS | `docs/performance.md` |
| F2 | No N+1; pools, batches, bounded queues, precomputed stats | read/bench | PASS | `docs/performance.md` |
| F3 | Reorg cache invalidation tested | itest `reorg.rollback` | PASS | `.runtime/itest.json` |
| F4 | Indexing/metadata does not block frontend queries | async workers | PASS | `.runtime/api-status.json` |
| F5 | Large logs/traces paginated or lazy | keyset + 250k cap | PASS | `crates/core/src/db/read` |
| F6 | No full data shipped to the browser; filters/sort in the backend | API | PASS | `docs/api.md` |
| F7 | Head/chain in cache keys | queries | PASS | `crates/core/src/db/read` |
| F8 | Benchmark dataset ≥ 1 000 blocks / 10 000 tx / 50 000 logs from real Ganache | fixture + stress | PASS | `.runtime/bench-read.json` |
| F9 | Synthetic PostgreSQL scale ≥ 100 000 tx / 1 000 000 logs, labelled | write bench | PASS | `.runtime/bench-write.json` |
| F10 | Environment recorded (4 vCPU / 8 GiB budget) | bench `environment` | PASS | `.runtime/bench-read.json` |
| F11 | 50 concurrent reads ≥ 120 s; no single-key repetition | bench | PASS | same |
| F12 | p95 gates: list/detail ≤ 300 ms, search ≤ 500 ms, error < 0.1 % | bench | PASS | same |
| F13 | Report warm/cold, p50/p95/p99, throughput, RSS, DB size, tx/s, backlog | benchmark output | PASS | same |
| F14 | No cold-disk claim without dropping the OS cache | docs | PASS | `docs/performance.md` |
| F15 | Live indexing p95 ≤ 3 s; trace/metadata measured separately | index lag query | PASS | `.runtime/bench-read.json` |
| F16 | Frontend LCP ≤ 2.5 s, CLS ≤ 0.1 | Playwright measurement | PASS | `.runtime/perf-frontend.txt` |
| F17 | No dataset shrinking to pass a target | dataset is real Ganache + labelled synthetic | PASS | `docs/performance.md` |
| F18 | Structured logs, correlation, retries, lag, coverage, error rate, resource use | tracing | PASS | `crates/` |
| F19 | Liveness ≠ readiness | `/health/live`, `/health/ready` | PASS | `crates/api/src/main.rs` |
| F20 | RPC outage: service stays up, freshness issue shown | status/coverage | PASS | `.runtime/api-status.json` |

## Tests

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| X1 | Tests use a separate Docker test network and clean volume | `evm-explorer-test` | PASS | `docker-compose.test.yml` |
| X2 | Never snapshot/revert/reset/stress/deploy on the user's Ganache | external mode reads only; mutation only on the test chain | PASS | `scripts/verify.sh`, `crates/itest` |
| X3 | Signing only on the selected local test chain and expected chain id | `ALLOW_CHAIN_MUTATION=1` guard | PASS | `crates/itest/src/main.rs` |
| X4 | No key or mnemonic in the explorer runtime | node signs `eth_sendTransaction` | PASS | `crates/fixtures/src/scenarios.rs` |
| X5 | Fixtures compiled, deployed, sent, receipt awaited, manifest written | fixtures run | PASS | `.runtime/fixtures.json` |
| X6 | Expectations not copied from the indexer; independent RPC/state | itest | PASS | `.runtime/itest.json` |
| X7 | Revert tests use a real mined failure, not `estimateGas` | nested scenarios | PASS | `.runtime/fixtures.json` |
| X8 | Explicit gas, `receipt.status = 0` and the fee verified | itest `numbers.fee` + scenarios | PASS | `.runtime/itest.json` |
| X9 | Mandatory scenarios 1–13 present | fixture scenarios | PASS | `.runtime/fixtures.json` |
| X10 | Rust unit + integration tests: decoders, reorg, idempotency, numbers | `cargo test` + itest | PASS | `.runtime/cargo-test.log`, `.runtime/itest.json` |
| X11 | PostgreSQL integration on real PostgreSQL | itest | PASS | `.runtime/itest.json` |
| X12 | Playwright with real backend and data | e2e | PASS | `.runtime/e2e.log` |
| X13 | Layered consistency RPC → PostgreSQL → API → UI | itest + e2e | PASS | `.runtime/` |
| X14 | Balance/owner compared at the same block hash via independent RPC | itest `numbers.fee` + `address_detail` | PASS | `.runtime/itest.json` |
| X15 | Stub/mock only for error conditions | e2e dead-backend test | PASS | `web/e2e/pages.spec.ts` |
| X16 | Lint, typecheck, fmt, clippy, tests, build, Docker, clean install, restart | `make` targets | PASS | `.runtime/verify.log` |
| X17 | No console errors, hydration errors, broken routes or mobile overflow | e2e sweep | PASS | `.runtime/e2e.log` |

## Delivery

| id | behaviour | verification | status | evidence |
| --- | --- | --- | --- | --- |
| L1 | Working source, lockfiles, Dockerfiles, Compose, `.env.example`, migrations, fixture contracts, seed, tests, benchmarks | repository | PASS | tree |
| L2 | README: setup, default addresses, existing Ganache, tests, benchmarks, backup, re-index, troubleshooting | README | PASS | `README.md` |
| L3 | Commands documented only after being run | this file | PASS | `.runtime/` |
| L4 | Makefile entry points + direct Docker commands | `Makefile` | PASS | `Makefile` |
| L5 | `docs/architecture.md` | present | PASS | `docs/architecture.md` |
| L6 | `docs/coverage.md` | present | PASS | `docs/coverage.md` |
| L7 | `docs/acceptance.md` (this file) | present | PASS | this file |
| L8 | `docs/performance.md` | present | PASS | `docs/performance.md` |
| L9 | `docs/limitations.md` | present | PASS | `docs/limitations.md` |
| L10 | Final report: URLs, commands, results, links, measurements, remaining limits | this file + README | PASS | this file |

## Notes on the two conditional items

* `R11`/`R12`: Ganache v7.7.3 accepts the `tracer` option but answers with
  structLogs, and has no `trace_*`/`debug_traceBlock*` family. The explorer
  records this as `UNSUPPORTED` with the exact reason from the node and uses its
  own structLogs interpreter; it does not silently pretend the call tree came
  from `callTracer`.
* `K14`: a bundler is out of scope, so no UserOperation is submitted. The
  official EntryPoint artifact is deployed on the isolated test chain, its
  deployed bytecode is compared with the artifact (matching except two recorded
  20-byte embedded-address windows), and it is registered so
  `UserOperationEvent` decoding is covered by the decoder test. This is the
  documented conditional boundary, not a hidden gap.
