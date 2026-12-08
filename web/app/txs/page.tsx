import Link from "@/components/chain-link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { StatusBadge } from "@/components/badge";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { PageHeading } from "@/components/page-heading";
import { TableSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell, WeiCell } from "@/components/table";
import { TablePagination } from "@/components/table-pagination";
import { TimeAgo } from "@/components/time-ago";
import { getTransactions } from "@/lib/api";
import { MISSING, rowsLabel } from "@/lib/format";
import { blockPath, paginationLinks, readCursorState, type SearchParams } from "@/lib/routes";

export const dynamic = "force-dynamic";

export const metadata = { title: "Transactions" };

const LIMIT = 25;

export default async function TransactionsPage({
  searchParams,
}: {
  searchParams: Promise<SearchParams>;
}) {
  const params = await searchParams;

  return (
    <>
      <PageHeading
        title="Transactions"
        subtitle="Canonical transactions in the index, newest first. The cursor is the opaque <block>:<tx index> keyset from the backend."
        testId="page-title"
      />
      <Suspense fallback={<TableSkeleton rows={LIMIT} columns={7} label="Loading transactions" />}>
        <TransactionsList params={params} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="Transaction list" />
      </Suspense>
    </>
  );
}

async function TransactionsList({ params }: { params: SearchParams }) {
  const state = readCursorState(params);
  const result = await getTransactions({ limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    return <ErrorState error={result.error} testId="transactions-error" />;
  }

  const items = result.data.items ?? [];
  if (items.length === 0) {
    return (
      <EmptyState title="No transactions indexed yet" testId="transactions-empty">
        The indexer has not stored a transaction yet. Nothing is inferred and no row is
        filled with placeholder values.
      </EmptyState>
    );
  }

  const links = paginationLinks({
    pathname: "/txs",
    query: {},
    state,
    nextCursor: result.data.next_cursor,
    hasMore: result.data.has_more,
  });

  return (
    <>
      <DataTable
        caption="Transactions, newest first"
        columns={[
          { key: "hash", label: "Hash" },
          { key: "block", label: "Block", align: "right" },
          { key: "age", label: "Age" },
          { key: "from", label: "From" },
          { key: "to", label: "To" },
          { key: "value", label: "Value (wei)", align: "right" },
          { key: "fee", label: "Fee (wei)", align: "right" },
          { key: "type", label: "Type", align: "right" },
          { key: "status", label: "Status" },
        ]}
      >
        {items.map((tx, index) => (
          <tr key={`${tx.hash ?? "tx"}-${index}`}>
            <td>
              <HashLink hash={tx.hash} kind="tx" />
            </td>
            <td className="mono">
              {typeof tx.block_number === "number" ? (
                <Link href={blockPath(tx.block_number)} className="link">
                  {tx.block_number.toLocaleString("en-US")}
                </Link>
              ) : (
                <span className="muted">{MISSING}</span>
              )}
            </td>
            <td>
              <TimeAgo timestamp={tx.timestamp} iso={tx.iso} />
            </td>
            <td>
              <AddressLink address={tx.from} />
            </td>
            <td>
              {tx.to ? (
                <AddressLink address={tx.to} />
              ) : tx.created_contract ? (
                <Link href={`/contracts/${encodeURIComponent(tx.created_contract)}`} className="link">
                  created contract
                </Link>
              ) : (
                <span className="muted">contract creation</span>
              )}
            </td>
            <WeiCell value={tx.value} />
            <WeiCell value={tx.fee} />
            <NumberCell>{typeof tx.type === "number" ? tx.type : MISSING}</NumberCell>
            <td>
              <StatusBadge status={tx.status} />
            </td>
          </tr>
        ))}
      </DataTable>
      <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(items.length)} />
    </>
  );
}
