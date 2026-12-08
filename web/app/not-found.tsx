import Link from "@/components/chain-link";

export default function NotFound() {
  return (
    <div className="state-box state-empty" data-testid="not-found">
      <h1 className="state-title">Page not found</h1>
      <p className="state-body">
        This route does not exist in the explorer. An indexed block, transaction or address
        is reached through its own URL, for example <span className="mono">/blocks/30</span>{" "}
        or <span className="mono">/txs/0x…</span>.
      </p>
      <p className="state-body">
        If you followed a link from somewhere else, the entity may not be indexed yet: open
        the search box in the header and query it again.
      </p>
      <p className="state-actions">
        <Link href="/" className="button button-primary">
          Back to overview
        </Link>
        <Link href="/status" className="button">
          Indexer status
        </Link>
      </p>
    </div>
  );
}
