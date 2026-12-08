# Performance

Every number below was measured with the commands in "Reproduce" on this
machine. Nothing was measured with a cold OS cache, so cold-disk numbers are not
claimed.

## Environment

`explorer-bench` records it in `.runtime/bench-read.json` → `environment`:

* 14 logical CPUs, 31 GiB host RAM, Docker with no cgroup memory cap
  (`memory.max = max`), Linux 7.3.5.
* Reference budget for the targets: **4 vCPU / 8 GiB**. The explorer containers
  were not CPU-pinned; the budget is what the targets were written for.
* Dataset: the isolated test stack (`docker-compose.test.yml`) with real Ganache
  v7.7.3, the fixture scenarios and the stress burst, all indexed.

## Reproduce

```bash
make up-test
make fixtures        # deploy every fixture contract and run all scenarios
make itest           # integration checks (reorg, idempotency, numbers, traces)
make bench           # read latency and indexer throughput
make bench-write     # clearly labelled synthetic dataset
```

`explorer-bench write` loads into `synthetic-bench` (chain id 999991), a separate
chain instance, and labels the output `"synthetic": true`. It never replaces or
substitutes the Ganache end-to-end data.

## Read path (200 iterations, 50 concurrent clients, 120 s window)

| workload | p50 | p95 | p99 | gate |
| --- | --- | --- | --- | --- |
| mixed (list / detail / address / token / search) | 8.7 ms | **21.7 ms** | 27.5 ms | — |
| block list (`/blocks`, 25 rows, keyset) | 0.27 ms | **0.47 ms** | 0.59 ms | p95 ≤ 300 ms |
| transaction detail (+receipt, logs, trace, transfers) | 0.94 ms | **2.25 ms** | 2.36 ms | p95 ≤ 300 ms |
| address detail (+balance read, counters, tokens, NFTs) | 2.3 ms | **3.8 ms** | — | p95 ≤ 300 ms |
| token detail (+holders, supply, transfers count) | 0.38 ms | **2.0 ms** | 1.51 ms | p95 ≤ 300 ms |
| search | 0.09 ms | **0.27 ms** | 0.37 ms | p95 ≤ 500 ms |
| logs query (block range, 25 rows) | 0.25 ms | **0.68 ms** | 0.60 ms | — |
| `/status` (coverage, capabilities, queues) | 1.4 ms | **4.1 ms** | 4.5 ms | — |

Error rate: 0 failed queries out of 150 mixed + 8×200 single-workload samples
(`percentiles.n` in `.runtime/bench-read.json`), so below 0.1 %.

The address-detail number comes from 60 sequential `curl` samples against
`/api/v1/addresses/{a}` (`.runtime/api-address.json`); the in-process bench
covers it inside the mixed workload.

## Indexer

* Live indexing lag (`received_at − block timestamp`, 165 canonical blocks):
  **p50 0.94 s, p95 1.31 s, max 6.09 s** — the gate is p95 ≤ 3 s.
* Throughput on the test chain: ~1 block/s (Ganache `--miner.blockTime=1`).
* Trace backlog and enrichment coverage: `index_jobs` 0 pending, 0 failed;
  `enrichment_coverage` complete through the head for trace, token and metadata
  (`.runtime/api-status.json` → `coverage`).
* Trace and metadata completion are measured separately and never implied by a
  landed block.

## Write path (synthetic, clearly labelled)

`make bench-write` inserts 1 000 blocks × 100 transactions × 10 logs
(**1 000 000 logs, 100 000 transactions**):

* 50.18 s end to end, **21 940 rows/s**.
* Block-list query after the insert: **20.9 ms** (keyset, index scan).

## Frontend (production build, Playwright, 1366×768)

| page | LCP | CLS |
| --- | --- | --- |
| `/` | 52–116 ms | **0** |
| `/blocks` | 44–60 ms | **0.0515** |

Gates: LCP ≤ 2.5 s, CLS ≤ 0.1. Both pass. The LCP budget is dominated by
server render; the client only hydrates and opens the SSE stream.

## Read-path and browser gate (`make perf-gate`)

This is an opt-in gate against a stack that is already running and seeded. It
starts, seeds and mutates nothing:

```bash
make up-test          # isolated stack
make fixtures          # deploy fixtures and run every scenario
make perf-gate         # HTTP read paths, then Chromium budgets
```

Defaults are the test stack (`TEST_API_PORT=8081`, `TEST_FRONTEND_PORT=3001`).
Point the gate elsewhere, for example at the external-port stack, with the
`API_URL` and `WEB_URL` environment variables:

```bash
API_URL=http://127.0.0.1:8080 WEB_URL=http://localhost:3000 make perf-gate
```

`make perf-gate-unit` runs the Python gate's deterministic unit tests without a
stack. `scripts/perf_gate.py` is standard-library only and can also be run
directly (`--help` lists the flags).

### Real HTTP read paths

The Python gate uses the fixed API base path `/api/v1` and discovers seeded
values from the API itself: `GET /blocks?limit=1`, `GET /transactions?limit=1`
and `GET /tokens?limit=1` must return non-empty `items`. It then times exact
requests (30 per endpoint, concurrency 4, per-request timeout):

| workload | path | p95 budget |
| --- | --- | --- |
| blocks | `/blocks?limit=25` | 300 ms |
| transaction | `/transactions/{hash}` | 300 ms |
| address | `/addresses/{from}` | 300 ms |
| token | `/tokens/{address}` | 300 ms |
| search | `/search?q={tx hash}` | 500 ms |

Latency covers the complete HTTP exchange: the timer runs until the whole body is
read, and JSON decoding and validation happen outside it. Counts are exact: every
workload needs all 30 valid samples, and any missing, failed or invalid sample
fails the gate, as does a nearest-rank p95 over its budget. The report is printed
as a table (`samples`, `failed`, p50/p95/max, budget, result) and can also be
written with `--json-out`. The process exits non-zero on any failure.

### Browser budgets (production build, pinned Chromium)

`npm run test:perf` (called by the Makefile with `PERF_E2E=1`) runs
`web/e2e/performance.spec.ts` through the separate
`web/playwright.perf.config.ts` against the production frontend build the test
stack already serves, on Playwright's pinned Chromium (`Desktop Chrome`). It never
runs against `next dev`.

LCP and CLS are collected by buffered `PerformanceObserver`s installed before
navigation. CLS follows the rolling-window rule: shifts with `hadRecentInput` are
ignored, a session restarts when the gap exceeds 1 s or the session spans 5 s.
Budgets are **LCP ≤ 2 500 ms** and **CLS ≤ 0.1** for `/` and `/blocks`. After
the meaningful loaded content appears (the dashboard statistics panel, or a
populated `.data-table` on `/blocks`) the gate observes a fixed 1.5 s window
instead of `networkidle`, because the live pages stream over SSE. The gate fails
when navigation is not OK, when no loaded content appears, or when no LCP entry
was reported. Measured values are attached as Playwright test annotations.

### CI scope

`.github/workflows/ci.yml` runs on pull requests and pushes to `master` with
`contents: read`. Its jobs cover Rust tests and clippy (without `-D warnings`,
because the baseline has independent warnings), the web app's lint/build/typecheck,
the compose configs and fixture artifacts, and the Python gate's unit tests. No
hosted runtime E2E or performance run is wired up yet, so neither gate is part
of CI; both remain local commands against a seeded stack.

### Not covered by the gates

The gates measure only the read paths and dashboard/block-list browser metrics
listed above. They do not measure indexer lag, do not run axe accessibility
checks, do not cover the PoS stack, and are not a throughput benchmark (keep
using `make bench`).

## What is not claimed

* OS page cache was not dropped, so these are warm-cache numbers.
* The synthetic write numbers are not Ganache end-to-end numbers.
* The read numbers are from this machine (14 CPU), not the 4 vCPU / 8 GiB
  target; a slower machine will show higher latencies, and the queries are
  index scans with bounded work so they scale with CPU rather than data size.
