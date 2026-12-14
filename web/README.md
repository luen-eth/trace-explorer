# EVM Explorer — web frontend

Next.js (App Router) frontend for the Rust indexer in this repository. Every
chain value is fetched **server-side** by `lib/api.ts` from `BACKEND_URL`
(default `http://backend:8080`); the browser only talks to this Next.js server,
including through the streaming proxy at `app/api/v1/[...path]/route.ts`.

## Interface

The dashboard uses the configured chain identity. Ethereum mainnet shows
“Ethereum Explorer” and other networks show “EVM Explorer”. The network menu
links to indexer status. Press `/` to focus search, or filter results by entity
type. The theme follows the system until the visitor sets a preference.

Gas usage, block intervals, transaction counts and base fees come from up to
24 canonical blocks. The transaction total is marked when estimated. A single
request-scoped block list feeds both charts and the six most recent blocks.
Live updates use the existing event stream and status polling. Pause suspends
both until resumed. Icons, the landscape and Geist fonts are served locally.
The UI requires no external market data or Higgsfield account.

## Development

```bash
npm install
BACKEND_URL=http://localhost:8080 npm run dev     # http://localhost:3000
```

Without a reachable backend every page still renders: it shows an explicit
"backend unavailable" state with a retry button. No placeholder chain data is
ever rendered.

```bash
npm run lint       # eslint (flat config, next/core-web-vitals + next/typescript)
npm run typecheck  # tsc --noEmit (strict)
npm run build      # production build (output: standalone, for the Dockerfile)
npm run start      # serve the production build
```

## End-to-end tests

Playwright tests live in `e2e/` and run against a server you start yourself:

```bash
E2E_BASE_URL=http://localhost:3000 npm run test:e2e
```

The tests assert real visible structure (table headers, chain id, navigation,
search) and fail if a page ever prints `undefined` or `NaN`. Tests that need
live data skip themselves when the backend is unreachable, naming the state they
saw instead.

## Layout

- `lib/types.ts` — the whole HTTP contract, one type per endpoint.
- `lib/api.ts` — the only module that talks to the backend; returns a typed
  `ApiResult` and never throws.
- `lib/format.ts` / `lib/units.ts` — bigint-only amount formatting and hex
  conversion. Wei and token amounts are never converted through `Number()`.
- `lib/routes.ts` — link builders, `?tab=` helpers and the cursor trail used by
  keyset pagination.
- `components/` — server components by default; the header, search, theme, live
  head, navigation, time, copy and retry controls use client components.
- `app/globals.css` — hand-written CSS (no framework), split into
  `app/styles/*.css` partials imported in order: design tokens and reset, page
  chrome, layout primitives, tables, explicit states, live/coverage/trace views.

## Docker

`next.config.ts` sets `output: "standalone"`, so the image can run
`.next/standalone/server.js` with `.next/static` and `public/` copied next to it.
`BACKEND_URL` is read at request time on the server.
