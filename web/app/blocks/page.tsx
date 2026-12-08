import Link from "@/components/chain-link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CanonicalBadge } from "@/components/badge";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { PageHeading } from "@/components/page-heading";
import { TableSkeleton } from "@/components/skeleton";
import { TablePagination } from "@/components/table-pagination";
import { DataTable, NumberCell } from "@/components/table";
import { TimeAgo } from "@/components/time-ago";
import { getBlocks } from "@/lib/api";
import { MISSING, formatCount, formatIntegerString, rowsLabel } from "@/lib/format";
import { blockPath, paginationLinks, readCursorState, type SearchParams } from "@/lib/routes";

export const dynamic = "force-dynamic";

export const metadata = { title: "Blocks" };

const LIMIT = 25;

export default async function BlocksPage({
  searchParams,
}: {
  searchParams: Promise<SearchParams>;
}) {
  const params = await searchParams;

  return (
    <>
      <PageHeading
        title="Blocks"
        subtitle="Canonical blocks in the index, newest first. Pagination uses the backend keyset cursor."
        testId="page-title"
      />
      <Suspense
        fallback={<TableSkeleton rows={LIMIT} columns={8} label="Loading blocks" />}
      >
        <BlocksList params={params} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="Block list" />
      </Suspense>
    </>
  );
}

async function BlocksList({ params }: { params: SearchParams }) {
  const state = readCursorState(params);
  const result = await getBlocks({ limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    return <ErrorState error={result.error} testId="blocks-error" />;
  }

  const items = result.data.items ?? [];
  if (items.length === 0) {
    return (
      <EmptyState title="No blocks indexed yet" testId="blocks-empty">
        The indexer has not stored a canonical block yet. Nothing is inferred or filled in.
      </EmptyState>
    );
  }

  const links = paginationLinks({
    pathname: "/blocks",
    query: {},
    state,
    nextCursor: result.data.next_cursor,
    hasMore: result.data.has_more,
  });

  return (
    <>
      <DataTable
        caption="Blocks, newest first"
        columns={[
          { key: "height", label: "Block" },
          { key: "age", label: "Age" },
          { key: "txs", label: "Txs", align: "right" },
          { key: "gasused", label: "Gas used", align: "right" },
          { key: "gaslimit", label: "Gas limit", align: "right" },
          { key: "basefee", label: "Base fee", align: "right" },
          { key: "size", label: "Size", align: "right" },
          { key: "miner", label: "Producer" },
          { key: "state", label: "State" },
        ]}
      >
        {items.map((block, index) => (
          <tr key={`${block.number ?? "block"}-${block.hash ?? index}`}>
            <td className="mono">
              {typeof block.number === "number" ? (
                <Link href={blockPath(block.number)} className="link">
                  {block.number.toLocaleString("en-US")}
                </Link>
              ) : (
                <span className="muted">{MISSING}</span>
              )}
            </td>
            <td>
              <TimeAgo timestamp={block.timestamp} iso={block.iso} />
            </td>
            <NumberCell>{formatCount(block.tx_count)}</NumberCell>
            <NumberCell>{formatIntegerString(block.gas_used) ?? MISSING}</NumberCell>
            <NumberCell>{formatIntegerString(block.gas_limit) ?? MISSING}</NumberCell>
            <NumberCell>{formatIntegerString(block.base_fee) ?? MISSING}</NumberCell>
            <NumberCell>{formatIntegerString(block.size) ?? MISSING}</NumberCell>
            <td>{block.miner ? <AddressLink address={block.miner} /> : <span className="muted">—</span>}</td>
            <td>
              <CanonicalBadge canonical={block.canonical} />
            </td>
          </tr>
        ))}
      </DataTable>
      <TablePagination
        prev={links.prev}
        next={links.next}
        caption={rowsLabel(items.length)}
      />
    </>
  );
}
