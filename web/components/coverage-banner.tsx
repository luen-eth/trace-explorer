import { MISSING, formatInt } from "@/lib/format";
import type { CoverageEntry } from "@/lib/types";

import { SupportBadge } from "./badge";
import { EmptyState } from "./empty-state";
import { Icon } from "./icon";

function describe(entry: CoverageEntry): string {
  const through = entry.complete_through;
  const parts = [typeof through === "number" ? `Through block ${formatInt(through)}` : "No complete range"];
  if (typeof entry.as_of_block === "number" && entry.as_of_block !== through) {
    parts.push(`as of block ${formatInt(entry.as_of_block)}`);
  }
  if (typeof entry.pending === "number") parts.push(`${formatInt(entry.pending)} pending`);
  if (entry.failed) parts.push(`${formatInt(entry.failed)} failed`);
  return parts.join(" · ");
}

export function CoverageBanner({ entry }: { entry: CoverageEntry }) {
  const kind = entry.kind || "unknown";
  const icon = kind === "metadata" || kind === "token" || kind === "trace" ? kind : "blocks";
  return (
    <li className="coverage-banner">
      <span className="coverage-icon"><Icon name={icon} size={19} /></span>
      <div>
        <p className="coverage-kind">{kind}</p>
        <p className={entry.failed ? "error-text" : "muted"}>{describe(entry)}</p>
      </div>
      <SupportBadge status={entry.supported} />
      {entry.detail && <p className="coverage-detail">{entry.detail}</p>}
      {entry.supported === "unsupported" && (
        <p className="coverage-detail">The node does not support this data kind on this chain.</p>
      )}
    </li>
  );
}

export function CoverageBanners({
  entries,
  testId = "coverage",
}: {
  entries: CoverageEntry[] | undefined;
  testId?: string;
}) {
  if (!entries || entries.length === 0) {
    return (
      <EmptyState title="No coverage report yet" testId={testId}>
        The indexer has not reported coverage for any data kind yet.
      </EmptyState>
    );
  }

  return (
    <ul className="coverage-list" data-testid={testId}>
      {entries.map((entry, index) => (
        <CoverageBanner key={`${entry.kind ?? "kind"}-${index}`} entry={entry} />
      ))}
    </ul>
  );
}

export function CoverageSummaryLine({
  entries,
}: {
  entries: CoverageEntry[] | undefined;
}) {
  if (!entries || entries.length === 0) return <span className="muted">{MISSING}</span>;
  const incomplete = entries.filter(
    (entry) => entry.supported !== "supported" || (entry.pending ?? 0) > 0 || (entry.failed ?? 0) > 0,
  );
  const complete = entries.length - incomplete.length;
  return (
    <span>
      {complete}/{entries.length} complete
    </span>
  );
}
