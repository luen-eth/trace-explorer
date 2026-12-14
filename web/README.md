# Trace Explorer frontend

The [Trace Explorer](../README.md) web app uses the Next.js App Router and
TypeScript. It reads one chain from the [Rust API](../docs/api.md). The
browser connects to the Next.js server for pages, live updates and exports.

<p align="center">
  <img src="../docs/screenshots/dashboard-dark.png" width="70%" alt="Desktop dashboard in dark mode with blocks and transactions side by side">
  <img src="../docs/screenshots/mobile.png" width="28%" alt="Mobile dashboard with a compact search field, four metrics and the latest blocks">
</p>

## Run locally

Use Node.js 22 and npm. Start the [test stack](../README.md#explore-sample-transactions)
from the repository root to get sample data. Then run these commands from
`web/`.

```bash
npm ci
BACKEND_URL=http://127.0.0.1:8081 npm run dev
```

Open [localhost:3000](http://localhost:3000). The test stack also serves its
own production frontend on port `3001`. Both interfaces read the same API.

If you started the default Compose stack instead, its frontend already
occupies port `3000`. Run the development server on a separate port.

```bash
BACKEND_URL=http://127.0.0.1:8080 npm run dev -- --port 3002
```

`BACKEND_URL` points to the API origin without the `/api/v1` suffix. It
defaults to `http://backend:8080` inside Compose. A request to the frontend's
`/health` endpoint returns HTTP 200 while Next.js is running. Check the
`backend` field for API reachability or request `/health/ready` on the API
itself to check readiness.

## Navigate the explorer

Press <kbd>/</kbd> to focus search. Choose a category to narrow the results.
The heading reads **Ethereum Explorer** on chain ID 1 and **EVM Explorer**
on other networks. The theme follows the system until the visitor chooses
a preference.

| Route | What to inspect |
| --- | --- |
| `/` | Gas usage, latest block, transaction total, base fee and live activity |
| `/#capabilities` | Data coverage, supported methods, unsupported methods, unknown checks and queued jobs |
| `/status#node-capabilities` | Each RPC variant, probe time and diagnostic detail |
| `/blocks/{number-or-hash}` | Header, fees, gas usage and transactions grouped by action |
| `/txs/{hash}?tab=internal` | Expandable call frames, reverts and rolled-back effects |
| `/address/{address}?tab=token-transfers` | Indexed transfers involving the address |
| `/tokens/{address}` | Supply, derived holders, transfers, detection evidence and CSV exports |

![Coverage, the node capability chart and the job queue on a seeded Ganache instance](../docs/screenshots/coverage.png)

The dashboard counts each combination of RPC method and variant as one
check. Expand a row to see variants grouped under their method. The
[full status table](../docs/screenshots/status.png) retains individual
results. A missing RPC reachability field leaves the indicator hidden.

## How data reaches the page

- [Server requests](lib/api.ts) fetch typed API responses. The dashboard
  shares a request for up to 24 canonical blocks between its sparklines
  and the list of six recent blocks. The transaction total comes from the
  status API and carries an estimate label when applicable.
- [Live updates](components/live-head.tsx) use server-sent events at
  `/api/v1/events` and poll `/api/v1/status` every ten seconds. Both travel
  through the [same-origin proxy](app/api/v1). Pausing live updates stops
  the stream and the polling timer until the visitor resumes.
- [Formatting](lib/format.ts) and [unit conversions](lib/units.ts) preserve
  large Wei and token amounts. [Route helpers](lib/routes.ts) build shareable
  tab URLs and pagination links.
- [Dashboard components](components/dashboard) and the
  [trace tree](components/tx/trace-tree.tsx) use the shared
  [styles](app/styles). The app serves its [artwork](public/assets) and
  Geist fonts locally.

## Check a change

Run the following from `web/`. The browser checks expect a running app.
Use the populated test stack on port `3001` for a production build.

```bash
npm run lint
npm run typecheck
npm run build
npx playwright install chromium
E2E_BASE_URL=http://127.0.0.1:3001 npm run test:e2e
PERF_BASE_URL=http://127.0.0.1:3001 npm run test:perf
```

The [browser tests](e2e) cover keyboard search, theme persistence, narrow
layouts, pause and resume, capability groups and detail pages. Some cases
require a particular node response or an unavailable backend. The
[performance checks](../docs/performance.md) measure the dashboard and block list.

## Serve a standalone build

The [Dockerfile](Dockerfile) packages the server with its static assets.
To run the same output locally after `npm run build`, copy the assets into
the standalone directory and point the server at the test API.

```bash
mkdir -p .next/standalone/public .next/standalone/.next/static
cp -R public/. .next/standalone/public/
cp -R .next/static/. .next/standalone/.next/static/
HOSTNAME=127.0.0.1 PORT=3002 BACKEND_URL=http://127.0.0.1:8081 \
  node .next/standalone/server.js
```

Choose a free port if another frontend is already using `3002`.
