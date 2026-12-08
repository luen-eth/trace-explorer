import { Suspense } from "react";

import { EstimateBadge, SupportBadge } from "@/components/badge";
import { CoverageBanners } from "@/components/coverage-banner";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { Field, FieldList, StatCard } from "@/components/stat-card";
import { DataTable } from "@/components/table";
import { getStatus } from "@/lib/api";
import { MISSING, formatInt, formatPercent, formatTimestamp, percentageOf } from "@/lib/format";
import { blockPath } from "@/lib/routes";
import type { StatusResponse } from "@/lib/types";
import Link from "@/components/chain-link";

export const dynamic = "force-dynamic";

export const metadata = { title: "Indexer status" };

export default function StatusPage() {
  return (
    <>
      <PageHeading
        title="Indexer status"
        subtitle="What the indexer and its node can do right now. Unsupported features are real node limitations, not missing frontend work."
        testId="page-title"
      />
      <Suspense fallback={<DetailSkeleton rows={10} />}>
        <StatusView />
      </Suspense>
    </>
  );
}

async function StatusView() {
  const result = await getStatus();
  if (!result.ok) {
    return <ErrorState error={result.error} testId="status-error" />;
  }

  const status: StatusResponse = result.data;
  const chain = status.chain ?? {};
  const head = status.head ?? {};
  const indexed = status.indexed ?? {};
  const sync = status.sync ?? {};
  const queues = status.queues ?? {};
  const capabilities = status.capabilities ?? {};
  const items = capabilities.items ?? [];
  const coverage = status.coverage ?? [];
  const stats = status.stats ?? {};
  const confirmation = status.confirmation ?? {};

  const headNumber = typeof head.number === "number" ? head.number : null;
  const indexedNumber = typeof indexed.number === "number" ? indexed.number : null;
  const lag = headNumber !== null && indexedNumber !== null ? Math.max(0, headNumber - indexedNumber) : null;
  const syncedPct = percentageOf(indexedNumber, headNumber);

  return (
    <div className="stack">
      <section className="panel" aria-label="Head and sync" data-testid="status-summary">
        <header className="panel-head">
          <h2 className="panel-title">Head and sync</h2>
          {indexed.synced === true ? (
            <span className="badge badge-ok">synced</span>
          ) : (
            <span className="badge badge-warn">catching up</span>
          )}
        </header>
        <div className="stat-grid">
          <StatCard
            label="Node head"
            value={formatInt(headNumber)}
            hint={formatTimestamp(head.timestamp, head.iso)}
          />
          <StatCard label="Indexed head" value={formatInt(indexedNumber)} hint={`lag ${formatInt(lag)}`} />
          <StatCard label="Synced" value={formatPercent(syncedPct)} hint="indexed ÷ node head" />
          <StatCard label="Sync mode" value={sync.mode ?? MISSING} />
        </div>
        <FieldList>
          <Field label="Head hash" wide>
            <HashLink hash={head.hash} kind="block" />
          </Field>
          <Field label="Indexed hash" wide>
            <HashLink hash={indexed.hash} kind="block" />
          </Field>
          <Field label="Backfill" wide>
            <span className="mono">
              from {formatInt(sync.backfill_from ?? null)} to {formatInt(sync.backfill_to ?? null)} ·{" "}
              {formatPercent(sync.progress_pct ?? null)}
            </span>
          </Field>
          <Field label="Confirmations">
            <span className="mono">
              confirmations {formatInt(confirmation.confirmations ?? null)} · safe{" "}
              {formatInt(confirmation.safe ?? null)} · finalized{" "}
              {formatInt(confirmation.finalized ?? null)}
            </span>
          </Field>
        </FieldList>
      </section>

      <section className="panel" aria-label="Capabilities" data-testid="status-capabilities">
        <header className="panel-head">
          <h2 className="panel-title">Node capabilities</h2>
          <span className="badge badge-neutral">
            {formatInt(capabilities.supported ?? null)} supported ·{" "}
            {formatInt(capabilities.unsupported ?? null)} unsupported ·{" "}
            {formatInt(capabilities.unknown ?? null)} unknown
          </span>
        </header>
        {items.length === 0 ? (
          <p className="panel-note">No capability has been probed yet.</p>
        ) : (
          <DataTable
            caption="Probed node capabilities"
            columns={[
              { key: "method", label: "Method" },
              { key: "variant", label: "Variant" },
              { key: "status", label: "Status" },
              { key: "detail", label: "Detail" },
              { key: "probed", label: "Probed at" },
            ]}
          >
            {items.map((item, index) => (
              <tr key={`${item.method ?? "method"}-${index}`}>
                <td className="mono">{item.method ?? MISSING}</td>
                <td className="mono">{item.variant ?? MISSING}</td>
                <td>
                  <SupportBadge status={item.status} />
                </td>
                <td>{item.detail ?? <span className="muted">—</span>}</td>
                <td className="mono">{item.probed_at ?? MISSING}</td>
              </tr>
            ))}
          </DataTable>
        )}
        <p className="panel-note">
          An unsupported capability means the node does not implement it. The explorer does
          not show substitute data for it.
        </p>
      </section>

      <section className="panel" aria-label="Coverage" data-testid="status-coverage">
        <header className="panel-head">
          <h2 className="panel-title">Coverage per data kind</h2>
        </header>
        <CoverageBanners entries={coverage} testId="status-coverage-list" />
      </section>

      <div className="grid-2">
        <section className="panel" aria-label="Queues">
          <header className="panel-head">
            <h2 className="panel-title">Queues</h2>
            <span className={queues.rpc_ok === true ? "badge badge-ok" : "badge badge-bad"}>
              RPC {queues.rpc_ok === true ? "reachable" : queues.rpc_ok === false ? "down" : "unknown"}
            </span>
          </header>
          <FieldList>
            <Field label="Jobs pending">
              <span className="mono">{formatInt(queues.jobs_pending ?? null)}</span>
            </Field>
            <Field label="Jobs running">
              <span className="mono">{formatInt(queues.jobs_running ?? null)}</span>
            </Field>
            <Field label="Jobs failed">
              <span className="mono">{formatInt(queues.jobs_failed ?? null)}</span>
            </Field>
            <Field label="Last error" wide>
              <span className={queues.last_error ? "mono error-text" : "mono muted"}>
                {queues.last_error ?? "none reported"}
              </span>
            </Field>
          </FieldList>
        </section>

        <section className="panel" aria-label="Indexed totals">
          <header className="panel-head">
            <h2 className="panel-title">Indexed totals</h2>
            <EstimateBadge isEstimate={stats.is_estimate} />
          </header>
          <FieldList>
            <Field label="Blocks">
              <span className="mono">{formatInt(stats.blocks ?? null)}</span>
            </Field>
            <Field label="Transactions">
              <span className="mono">{formatInt(stats.transactions ?? null)}</span>
            </Field>
            <Field label="Token transfers">
              <span className="mono">{formatInt(stats.transfers ?? null)}</span>
            </Field>
            <Field label="Contracts">
              <span className="mono">{formatInt(stats.contracts ?? null)}</span>
            </Field>
            <Field label="Addresses">
              <span className="mono">{formatInt(stats.addresses ?? null)}</span>
            </Field>
            <Field label="Tokens">
              <span className="mono">{formatInt(stats.tokens ?? null)}</span>
            </Field>
          </FieldList>
        </section>
      </div>

      <section className="panel" aria-label="Instance">
        <header className="panel-head">
          <h2 className="panel-title">Instance</h2>
          {indexedNumber !== null ? (
            <Link href={blockPath(indexedNumber)} className="link">
              newest block →
            </Link>
          ) : null}
        </header>
        <FieldList>
          <Field label="Chain label">
            <span className="mono">{chain.label ?? MISSING}</span>
          </Field>
          <Field label="Chain ID">
            <span className="mono">{formatInt(chain.chain_id ?? null)}</span>
          </Field>
          <Field label="Network ID">
            <span className="mono">{chain.network_id ?? MISSING}</span>
          </Field>
          <Field label="Client">
            <span className="mono">{chain.client_version ?? MISSING}</span>
          </Field>
          <Field label="Genesis hash" wide>
            <HashLink hash={chain.genesis_hash} kind="plain" />
          </Field>
          <Field label="Instance id">
            <span className="mono">{formatInt(chain.instance_id ?? null)}</span>
          </Field>
          <Field label="Reset count">
            <span className="mono">{formatInt(chain.reset_count ?? null)}</span>
          </Field>
        </FieldList>
        <p className="panel-note">
          A non-zero reset count means the node was reset (for example a restarted dev
          chain) and the indexer re-indexed from an earlier state.
        </p>
      </section>
    </div>
  );
}
