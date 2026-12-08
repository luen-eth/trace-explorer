# Multiple indexed networks in one UI

Each Rust indexer/API pair still owns one chain instance. A single frontend
can select among those existing backends using the server-only
`EXPLORER_CHAINS` JSON registry:

```json
[
  {"id":"local","label":"Local Ganache","backend":"http://ganache-api:8080","chainId":1337},
  {"id":"pos","label":"PoS devnet","backend":"http://pos-api:8080","chainId":1337},
  {"id":"mainnet","label":"Ethereum","backend":"http://mainnet-api:8080","chainId":1}
]
```

The example service names are placeholders for backends reachable from your
frontend container. Put actual configuration only in the ignored local `.env`
or your deployment environment. Each entry may also contain `genesisHash`
and `beacon`. Use `genesisHash` to distinguish development chains sharing a
chain ID. A configured chain ID/genesis mismatch rejects data reads rather
than silently serving a different network. Only IDs and labels are sent to
the browser; private backend and beacon URLs remain server-side.

The first entry is the default. Empty registry preserves the existing
`BACKEND_URL` deployment; `BEACON_API_URL` optionally adds consensus observations
to that single network. All frontend Compose profiles forward these settings.

The selector performs a full document navigation. Selection is part of the
URL (`?chain=pos`), independent for each tab and shareable without cookie state.
Internal links, pagination, transaction/address tabs, search redirects, GET
forms, CSV exports and SSE/polling retain that ID. The server selects only
allowlisted registry entries and overwrites its internal routing header from
the URL. An unknown or repeated chain parameter is rejected. There is no
fallback to a healthy network when the selected backend is unavailable.

Every rendered view includes a network/coverage summary: actual chain identity,
the requested indexing range, the committed head, and enrichment coverage at
that head. A requested range is not a claim of contiguous block coverage;
use the exact database gap report in [mainnet.md](mainnet.md) for that claim.
All API reads use `no-store`; React deduplication is scoped to one request.
