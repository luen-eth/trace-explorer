import { getStatusCached } from "@/lib/api";
import { formatInt } from "@/lib/format";

/**
 * States which indexed head the data on this page belongs to. Every chain page
 * is rendered per request (no-store), so this note is always current.
 */
export async function IndexedAsOf({ prefix = "Data shown" }: { prefix?: string }) {
  const status = await getStatusCached();

  if (!status.ok) {
    return (
      <p className="data-note" data-testid="as-of">
        {prefix} as of the indexed head, which is unavailable right now.
      </p>
    );
  }

  const indexed = status.data.indexed;
  const number = typeof indexed?.number === "number" ? indexed.number : null;
  const synced = indexed?.synced;

  return (
    <p className="data-note" data-testid="as-of">
      {prefix} as of indexed block <span className="mono">{formatInt(number)}</span>
      {synced === false ? " — the indexer is still catching up with the node." : ""}
    </p>
  );
}
