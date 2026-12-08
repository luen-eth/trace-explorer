# Ethereum mainnet run (blocks 99 000 → 100 000)

The demo at <http://localhost:3000> is this run. It uses a public RPC
(`https://ethereum-rpc.publicnode.com`, Geth v1.17.9) and stops at block
100 000. First configure the private database environment as described in the
[quick start](../README.md#quick-start), preserving existing database credentials:

```bash
START_BLOCK=99000 END_BLOCK=100000 \
  docker compose -f docker-compose.mainnet.yml up --build -d
```

Because a backfill from genesis to 100 000 is a multi-hour job at public-RPC
rate limits (≈100 000 block requests and several hundred thousand receipt
requests), the demo indexes a 1 001-block window that *ends* at 100 000 and
labels the historical gap. The full run is the same command with
`START_BLOCK=0` and an explicitly empty `END_BLOCK=`.

## Result

`.runtime/mainnet/` holds the API responses.

| item | value |
| --- | --- |
| chain | ethereum-mainnet, chainId 1, networkId 1, genesis `0xd4e56740…` |
| client | Geth/v1.17.9-stable-9dffe6e9/linux-amd64/go1.25.14 |
| range | 99 000 → 100 000, `sync.mode = complete`, 100 % |
| blocks | 1 001 |
| transactions | 729 |
| addresses | 621 |
| queues | 0 pending, 0 failed |
| trace coverage | `unsupported`, reason "capability probing was disabled for this run, so trace enrichment is off" |
| token/metadata coverage | complete through 100 000 |

Block 100 000 (`/blocks/100000`):

```json
{"number":100000,"hash":"0x91c90676cab257a59cd956d7cb0bceb9b1a71d79755c23c7277a0697ccfaf8c4",
 "tx_count":0,"timestamp":"2015-08-17T08:12:18Z","miner":"0xe6A7a1d47ff21B6321162AEA7C6CB457D5476Bca",
 "gas_used":"0","size":"549"}
```

That block is genuinely empty on mainnet; the explorer shows `tx_count = 0`
rather than inventing a transaction.

Block 99 998 (`/blocks/99998`) has two pre-Byzantium transactions
(2015-08-17). Their receipts carry a post-state `root` and no `status`, and the
public node did not return the first receipt, so the status is shown as
**unknown** instead of being guessed. The fee is still exact:
`gasUsed 21000 × gasPrice` = `1160407542924000` wei.

## What the public node can and cannot do

Measured with direct calls (`.runtime/mainnet/`), not assumed:

| method | mainnet public node |
| --- | --- |
| `eth_getBlockByNumber` for 2015 blocks | works (block + full transactions) |
| `eth_getTransactionReceipt` for 2015 txs | works, but the first receipt of 99 998 came back `null` |
| `eth_getBlockReceipts` for 2015 blocks | returns `[]` (recent only); the indexer falls back to per-transaction receipts |
| `eth_getLogs` over an old range | rejected: "Archive requests require a personal token" |
| `debug_traceTransaction` | `-32601`, method not available |
| `debug_traceBlockByNumber` | `-32601` |
| `trace_block` | archive token required |
| `eth_feeHistory`, `txpool_status`, `eth_getProof`, `eth_newFilter`, `eth_getBlockByNumber("pending")` | supported |

The trace enrichment is therefore off and recorded as unsupported, not as
"no internal calls". With an archive endpoint that exposes
`debug_traceTransaction`, set `PROBE_CAPABILITIES=true` and
`TRACE_ENABLED=true`; the structLogs interpreter then fills the call tree.

## Full history run

For a **new** full-history run, first validate an owner-supplied archive RPC
with a bounded old-block probe. Keep its credential in the process environment,
never in a report or repository:

```bash
python3 scripts/archive_check.py probe --require-traces \
  --output .runtime/archive-readiness.json
```

This reads `MAINNET_RPC_URL`, verifies mainnet chain ID and genesis, historical
block/receipt/log agreement, historical state access and (when required)
execution tracing. One successful old-block probe does not prove every
historical block is available.

An explicit empty `END_BLOCK` now means no upper bound. Leaving it unset keeps
the bounded demo default of 100,000. The previous Compose `:-100000` expression
overrode an explicit empty value, contrary to the documented full-history
command. The live profile also no longer inherits the demo cap.

Use a **new** Compose project/database for genesis indexing. A database already
started at 99,000 retains that starting range and checkpoint; changing only an
environment variable does not fill its earlier gap. Preserve that database.
With prebuilt images already available:

```bash
ARCHIVE_PROJECT="trace-archive-$(python3 -c 'import uuid; print(uuid.uuid4().hex[:12])')"
START_BLOCK=0 END_BLOCK= PROBE_CAPABILITIES=true \
  docker compose -f docker-compose.mainnet.yml -p "$ARCHIVE_PROJECT" \
  up --no-build --pull never -d
```

The run is resumable: the checkpoint is durable, and a restart continues from
the last committed block. An archive RPC with a token is required for old
receipts and logs; the explorer records the fallback it used.

### Exact coverage snapshot

Read the actual `instance_id` from this run's `/api/v1/status`. With its
`DATABASE_URL` in the environment and an installed `psql` client:

```bash
python3 scripts/archive_check.py coverage --instance-id 1 \
  --from-block 0 --to-block 100000 --output .runtime/archive-coverage.json
```

Replace the example instance and target with the run's real values. The query
uses a read-only repeatable-read PostgreSQL transaction. It reports exact
canonical covered intervals, gaps and duplicate canonical heights, together
with chain identity and observation time. Other instances and orphan blocks
cannot fill gaps. It uses ordered windows rather than generating millions of
missing heights; a 60-second statement timeout bounds the database work.
Any gap or duplicate makes the command fail. Set the final target to the
recorded mainnet head before claiming complete history.

### Bounded restart audit

For a disposable bounded test, place `scripts/rpc_audit_proxy.py` between the
indexer and RPC **before the initial run**, and keep that proxy URL unchanged
across restart. A different RPC URL creates a different explorer instance.
The relay is read-only and binds to loopback by default; use the same network
namespace as your prebuilt indexer, or run it inside the isolated Compose
network with an explicitly chosen listen address and no public port.

```bash
python3 scripts/rpc_audit_proxy.py --journal .runtime/archive-rpc.jsonl
```

The upstream is read from `RPC_PROXY_UPSTREAM`. The journal records methods,
block heights and success flags, not URLs, credentials or block/transaction
bodies. It refuses to overwrite an existing journal.

Stop only the isolated test indexer, keeping the API, database and relay
running; capture its durable checkpoint and journal offset:

```bash
python3 scripts/archive_check.py snapshot --audit-file .runtime/archive-rpc.jsonl \
  --output .runtime/archive-before.json
```

Restart that same indexer with the same database/RPC URL, allow a few blocks to
commit, then stop it again and verify (`API_URL` selects the test API):

```bash
python3 scripts/archive_check.py resume --before .runtime/archive-before.json \
  --audit-file .runtime/archive-rpc.jsonl --output .runtime/archive-resume.json
```

The check requires an unchanged instance, checkpoint progress, an intact audit
prefix, and block-body requests beginning at checkpoint + 1 with none at or
below the committed checkpoint. Header-only canonicality checks remain valid.
This bounded test does not complete the full mainnet run. Roadmap item 12 remains
open until the actual archive run and its final coverage report are available.
