import Link from "next/link";

import { RpcBadge } from "@/components/badge";
import { Icon } from "@/components/icon";
import { LinkedSection } from "@/components/linked-section";
import { formatInt, MISSING } from "@/lib/format";
import type { Capabilities, CapabilityItem, Queues } from "@/lib/types";

const states = ["supported", "unsupported", "unknown"] as const;

// A check applies to a method and variant. Group only within one support state.
function groupMethods(items: CapabilityItem[]) {
  const methods = new Map<string, string[]>();
  for (const item of items) {
    const method = item.method || MISSING;
    const variants = methods.get(method) ?? [];
    if (item.variant) variants.push(item.variant);
    methods.set(method, variants);
  }
  return methods;
}

function CheckResults({ capabilities }: { capabilities: Capabilities }) {
  const { items = [], probed, note } = capabilities;
  const groups = states.map((status) => {
    const matches = items.filter((item) => (item.status ?? "unknown") === status);
    const count = capabilities[status] ?? (items.length ? matches.length : null);
    return { status, count, methods: groupMethods(matches) };
  });
  const total = groups.reduce((sum, { count }) => sum + (count ?? 0), 0);

  if (probed === false || total === 0) {
    return <p className="panel-note">{note || "No capability checks reported yet."}</p>;
  }

  const complete = groups.every(({ count }) => count !== null);
  return (
    <div className="cap-results">
      {complete && (
        <div className="cap-ring">
          <svg viewBox="0 0 100 100" fill="none" strokeWidth="9" aria-hidden="true">
            {groups.map(({ status, count }, index) => {
              if (!count) return null;
              const start = groups.slice(0, index).reduce((sum, g) => sum + (g.count ?? 0), 0);
              const share = count / total * 100;
              const gap = count === total ? 0 : Math.min(1, share / 3);
              return (
                <circle
                  key={status} cx="50" cy="50" r="44" pathLength="100"
                  stroke={`var(--cap-${status})`}
                  strokeDasharray={`${share - gap} 100`}
                  strokeDashoffset={-(start / total * 100 + gap / 2)}
                />
              );
            })}
          </svg>
          <strong>{formatInt(total)}</strong>
          <span>{total === 1 ? "Check" : "Checks"}</span>
        </div>
      )}
      <div className="cap-legend">
        {groups.map(({ status, count, methods }) => {
          const label = (
            <>
              <span className="dot" style={{ background: `var(--cap-${status})` }} />
              <span>{status[0]?.toUpperCase()}{status.slice(1)}</span>
              <strong>{formatInt(count)}</strong>
              {complete && <span className="cap-share">{Math.round((count ?? 0) / total * 100)}%</span>}
            </>
          );
          if (!methods.size) return <div key={status} className="cap-row">{label}</div>;
          return (
            <details key={status} name="capability-state" data-status={status}>
              <summary className="cap-row">{label}<Icon name="down" size={15} /></summary>
              <ul className="cap-methods" aria-label={`RPC methods (${status})`} tabIndex={0}>
                {Array.from(methods, ([method, variants]) => (
                  <li key={method}>
                    <code>{method}</code>
                    {variants.length > 0 && <span>{variants.join(" · ")}</span>}
                  </li>
                ))}
              </ul>
            </details>
          );
        })}
      </div>
    </div>
  );
}

function JobQueue({ queues }: { queues: Queues }) {
  const jobs = [
    ["Running", queues.jobs_running],
    ["Pending", queues.jobs_pending],
    ["Failed", queues.jobs_failed],
  ] as const;
  return (
    <>
      <div className="cap-queue">
        <span><Icon name="queue" size={16} /> Job queue</span>
        <dl aria-label="Job queue">
          {jobs.map(([label, count]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd className={label === "Failed" && count ? "error-text" : undefined}>{formatInt(count)}</dd>
            </div>
          ))}
        </dl>
        <RpcBadge reachable={queues.rpc_ok} />
      </div>
      {queues.last_error && <p className="panel-note error-text">Last error <code>{queues.last_error}</code></p>}
    </>
  );
}

export function NodeCapabilities({ capabilities = {}, queues }: {
  capabilities?: Capabilities;
  queues?: Queues;
}) {
  return (
    <LinkedSection id="capabilities" className="panel cap-panel" aria-label="Capabilities" data-testid="capabilities">
      <header className="panel-head">
        <h2 className="panel-title">Node capabilities</h2>
        <Link href="/status#node-capabilities" className="activity-link">
          Full status <Icon name="right" size={16} />
        </Link>
      </header>
      <CheckResults capabilities={capabilities} />
      {queues && <JobQueue queues={queues} />}
    </LinkedSection>
  );
}
