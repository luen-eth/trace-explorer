import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { TablePagination } from "@/components/table-pagination";
import { rowsLabel } from "@/lib/format";
import { addressPath, paginationLinks, type CursorState } from "@/lib/routes";
import type { AddressTab, ApiError } from "@/lib/types";

export const TAB_LIMIT = 25;

export function errorFor(error: ApiError, testId: string) {
  if (error.kind === "not_found") {
    return (
      <EmptyState title="Nothing indexed for this tab yet">
        The backend has no rows for this address in this section. It may still be
        backfilling.
      </EmptyState>
    );
  }
  return <ErrorState error={error} testId={testId} />;
}

export function TabEmpty({ what }: { what: string }) {
  return (
    <EmptyState title={`No ${what} indexed`}>
      The indexer has no rows in this section for this address.
    </EmptyState>
  );
}

export function Pagination({
  address,
  tab,
  state,
  nextCursor,
  hasMore,
  count,
}: {
  address: string;
  tab: AddressTab;
  state: CursorState;
  nextCursor: string | null | undefined;
  hasMore: boolean | null | undefined;
  count: number;
}) {
  const links = paginationLinks({
    pathname: addressPath(address),
    query: { tab: tab === "transactions" ? undefined : tab },
    state,
    nextCursor,
    hasMore,
  });
  return <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(count)} />;
}
