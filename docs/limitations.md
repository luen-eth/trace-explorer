# Limitations

These are measured or reproduced limitations of the current implementation and
of the nodes it was tested against. They are not placeholders: each one has a
consequence that the API and the UI state explicitly.

## Node capabilities (Ganache v7.7.3, chainId 1337, networkId 5777)

* `debug_traceTransaction` accepts a `tracer` option but always answers with
  `structLogs`. The call tree is therefore rebuilt by the explorer, and the API
  reports `callTracer` as **unsupported** instead of pretending it worked.
* `trace_block`, `trace_filter`, `trace_replayTransaction` and
  `debug_traceBlockByNumber` do not exist on this node. Internal calls come
  from structLogs only.
* `txpool_status` and `eth_pendingTransactions` are not available, so the
  explorer does not show a mempool panel. Pending data is not invented.
* `eth_getBlockByNumber("safe")` and `"finalized"` are accepted and return the
  head, but they are not real finality: the API reports both as `null` and the
  UI does not label anything "finalized". Confirmation count is
  `head − block`.
* Block `miner` is the zero address and `difficulty` is zero on Ganache; they
  are shown as returned.
* The node has no blob fields (`blobGasUsed`, `excessBlobGas`,
  `withdrawalsRoot`). They are stored as `null`, never as zero.
* EIP-7702 (Prague) transactions cannot be produced on this node. The decoder
  for the authorization list exists and is unit-tested with a fixture; it is
  marked fixture-only, not "supported on Ganache".
* `evm` snapshot/revert is available (`evm_snapshot`, `evm_revert`) and is used
  by the reorg test. It rewinds the chain, so the reorg test only runs on the
  isolated test stack.

## Decoding limits

* ERC-20 and ERC-721 share `Transfer` and `Approval` topic hashes. The explorer
  disambiguates by log shape (3 topics + 32 bytes of data vs 4 topics) and, for
  ambiguous cases, by indexed metadata. When neither settles it, the log stays
  generic and is labelled unknown.
* ERC-4626 and wrapped-native classification needs the `deposit`/`withdraw`
  shape; a look-alike contract with the same event signature but without the
  getters is not classified.
* ERC-4337 `UserOperationEvent` decoding requires a registered EntryPoint.
  The fixture compares its runtime against the local artifact, accounting
  for immutable values. A matching event signature alone is insufficient.
* Calls without a depth change, such as some precompile invocations, may
  be absent from the reconstructed tree. For historical receipts without
  a status bit, the tracer must supply an explicit `failed` flag to record
  effects. Otherwise the job follows the normal retry and failure path.
* An unknown custom error keeps its selector and raw payload; it is not
  guessed from a mismatching ABI.
* Trace `output` for a frame is taken from that frame's `RETURN`/`REVERT`
  memory. When a frame does not end in one of those opcodes, the output is
  `null` rather than inferred from the caller's memory.
* Gas per frame is derived from the first and last opcode step and is therefore
  an upper bound; the top-level frame always uses the receipt's `gasUsed`.
* A trace with more than 250,000 opcode steps is marked incomplete and the
  opcode log is not stored; the reconstructed frames are kept and labelled.

## Indexing limits

* `START_BLOCK` selects how far back the backfill goes. A non-zero start makes
  historical coverage incomplete, and the status page says so.
* Holder lists and derived token balances cover indexed canonical transfers
  only. They are labelled "derived from logs".
* An ERC-721 collection that minted in its constructor emits no event; the
  explorer never claims a complete token count.
* A range mint (`ConsecutiveTransfer`) is stored as a range; expanding more than
  1000 ids in one request is clamped and the API says it was clamped.
* `debug_traceTransaction` is bounded by a separate concurrency budget and a
  timeout; a slow node makes traces lag, which appears in `enrichment_coverage`.

## Performance

* The measured numbers in `docs/performance.md` come from the machine and
  dataset recorded there. OS page cache was not dropped, so cold-disk results
  are not claimed.
* The synthetic write benchmark loads into a separate, clearly labelled chain
  instance; it is not Ganache end-to-end data.

## Out of scope by design

* Sign-in, user accounts, wallet connect, transaction signing, payment or
  subscription, and a public developer API product.
* Repairing, resetting or writing to the configured node. In external mode the
  explorer only reads from it.
