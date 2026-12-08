# Local verification without application builds

The local checks below do not invoke GitHub Actions, `cargo`, `next build`,
`next dev`, a Solidity compiler, or an image build. Application compilation
and live infrastructure evidence are separate from this verification pass.

## Small checks

With Python 3.10+ and Node 22.6+ (or Node 24), and the web dependencies already
installed:

```bash
make test-local
cd web
npm run lint
npm run test:a11y -- --list
```

`test-local` runs Python unit tests and native Node TypeScript tests; no
application JavaScript or Rust binaries are emitted. `--list` checks the
Playwright suite configuration, **not** a live accessibility result.
Dependencies can be installed without lifecycle scripts using
`npm ci --ignore-scripts` in `web/`.

## Real local profile matrix

The disposable matrix generates a fresh database password in memory for each
run and passes matching settings to its own containers. It does not load or
overwrite the owner's local database configuration.

```bash
make itest                 # Ganache, disposable project
make itest-pos             # Anvil/Prague, disposable project
make e2e-pos               # Anvil browser + light/dark axe
make test-matrix           # both profiles; integration, E2E, axe and performance
```

The matrix requires Docker Compose, existing `evm-explorer/rust:test`,
`evm-explorer/web:test`, `evm-explorer/rust:pos` and `evm-explorer/web:pos`
images, and the node/PostgreSQL images referenced by Compose. Missing images
fail the run; it never builds or pulls them. Installed Playwright Chromium
is also required for browser stages.

Every run generates a `trace-check-{profile}-{random}` Compose project, checks
for existing containers, volumes and networks with that project's label, and
refuses any collision. Ports are allocated dynamically on loopback. Fixture
manifests and JSON reports go in `.runtime/checks/`. Only resources belonging
to the newly created project are removed, including after a failed start.
The existing `evm-explorer-test` and `ethereum-pos-explorer` projects are not
used. The inherited multi-network and beacon configuration is cleared for
these isolated profiles.

Each report records the application image IDs actually used. Those images
must correspond to the source revision being evaluated; tests against an old
image do not validate newly edited application code. The matrix does not
pretend otherwise or silently rebuild the application.

The matrix checks RPC/API chain ID and genesis identity and requires seeded
transaction, token and contract records. Playwright skips fail the matrix
instead of hiding an unavailable page. Both profiles also record the node's
reported capability matrix. Existing integration checks include chain
mutation, so they run only inside the disposable project created by the runner.

## Indexer visibility lag

Against an already running, continuously mining node and its explorer:

```bash
RPC_HTTP_URL=http://127.0.0.1:7546 API_URL=http://127.0.0.1:8081 \
  python3 scripts/indexer_lag.py --output .runtime/indexer-lag.json
```

The metric is monotonic elapsed time from a new node block observation to the
same **number and hash** being visible as a canonical explorer block. Before
each node probe, the current indexed height is sampled; blocks already indexed
at that point are excluded. The measurement includes HTTP observation and
polling overhead. It is not an on-chain timestamp difference or a claim about
unobserved block arrival time.

Defaults: 20 fresh samples, 100 ms polling, nearest-rank p95, budget **3 s**,
10 s per-block timeout and 120 s overall duration. No mining RPC is issued.
A stalled chain, insufficient samples, identity change, replacement hash,
request failure or budget miss fails the gate. This is a bounded smoke
measurement, not sustained-load performance evidence.

## Accessibility

```bash
cd web
E2E_BASE_URL=http://127.0.0.1:3001 npm run test:a11y
```

The suite discovers actual block, transaction, address, token, contract and NFT
records through the browser-facing API. It checks the principal list/detail
pages, status, log search and the empty-query search form in light and dark
themes. A loading/error page does not qualify as a populated result. Each axe
report is attached to the test output, including lower-severity findings;
serious and critical violations fail. This does not replace keyboard and
screen-reader review. See [Playwright's accessibility guide](https://playwright.dev/docs/accessibility-testing).

## Capability expectations versus observations

| Profile | Execution source | Consensus evidence | Runtime capability evidence |
| --- | --- | --- | --- |
| Ganache | Ganache 7.7.3 | No beacon API | `/status.capabilities.items`, saved by each matrix run |
| PoS execution | Anvil/Prague | No beacon API; post-merge EVM is not beacon finality | `/status.capabilities.items`, saved by each matrix run |
| Beacon devnet | Geth + Lighthouse | Canonical Beacon API block matched to the execution hash | Requires an actual Kurtosis run; see [beacon.md](beacon.md) |
| Mainnet archive | Owner-supplied archive RPC | Optional matching Beacon API | Bounded archive probe plus the indexer's actual capability report |

Do not turn this expectation table into a claim that a runtime matrix passed.

## Verification of this source change

The implementation was checked with small Python/Node tests, ESLint,
Playwright test discovery and configuration/source checks. The SQL interval
query was executed against an in-memory SQLite fixture using the same
window-function SQL; the PostgreSQL connection/snapshot wrapper still requires
a real PostgreSQL instance. No application build was run.

This editing environment had no Docker CLI/daemon, prebuilt explorer runtime,
configured mainnet archive endpoint or PostgreSQL connection. Accordingly,
live Ganache/PoS browser and axe results, live beacon finalization,
PostgreSQL resume evidence, and a complete genesis-to-head mainnet run remain
unverified. The parent roadmap tasks remain open until that evidence exists.
