import Link from "@/components/chain-link";

/**
 * Previous/Next navigation for keyset-paginated lists. Both directions are
 * plain links built from the URL query string, so paging is shareable and
 * survives a reload. `trail` in the URL is what makes "Previous" possible with
 * opaque cursors.
 */
export function TablePagination({
  prev,
  next,
  caption,
}: {
  prev: string | null;
  next: string | null;
  caption?: string;
}) {
  return (
    <nav className="pagination" aria-label="List pagination">
      {prev ? (
        <Link href={prev} rel="prev" className="pagination-link">
          <span aria-hidden="true">←</span> Previous
        </Link>
      ) : (
        <span className="pagination-link pagination-disabled" aria-disabled="true">
          <span aria-hidden="true">←</span> Previous
        </span>
      )}
      <span className="pagination-caption">{caption ?? "Keyset pagination"}</span>
      {next ? (
        <Link href={next} rel="next" className="pagination-link">
          Next <span aria-hidden="true">→</span>
        </Link>
      ) : (
        <span className="pagination-link pagination-disabled" aria-disabled="true">
          Next <span aria-hidden="true">→</span>
        </span>
      )}
    </nav>
  );
}
