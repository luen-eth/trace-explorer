# Beacon-backed development network

`docker-compose.pos.yml` remains an Anvil execution devnet. It does not supply
beacon slots, proposer indices or real consensus finality.

## Prepared runtime configuration

`devnet/beacon.yaml` configures two Geth/Lighthouse participants and validator
clients with pinned images, a four-second slot and a separate test network ID.
The package locator is pinned to `ethereum-package` **6.1.0**. The observer
handles the `execution_payload` block format through Fulu; the configuration
leaves Gloas disabled. Unsupported payload shapes stay unavailable.

When Kurtosis, Docker and the required images are available, start a **new**
enclave, retaining its generated name for later targeted cleanup:

```bash
BEACON_ENCLAVE="trace-beacon-$(python3 -c 'import uuid; print(uuid.uuid4().hex[:12])')"
kurtosis run --enclave "$BEACON_ENCLAVE" \
  github.com/ethpandaops/ethereum-package@6.1.0 --args-file devnet/beacon.yaml
kurtosis enclave inspect "$BEACON_ENCLAVE"
```

This starts prebuilt network clients; it is not an explorer application build.
The package waits for actual finalization. Do not use a global Kurtosis cleanup
command, and do not delete an enclave or Docker volume belonging to another run.

Read the exported execution JSON-RPC and beacon REST endpoints from the actual
Kurtosis output. Set `BEACON_EXECUTION_RPC_URL` and `BEACON_API_URL` to addresses
reachable **from the explorer containers**, not merely from the host loopback.
The execution and consensus endpoints must belong to the same participant
network. In single-backend mode, keep `EXPLORER_CHAINS` empty.

Configure the private database environment using the
[quick start](../README.md#quick-start), preserving any existing database
credentials. With existing explorer images, use the overlay on a new Compose
project:

```bash
BEACON_EXPLORER_PROJECT="trace-beacon-explorer-$(python3 -c 'import uuid; print(uuid.uuid4().hex[:12])')"
docker compose -f docker-compose.external.yml -f docker-compose.beacon.yml \
  -p "$BEACON_EXPLORER_PROJECT" up --no-build --pull never -d
```

The overlay starts execution indexing at block zero and enables capability
probing. It does not start, reset or write to the external node. Its frontend
joins optional beacon observations to indexed execution blocks.

## What can produce a finality label

For an indexed canonical block, the server reads beacon genesis, timing spec
and sync status. Timestamp arithmetic identifies a candidate slot only; it
does not itself produce a displayed slot or epoch. The server then:

1. Reads the canonical header for that slot and obtains its root.
2. Reads the beacon block **by that root**.
3. Requires exact execution block number, hash and timestamp agreement, and
   matching slot/proposer fields.
4. Rejects optimistic execution, a syncing/offline/stale beacon node, or a
   canonical header that changed during observation.
5. Displays `finalized` only when the matching block response explicitly says
   `finalized: true`. An absent flag is unknown.

No beacon API, an unsupported fork, pre-beacon execution history or any mismatch
produces an unavailable explanation. RPC `safe`/`finalized` aliases on Anvil
are never promoted to consensus finality. Observations are uncached and include
their observation time; they are not a persisted beacon-history index.

The enriched block is available in the web UI and through the frontend's
`/api/v1/blocks/{id}` proxy when a beacon URL is configured. The direct Rust API
still serves its execution-only response; no Rust runtime changes are required.

## Acceptance evidence still required

Record a real genesis-indexed execution run, a matching block observation,
and a block whose finalized flag was actually reported by the beacon API.
Unit fixtures verify acceptance/rejection rules, not a running consensus
network. Roadmap item 13 remains open until this real evidence is collected.

Primary references:

- [ethereum-package 6.1.0 configuration](https://github.com/ethpandaops/ethereum-package/blob/6.1.0/network_params.yaml)
- [Geth v1.17.11](https://github.com/ethereum/go-ethereum/releases/tag/v1.17.11)
- [Lighthouse v8.3.3](https://github.com/sigp/lighthouse/releases/tag/v8.3.3)
- [Beacon API block response](https://github.com/ethereum/beacon-APIs/blob/master/apis/beacon/blocks/block.v2.yaml)
