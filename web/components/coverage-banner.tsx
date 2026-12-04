import { MISSING, formatInt } from "@/lib/format";
import type { CoverageEntry } from "@/lib/types";

import { SupportBadge } from "./badge";
import { EmptyState } from "./empty-state";

function describe(entry: CoverageEntry): string {
  const kind = entry.kind ?? "unknown";
  const complete =
    typeof entry.complete_through === "number"
      ? `complete through block ${entry.complete_through.toLocaleString("en-US")}`
      : "no complete range reported";

  const parts = [`${kind} coverage: ${complete}`];
  if (typeof entry.pending === "number") parts.push(`${entry.pending.toLocaleString("en-US")} pending`);
  if (typeof entry.failed === "number" && entry.failed > 0) {
    parts.push(`${entry.failed.toLocaleString("en-US")} failed`);
  }
  return parts.join("; ");
}

function toneFor(entry: CoverageEntry): "coverage-ok" | "coverage-warn" | "coverage-bad" {
  if (entry.supported === "unsupported") return "coverage-bad";
  if ((entry.failed ?? 0) > 0 || (entry.pending ?? 0) > 0) return "coverage-warn";
  return "coverage-ok";
}

/** One data-coverage banner: which section is incomplete and by how much. */
export function CoverageBanner({ entry }: { entry: CoverageEntry }) {
  return (
    <li className={`coverage-banner ${toneFor(entry)}`}>
      <span className="coverage-text">{describe(entry)}</span>
      <span className="coverage-tags">
        <SupportBadge status={entry.supported} />
        {typeof entry.as_of_block === "number" ? (
          <span className="coverage-asof">as of block {formatInt(entry.as_of_block)}</span>
        ) : null}
      </span>
      {entry.detail ? <span className="coverage-detail">{entry.detail}</span> : null}
      {entry.supported === "unsupported" ? (
        <span className="coverage-detail">
          This section is a real node limitation for this chain, not missing frontend data.
        </span>
      ) : null}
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
      {complete}/{entries.length} data kinds complete
    </span>
  );
}
