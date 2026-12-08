import { getStatusCached } from "@/lib/api";
import { formatInt } from "@/lib/format";

export async function NetworkSummary() {
  const result = await getStatusCached();
  if (!result.ok) return <p className="network-summary" role="status">Selected network unavailable · coverage unknown</p>;
  const status = result.data;
  const entries = status.coverage ?? [];
  const indexed = status.indexed?.number;
  const checkpoint = status.indexed?.hash;
  const complete = entries.filter((entry) => entry.supported === "supported" && entry.pending === 0
    && entry.failed === 0 && typeof indexed === "number" && (entry.complete_through ?? -1) >= indexed).length;
  return (
    <aside className="network-summary" aria-label="Selected network and coverage" data-testid="network-context">
      <strong>{status.chain?.label ?? "Unnamed network"}</strong>
      <span>Chain {formatInt(status.chain?.chain_id)}</span>
      <span>Requested blocks {formatInt(status.sync?.backfill_from)}–{formatInt(status.sync?.backfill_to)}</span>
      <span>{checkpoint ? `Indexed head ${formatInt(indexed)}` : "No committed checkpoint"}</span>
      <span>Coverage at indexed head: {complete}/{entries.length} data kinds</span>
      {status.sync?.backfill_from && status.sync.backfill_from > 0
        ? <span>History before block {formatInt(status.sync.backfill_from)} is outside this run</span> : null}
    </aside>
  );
}
