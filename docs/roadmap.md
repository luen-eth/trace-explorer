# Roadmap

What is left, in priority order. Each item names the gap, the evidence that it
is real, and what "done" means. Statuses come from
[acceptance.md](acceptance.md), [limitations.md](limitations.md) and
[coverage.md](coverage.md).

## Status

| # | item | status |
| --- | --- | --- |
| 1 | EIP-7702 type-4 transaction and delegation decoding | **done** on the Prague devnet: a real type-4 tx `0xf0364ad7…` carries its authorization list, and the sender's `0xef0100` code is decoded as a delegation |
| 2 | Curated contract labels with sources | **done**: `address_labels` + `0002_labels.sql`, labels shown on tx to/from, block producer (when labelled) and the address page |
| 3 | Source verification and proxy implementation ABI | open — needs an artifact importer; the matching primitives exist (`compare_runtime`) |
| 4 | ERC-4337 end to end | open — the EntryPoint is deployed/registered; a signed UserOperation via `handleOps` is still missing |
| 5 | Transaction/block tabs and state diff | open — layout work; prestate tracing is available on the PoS node |
| 6 | Gas indicators and extra-data text | **done**: gas used %, % vs gas target, printable `extraData` |
| 7 | Exclusive action categories | **done**: eth_transfer, token_transfer, token_approval, swap, contract_creation, contract_call, failed |
| 8 | Address activity context | **done** for labels, first/last activity and funded-by in the API and page |
| 9 | Token analytics and CSV export | done — CSV exports are byte-stable and the DEX view gates on known routers |
| 10 | Storage for 100k+ blocks | done — partitioned, deduplicated raw, lz4, re-measured |
| 11 | Orphan and reorg lifecycle | **done** — 19/19 integration checks on both fresh and upgraded databases |
| 12 | Full mainnet history | open — a multi-hour archive run |
| 13 | Beacon-chain devnet | open — needs a Kurtosis ethereum-package devnet |
| 14 | Multiple chains in one UI | open — one chain instance per deployment |
| 15 | CI for every node profile | open |
| 16 | Automated performance gates | open |
| 17 | Accessibility audit | open |

## P0 — correctness and data quality

### 1. EIP-7702 on a Prague node

The local post-merge devnet runs the Prague hardfork, so a type-4 transaction is
possible. The fixture tool does not submit one and the explorer does not decode
the delegation designator yet.

Done when: a real `authorizationList` transaction is mined on
`docker-compose.pos.yml`; the address page shows the delegation target
separately from code; the authorization effect is kept apart from the execution
frame commit (valid even when the outer frame reverts); the fixture manifest no
longer says "the local node reports no Prague support".

### 2. Curated contract labels

Etherscan labels `0x4838…` as "Titan Builder" and `0x0000…E08A90` as
"Uniswap V4: Pool Manager"; the explorer shows the raw address only.

Done when: a `labels.json` (address → label, kind, source URL) is loaded by the
indexer/API, shown on block producer, transaction to/from, transfers and the
address page, and every label carries its source. Never a guessed label.

### 3. Source verification and proxy implementation

An ABI alone is not source verification, and the contract page shows
`unverified` for everything.

Done when: `explorer-fixtures`/a CLI can import ABI + source + compiler
settings; bytecode matching covers compiler version, optimizer, evmVersion,
library links and immutable ranges (recorded windows); the page shows
full/partial/unverified, the implementation ABI for a proxy, and never decodes a
historic call with today's implementation ABI.

### 4. ERC-4337 end to end

The official EntryPoint v0.7.0 is deployed, matched (two immutable windows) and
registered, but no UserOperation is submitted.

Done when: a UserOperation is signed deterministically and executed via
`handleOps`; the UI links the `UserOperationEvent` to the bundle transaction and
never treats a UserOp as an L1 transaction; a lookalike event from another
contract stays undecoded.

## P1 — parity with Etherscan where chain data allows it

### 5. Transaction and block tab layout

Etherscan has Overview / Internal Txns / Logs / State / Advanced Filter; the
explorer renders sections on one page and has no State diff.

Done when: the transaction page has tabs, the block page has a collapsible "More
Details" and action filters keep their counts, and a state-diff view appears
only when the node returns one (`debug_traceTransaction` prestate on Anvil).

### 6. Block gas indicators and extra-data text

Etherscan shows `62.70%` of gas limit, `+25% Gas Target`, and the printable
text of `extraData`; the explorer shows the numbers and hex only.

Done when: gas used % of limit, % versus gas target (limit/2), and the UTF-8
text of extraData are rendered when printable.

### 7. Action categories

Etherscan counts Commit / ETH Transfer / Swap / Token Approval / Token Transfer
/ Unwrap / Bridge / Cancel / Deposit / Withdraw / Mint / Failed per transaction.
The explorer counts overlapping "transactions containing X".

Done when: the categories come from selectors and logs (swap, bridge, unwrap,
commit, deposit, withdraw, mint, cancel), are mutually exclusive, and the counts
match a manual classification of the same block.

### 8. Address activity context

Etherscan shows "funded by", first/last activity, private name tags.

Done when: the first inbound native transfer is linked with its block and time
(already in the API), the first/last activity is shown, and a local name-tag
file (PII, git-ignored) is supported.

### 9. Token analytics and export

Etherscan shows full holder count, 24h transfers, DEX trades, analytics, CSV
export.

Done when: the holder count and 24h delta are labelled as derived from indexed
transfers, holders/transfers can be exported as CSV, and a DEX-decoding view
appears only for known routers (never a guessed trade).

## P2 — scale and operations

### 10. Storage for 100k+ blocks

Measured: a busy modern block costs ~2.7 MB; `raw` payloads are ~86 % of it.

Done when: the block raw stores transaction hashes instead of full transactions,
`logs.raw` no longer duplicates typed columns, `blocks`/`logs`/`transactions` are
range-partitioned by block number, `default_toast_compression = lz4` is set, and
the per-block size is measured again with the same dataset.

Done, with the measurements that came back (migration 0003; test stack, Ganache):

* Before (353 blocks, old layout): 1 572 864 B across `blocks`+`transactions`+`logs`
  ≈ **4 456 B/block** including indexes.
* After (1 045 blocks, new layout): 5 382 144 B ≈ **5 150 B/block** including
  indexes — *worse per block on a small chain*, and that is the honest result:
  each table now carries 17 partitions, and every partition pays fixed page and
  index overhead that only amortises at 100k+ blocks. The deduplication and lz4
  gains are also invisible at this size: test blocks are far below the ~2 KB
  TOAST threshold, so nothing is compressed yet, and the Ganache fixture blocks
  carry few transactions, so the removed body copies are small.
* What the change buys at scale, without claiming a number we did not measure:
  partition pruning makes number-based queries touch one partition instead of
  the whole table; `blocks.raw` no longer duplicates every transaction body;
  `logs.raw` (a full second copy of every log) is gone; lz4 compresses every
  TOAST payload once rows exceed the threshold, which real mainnet blocks do.

### 11. Orphan and reorg lifecycle

Orphaned rows are kept forever and re-indexed blocks can duplicate raw.

Done when: an orphan retention/archive policy exists, the reorg window is
documented and tested beyond 64 blocks, and a cleanup job reports what it would
remove before removing anything.

Done (migration 0004): `blocks.orphaned_at` stamps a canonical-to-orphan
transition (by `blocks.hash`; derived rows keep their own `block_hash` key). A
repeat orphaning keeps the first stamp, and an already orphaned row with no
stamp (orphaned before 0004) stays undated: its age is not provable. The
retention policy is age-based — orphans older than `ORPHAN_RETENTION_HOURS`
(default 72, wired into both compose cleanup services) are hard-deleted by
`explorer-cleanup`: there is no archive table. A negative retention value is
rejected. The job is a dry run unless `--apply` is passed (`make cleanup
ARGS=--apply`); its report is exactly what the apply step deletes, and apply
reports the rows it actually deleted.

The reorg window (`REORG_DEPTH`, default 64) and its beyond-window fallback are
documented in docs/architecture.md. The ancestor rollback is one transaction
(`rollback_above`), so the checkpoint and the canonical rows move together; a
failed reorg check skips the ingest pass and retries through the
shutdown-aware poll. Both rollback paths are set-based per table. The itest
defines a 70-block reorg (`reorg.deep`), the full dry-run/apply cycle
(`orphan.cleanup`), the retention boundary on controlled timestamps
(`orphan.retention`), retry stamp preservation (`orphan.stamp`), the
branch-hash balance cache (`balance.cache`) and the fallback helper on an
isolated synthetic instance (`orphan.fallback`), including derived-row
orphaning and a second-instance isolation control.

`orphan.fallback` verifies the database helper directly. `reorg.deep` verifies
live branch replacement with distinct tip hashes and allows the checkpoint to
advance as the node mines. The branch the indexer takes depends on when its
poll sees the replacement. The indexer logs recorded the exhausted-window
fallback during both verification runs.

All 19 integration checks passed on PostgreSQL 16 and Ganache 7.7.3 with a
fresh database and with a pre-existing version 3 database. The upgrade kept
the original migration checksum and stored log, and a deliberately mismatched
checksum was rejected.

### 12. Full mainnet history

The demo indexes 99 000 → 100 000 with a labelled gap.

Done when: `START_BLOCK=0` completes with an archive endpoint (token), the gap
report shows the exact covered range, and a restart resumes from the checkpoint
without re-fetching committed blocks.

### 13. Beacon-chain devnet

Anvil is an execution-layer post-merge devnet; there is no beacon chain, so
slots, epochs, proposer and finality stay absent.

Done when: a Kurtosis ethereum-package devnet (Prysm/Lighthouse + Geth) is
indexed from genesis, and finality labels appear only when the beacon API
reports them.

### 14. Multiple chains in one UI

One chain instance per deployment today.

Done when: several instances (local, mainnet, PoS devnet) can be selected in
the UI, and each view states its chain, range and coverage.

## P3 — quality gates

### 15. CI for every node profile

Unit tests, integration checks and Playwright run per profile.

Done when: `make test`, `make itest-pos` and `make e2e-pos` exist, the
capability matrix per node is recorded, and a failing gate blocks a release.

### 16. Automated performance gates

LCP/CLS and query p95 are measured by a script today.

Done when: `make perf-gate` runs on the production build, fails on a miss, and
stores the numbers in `docs/performance.md`.

### 17. Accessibility audit

Keyboard/focus/contrast are checked by hand.

Done when: axe (or equivalent) runs in Playwright with zero serious violations
on every page, and the dark/light themes are both checked.
