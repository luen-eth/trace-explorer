# Ethereum mainnet run (blocks 99 000 → 100 000)

The demo at <http://localhost:3000> is this run. It uses a public RPC
(`https://ethereum-rpc.publicnode.com`, Geth v1.17.9) and stops at block
100 000:

```bash
docker compose -f docker-compose.mainnet.yml up --build -d
```

Because a backfill from genesis to 100 000 is a multi-hour job at public-RPC
rate limits (≈100 000 block requests and several hundred thousand receipt
requests), the demo indexes a 1 001-block window that *ends* at 100 000 and
labels the historical gap. The full run is the same command with
`START_BLOCK=0` and an explicitly empty `END_BLOCK=` on a fresh database.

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

```bash
# Set MAINNET_RPC_URL to an archive endpoint in your environment first.
START_BLOCK=0 END_BLOCK= docker compose -p trace-history -f docker-compose.mainnet.yml up --build -d
```

An unset END_BLOCK keeps the 100,000 demo limit. An explicit empty value
removes it. Starting a separate Compose project uses a fresh volume. Choose
different published ports if the demo is still running. The starting height
belongs to the stored chain instance, and restarts resume from its checkpoint.
An archive endpoint must serve historical receipts and logs. A complete
mainnet backfill has not been validated here.
