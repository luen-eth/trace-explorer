import Link from "@/components/chain-link";

import { EstimateBadge, SupportBadge } from "@/components/badge";
import { CoverageBanners, CoverageSummaryLine } from "@/components/coverage-banner";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { LiveHead } from "@/components/live-head";
import { Field, FieldList, StatCard } from "@/components/stat-card";
import { getStatusCached } from "@/lib/api";
import { MISSING, formatCount, formatInt, formatPercent, formatTimestamp } from "@/lib/format";

function num(value: number | null | undefined): number | null {
  return typeof value === "number" ? value : null;
}

function text(value: string | null | undefined): string {
  return typeof value === "string" && value.length > 0 ? value : MISSING;
}

export async function DashboardLiveSummary() {
  const result = await getStatusCached();
  if (!result.ok) {
    return <ErrorState error={result.error} testId="dashboard-error" />;
  }

  const { head, indexed } = result.data;
  return (
    <LiveHead
      initialHead={num(head?.number)}
      initialHash={head?.hash ?? null}
      initialIndexed={num(indexed?.number)}
    />
  );
}

/**
 * The network details share the request-scoped snapshot used by the head widget.
 */
export async function OverviewSection() {
  const result = await getStatusCached();
  if (!result.ok) {
    return null;
  }

  const status = result.data;
  const chain = status.chain ?? {};
  const head = status.head ?? {};
  const indexed = status.indexed ?? {};
  const sync = status.sync ?? {};
  const stats = status.stats ?? {};
  const capabilities = status.capabilities ?? {};
  const queues = status.queues ?? {};
  const confirmation = status.confirmation ?? {};

  const headNumber = num(head.number);
  const indexedNumber = num(indexed.number);
  const lag =
    headNumber !== null && indexedNumber !== null ? Math.max(0, headNumber - indexedNumber) : null;

  return (
    <div className="stack">
      <section className="panel" aria-label="Chain identity" data-testid="chain-identity">
        <header className="panel-head">
          <h2 className="panel-title">Chain</h2>
          {status.indexed?.synced === true ? (
            <span className="badge badge-ok">indexer synced</span>
          ) : (
            <span className="badge badge-warn">indexer catching up</span>
          )}
        </header>
        <FieldList>
          <Field label="Label">
            <span className="mono" data-testid="chain-label">
              {text(chain.label)}
            </span>
          </Field>
          <Field label="Chain ID">
            <span className="mono" data-testid="chain-id">
              {formatInt(num(chain.chain_id))}
            </span>
          </Field>
          <Field label="Network ID">
            <span className="mono">{text(chain.network_id)}</span>
          </Field>
          <Field label="Client">
            <span className="mono">{text(chain.client_version)}</span>
          </Field>
          <Field label="Genesis hash" wide>
            <HashLink hash={chain.genesis_hash} kind="plain" />
          </Field>
          <Field label="Instance / resets">
            <span className="mono">
              {formatInt(num(chain.instance_id))} / {formatInt(num(chain.reset_count))}
            </span>
          </Field>
        </FieldList>
      </section>

      <section className="panel" aria-label="Sync progress" data-testid="sync">
        <header className="panel-head">
          <h2 className="panel-title">Sync &amp; head</h2>
          <span className="badge badge-neutral">{text(sync.mode)}</span>
        </header>
        <div className="stat-grid">
          <StatCard
            label="Node head"
            value={formatInt(headNumber)}
            hint={formatTimestamp(head.timestamp, head.iso)}
          />
          <StatCard
            label="Indexed head"
            value={formatInt(indexedNumber)}
            hint={`lag ${formatInt(lag)} blocks`}
            tone={lag !== null && lag > 0 ? "warn" : "ok"}
          />
          <StatCard
            label="Canonical block"
            value={formatInt(num(status.canonical?.number))}
            hint="highest canonical block in the index"
          />
          <StatCard
            label="Backfill progress"
            value={formatPercent(num(sync.progress_pct))}
            hint={`from block ${formatInt(num(sync.backfill_from))} to ${formatInt(num(sync.backfill_to))}`}
          />
        </div>
        <div
          className="progress"
          role="progressbar"
          aria-label="Backfill progress"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={
            typeof sync.progress_pct === "number" ? Math.round(sync.progress_pct) : undefined
          }
        >
          <span
            className="progress-fill"
            style={{
              width: `${Math.min(100, Math.max(0, typeof sync.progress_pct === "number" ? sync.progress_pct : 0))}%`,
            }}
          />
        </div>
        <p className="panel-note">
          Confirmations: {formatInt(num(confirmation.confirmations))} · safe{" "}
          {formatInt(num(confirmation.safe))} · finalized {formatInt(num(confirmation.finalized))}
        </p>
      </section>

      <section className="panel" aria-label="Network statistics" data-testid="network-stats">
        <header className="panel-head">
          <h2 className="panel-title">Measured totals</h2>
          <EstimateBadge isEstimate={stats.is_estimate} />
        </header>
        <div className="stat-grid">
          <StatCard label="Blocks" value={formatCount(num(stats.blocks))} />
          <StatCard label="Transactions" value={formatCount(num(stats.transactions))} />
          <StatCard label="Token transfers" value={formatCount(num(stats.transfers))} />
          <StatCard label="Contracts" value={formatCount(num(stats.contracts))} />
          <StatCard label="Addresses" value={formatCount(num(stats.addresses))} />
          <StatCard label="Tokens" value={formatCount(num(stats.tokens))} />
        </div>
        {stats.is_estimate === true ? (
          <p className="panel-note">
            The backend reports these counters as an estimate; exact figures are not
            measured yet.
          </p>
        ) : null}
      </section>

      <div className="grid-2">
        <section className="panel" aria-label="Coverage" data-testid="coverage-summary">
          <header className="panel-head">
            <h2 className="panel-title">Data coverage</h2>
            <span className="badge badge-neutral">
              <CoverageSummaryLine entries={status.coverage} />
            </span>
          </header>
          <CoverageBanners entries={status.coverage} />
        </section>

        <section className="panel" aria-label="Capabilities" data-testid="capabilities">
          <header className="panel-head">
            <h2 className="panel-title">Node capabilities</h2>
            <Link href="/status" className="button">
              Full status
            </Link>
          </header>
          <div className="stat-grid">
            <StatCard
              label="Supported"
              value={formatInt(num(capabilities.supported))}
              tone="ok"
            />
            <StatCard
              label="Unsupported"
              value={formatInt(num(capabilities.unsupported))}
              tone="bad"
            />
            <StatCard
              label="Unknown"
              value={formatInt(num(capabilities.unknown))}
              tone="warn"
            />
          </div>
          <ul className="capability-mini">
            {(capabilities.items ?? []).slice(0, 4).map((item, index) => (
              <li key={`${item.method ?? "method"}-${index}`}>
                <span className="mono">{item.method ?? MISSING}</span>{" "}
                <SupportBadge status={item.status} />
              </li>
            ))}
          </ul>
          <p className="panel-note">
            RPC reachable: {queues.rpc_ok === true ? "yes" : queues.rpc_ok === false ? "no" : MISSING}
            {" · "}jobs running {formatInt(num(queues.jobs_running))}
            {" · "}pending {formatInt(num(queues.jobs_pending))}
            {" · "}failed {formatInt(num(queues.jobs_failed))}
          </p>
          {queues.last_error ? (
            <p className="panel-note error-text mono">{queues.last_error}</p>
          ) : null}
        </section>
      </div>
    </div>
  );
}
