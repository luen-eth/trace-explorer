import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { MetadataBadge } from "@/components/badge";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { PageHeading } from "@/components/page-heading";
import { TableSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell } from "@/components/table";
import { TablePagination } from "@/components/table-pagination";
import { getTokens } from "@/lib/api";
import { MISSING, formatIntegerString, formatInt, rowsLabel } from "@/lib/format";
import { paginationLinks, readCursorState, type SearchParams } from "@/lib/routes";

export const dynamic = "force-dynamic";

export const metadata = { title: "Tokens" };

const LIMIT = 25;

export default async function TokensPage({
  searchParams,
}: {
  searchParams: Promise<SearchParams>;
}) {
  const params = await searchParams;

  return (
    <>
      <PageHeading
        title="Tokens"
        subtitle="Fungible and non-fungible tokens detected by the indexer. A null decimals value is shown as unknown: it is never assumed to be 18."
        testId="page-title"
      />
      <Suspense fallback={<TableSkeleton rows={LIMIT} columns={7} label="Loading tokens" />}>
        <TokensList params={params} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="Token list" />
      </Suspense>
    </>
  );
}

async function TokensList({ params }: { params: SearchParams }) {
  const state = readCursorState(params);
  const result = await getTokens({ limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    return <ErrorState error={result.error} testId="tokens-error" />;
  }

  const items = result.data.items ?? [];
  if (items.length === 0) {
    return (
      <EmptyState title="No tokens detected yet" testId="tokens-empty">
        The indexer has not detected a token contract yet. Nothing is listed until a
        transfer or an interface probe is observed.
      </EmptyState>
    );
  }

  const links = paginationLinks({
    pathname: "/tokens",
    query: {},
    state,
    nextCursor: result.data.next_cursor,
    hasMore: result.data.has_more,
  });

  return (
    <>
      <DataTable
        caption="Detected token contracts"
        columns={[
          { key: "token", label: "Token" },
          { key: "name", label: "Name" },
          { key: "symbol", label: "Symbol" },
          { key: "standard", label: "Standard" },
          { key: "decimals", label: "Decimals", align: "right" },
          { key: "supply", label: "Total supply (base units)", align: "right" },
          { key: "metadata", label: "Metadata" },
          { key: "first", label: "First seen", align: "right" },
        ]}
      >
        {items.map((token, index) => (
          <tr key={`${token.address ?? "token"}-${index}`}>
            <td>
              <AddressLink address={token.address} />
            </td>
            <td>{token.name ?? <span className="muted">unnamed</span>}</td>
            <td className="mono">{token.symbol ?? <span className="muted">—</span>}</td>
            <td>{token.standard ?? <span className="muted">{MISSING}</span>}</td>
            <td className="col-right mono">
              {typeof token.decimals === "number" ? (
                token.decimals
              ) : (
                <span className="muted" title="The backend could not read decimals for this token.">
                  unknown
                </span>
              )}
            </td>
            <NumberCell>{formatIntegerString(token.total_supply) ?? MISSING}</NumberCell>
            <td>
              <MetadataBadge state={token.metadata_state} />
            </td>
            <NumberCell>{formatInt(token.first_seen_block ?? null)}</NumberCell>
          </tr>
        ))}
      </DataTable>
      <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(items.length)} />
    </>
  );
}
