import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { VerificationBadge } from "@/components/badge";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { PageHeading } from "@/components/page-heading";
import { TableSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell } from "@/components/table";
import { TablePagination } from "@/components/table-pagination";
import { TabNav } from "@/components/tab-nav";
import { getContracts } from "@/lib/api";
import { MISSING, formatInt, rowsLabel } from "@/lib/format";
import { paginationLinks, readCursorState, type SearchParams } from "@/lib/routes";

export const dynamic = "force-dynamic";

export const metadata = { title: "Contracts" };

const LIMIT = 25;

const TABS = [
  { id: "recent", label: "Recent" },
  { id: "verified", label: "Verified" },
];

function parseTab(value: string | undefined): string {
  return TABS.some((tab) => tab.id === value) ? (value as string) : "recent";
}

export default async function ContractsPage({
  searchParams,
}: {
  searchParams: Promise<SearchParams>;
}) {
  const params = await searchParams;
  const rawTab = Array.isArray(params.tab) ? params.tab[0] : params.tab;
  const tab = parseTab(rawTab);

  return (
    <>
      <PageHeading
        title="Contracts"
        subtitle="Deployed code in the index. Verification is reported by the backend: an ABI alone never implies verified source."
        testId="page-title"
      />
      <TabNav
        label="Contract lists"
        tabs={TABS.map((entry) => ({
          href: `/contracts?tab=${entry.id}`,
          label: entry.label,
          active: entry.id === tab,
        }))}
      />
      <Suspense fallback={<TableSkeleton rows={LIMIT} columns={6} label="Loading contracts" />}>
        <ContractsList params={params} tab={tab} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="Contract list" />
      </Suspense>
    </>
  );
}

async function ContractsList({ params, tab }: { params: SearchParams; tab: string }) {
  const state = readCursorState(params);
  const result = await getContracts(tab, { limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    if (result.error.kind === "bad_request") {
      return (
        <EmptyState title="Unknown contract list">
          The backend only supports the recent and verified contract lists.
        </EmptyState>
      );
    }
    return <ErrorState error={result.error} testId="contracts-error" />;
  }

  const items = result.data.items ?? [];
  if (items.length === 0) {
    return (
      <EmptyState title={tab === "verified" ? "No verified contracts yet" : "No contracts indexed yet"} testId="contracts-empty">
        {tab === "verified"
          ? "No contract in the index has verified source code. That is a real empty result, not a loading state."
          : "The indexer has not stored a contract deployment yet."}
      </EmptyState>
    );
  }

  const links = paginationLinks({
    pathname: "/contracts",
    query: { tab },
    state,
    nextCursor: result.data.next_cursor,
    hasMore: result.data.has_more,
  });

  return (
    <>
      <DataTable
        caption={`Contracts (${tab})`}
        columns={[
          { key: "address", label: "Address" },
          { key: "creator", label: "Creator" },
          { key: "tx", label: "Creation tx" },
          { key: "block", label: "Block", align: "right" },
          { key: "size", label: "Code size", align: "right" },
          { key: "verification", label: "Verification" },
          { key: "token", label: "Token" },
        ]}
      >
        {items.map((contract, index) => (
          <tr key={`${contract.address ?? "contract"}-${index}`}>
            <td>
              <AddressLink address={contract.address} />
            </td>
            <td>
              <AddressLink address={contract.creator} />
            </td>
            <td>
              <HashLink hash={contract.creation_tx_hash} kind="tx" />
            </td>
            <NumberCell>{formatInt(contract.creation_block ?? null)}</NumberCell>
            <NumberCell>{formatInt(contract.code_len ?? null)}</NumberCell>
            <td>
              <VerificationBadge verification={contract.verification} />
            </td>
            <td>
              {contract.is_token === true ? (
                <span className="badge badge-accent">token</span>
              ) : (
                <span className="muted">{MISSING}</span>
              )}
            </td>
          </tr>
        ))}
      </DataTable>
      <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(items.length)} />
    </>
  );
}
