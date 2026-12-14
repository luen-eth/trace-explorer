# Roadmap

This tracks the default branch. “Implemented” describes the available
code path. Live coverage depends on the selected node, the indexed range
and the checks run against that deployment. See [data coverage](coverage.md)
and the [acceptance matrix](acceptance.md).

## Status

| # | item | status |
| --- | --- | --- |
| 1 | EIP-7702 transaction and delegation | Implemented. [Prague devnet evidence](pos.md#eip-7702-on-this-devnet) covers type 4 and a delegation target |
| 2 | Curated contract labels with sources | Implemented in [migration 0002](../migrations/0002_labels.sql). Labels use addresses as keys |
| 3 | Contract verification and proxy ABI | Partial. Runtime comparison and implementation ABI display exist. Reproducible source builds remain open |
| 4 | Signed ERC-4337 UserOperation | Implemented as a local fixture with EntryPoint v0.7.0 |
| 5 | Transaction tabs and block details | Implemented. State requires usable prestate data from the node |
| 6 | Gas indicators and extra-data text | Implemented. The block view shows percentages and printable text |
| 7 | Exclusive action categories | Implemented for the supported transaction classes |
| 8 | Address activity context | Implemented for labels, first/last activity and funding source. Private tags remain open |
| 9 | Token analytics and CSV export | Implemented for indexed transfers, holders and activity through known routers |
| 10 | Storage for 100k+ blocks | Layout implemented. A large, matched before/after measurement remains open |
| 11 | Orphan and reorg lifecycle | Implemented. Includes retention preview and deep-fork integration scenarios |
| 12 | Full mainnet history | Open. The default demo covers 1,001 blocks |
| 13 | Beacon-chain devnet | Open. The Anvil profile is execution-only |
| 14 | Multiple chains in one UI | Open. Each deployment presents one instance |
| 15 | CI for every node profile | Partial. CI checks builds, unit tests and selected Compose configurations |
| 16 | Automated performance gates | Implemented as an opt-in local command. Live budgets are outside CI |
| 17 | Accessibility audit | Open. No automated audit across all pages and themes |

## Data quality and interface

### 1–2. Delegation and address labels

The [recorded Anvil run](pos.md) includes a mined authorization list and
a delegation designator. Ganache v7.7.3 cannot reproduce this workflow.
For future multi-network support, scope curated labels by chain before
reusing them across networks.

### 3. Contract verification and proxy implementation

`explorer-verify` reads local ABI, source and compiler records and compares
the artifact runtime with indexed code. The contract page shows verification
status and a proxy's implementation ABI when available. To establish a source
build, recompile with recorded compiler, optimizer, EVM and library settings,
then compare the result using compiler-provided immutable references.
Historic decoding also needs the implementation active at the call's block.

### 4. ERC-4337

The [fixture](../crates/fixtures/src/scenarios.rs) signs a UserOperation
and submits `handleOps` directly. A successful result requires the expected
EntryPoint event for the operation and account. A lookalike emitter tests
the registration requirement. No standalone bundler service is included.

### 5–9. Explorer views

Transaction tabs separate internal calls, logs, transfers and advanced
details. The State tab appears only for usable tracer responses. Block
pages include a More details section, gas indicators and filters for
transfers, approvals, swaps, contract activity and failures. Token holder
and activity counts reflect the indexed range. See [coverage](coverage.md)
for CSV, router and trace limitations.

## Scale and operations

### 10. Storage for 100k+ blocks

Migration 0003 partitions blocks, transactions and logs, keeps only
transaction hashes inside the block payload and drops duplicate raw logs.
The migration runner enables LZ4 compression. Historical Ganache measurements
used different dataset sizes and cannot establish savings at mainnet scale.

| Layout | Blocks | Blocks, transactions and logs including indexes | Bytes per block |
| --- | ---: | ---: | ---: |
| Before migration 0003 | 353 | 1,572,864 bytes | 4,456 |
| After migration 0003 | 1,045 | 5,382,144 bytes | 5,150 |

Each partition incurs fixed page and index overhead. Small test rows often
stay below the TOAST compression threshold.

Measure both layouts on the same busy mainnet range before estimating
disk capacity for a large backfill.

### 11. Orphan and reorg lifecycle

Migration 0004 dates each transition off the canonical branch.
`explorer-cleanup` previews eligible orphans by default. Explicit application
permanently removes selected rows older than the retention threshold
(default 72 hours). Undated orphans are excluded.

The [reorg implementation](architecture.md#canonical-chain-and-reorgs)
moves canonical rows and the checkpoint together. The default window is
64 blocks. The integration suite includes a 70-block branch replacement,
rollback atomicity, orphan retention and balance-cache checks. The
exhausted-window helper also has a separate database scenario.

### 12. Full mainnet history

The [mainnet demo](mainnet.md) defaults to blocks 99,000–100,000.
A full run needs an archive endpoint, recorded coverage from genesis,
a gap check and evidence that a restart resumes at the checkpoint.

### 13. Beacon-chain devnet

Run a consensus client alongside the execution client and verify that
slots, epochs, proposer and finality reflect the beacon API.

### 14. Multiple chains in one UI

Add an instance selector and keep the selected chain, block range and
coverage consistent across navigation, searches, cached responses and live
updates.

## Quality gates

### 15. CI for every node profile

[CI](../.github/workflows/ci.yml) runs Rust unit tests, Clippy, web lint,
build and type checks, fixture and Compose checks and Python unit tests.
The remaining work is a live Ganache and Anvil matrix with per-profile
capability reports, integration checks and browser coverage.

### 16. Automated performance gates

`make perf-gate` measures HTTP p95 and browser LCP/CLS on a running, seeded
production build. CI checks the Python gate logic only. See the
[performance guide](performance.md) for workloads and budgets.

### 17. Accessibility audit

Add automated accessibility checks to Playwright for both themes, including
error and empty states. Verify keyboard navigation, focus order and contrast
and resolve serious violations before declaring full coverage.
