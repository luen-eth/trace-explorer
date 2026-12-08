import Link from "@/components/chain-link";
import { ChainField } from "@/components/chain-context";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CanonicalBadge } from "@/components/badge";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { PageHeading } from "@/components/page-heading";
import { TableSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell } from "@/components/table";
import { TablePagination } from "@/components/table-pagination";
import { TimeAgo } from "@/components/time-ago";
import { getLogs, type LogFilters } from "@/lib/api";
import { MISSING, rowsLabel } from "@/lib/format";
import { buildHref, firstParam, paginationLinks, readCursorState, type SearchParams } from "@/lib/routes";
import type { LogSearchResponse } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

export const metadata = { title: "Event logs" };

const LIMIT = 25;

const FILTER_KEYS: (keyof LogFilters)[] = [
  "address",
  "topic0",
  "topic1",
  "topic2",
  "topic3",
  "from_block",
  "to_block",
];

function readFilters(params: SearchParams): LogFilters {
  const filters: LogFilters = {};
  for (const key of FILTER_KEYS) {
    const value = firstParam(params[key])?.trim();
    if (value) filters[key] = value;
  }
  return filters;
}

function hasFilters(filters: LogFilters): boolean {
  return Object.values(filters).some((value) => typeof value === "string" && value.length > 0);
}

export default async function LogsPage({
  searchParams,
}: {
  searchParams: Promise<SearchParams>;
}) {
  const params = await searchParams;
  const filters = readFilters(params);

  return (
    <>
      <PageHeading
        title="Event logs"
        subtitle="Search indexed logs by contract address, up to four topics and a block range. Every filter is part of the URL."
        testId="page-title"
      />

      <form className="panel filter-form" action="/logs" method="get" aria-label="Log search">
        <ChainField />
        <div className="filter-grid">
          <label className="filter-field">
            <span>Address</span>
            <input name="address" className="mono" defaultValue={filters.address ?? ""} placeholder="0x…" spellCheck={false} />
          </label>
          <label className="filter-field">
            <span>Topic 0</span>
            <input name="topic0" className="mono" defaultValue={filters.topic0 ?? ""} placeholder="0x…" spellCheck={false} />
          </label>
          <label className="filter-field">
            <span>Topic 1</span>
            <input name="topic1" className="mono" defaultValue={filters.topic1 ?? ""} placeholder="0x…" spellCheck={false} />
          </label>
          <label className="filter-field">
            <span>Topic 2</span>
            <input name="topic2" className="mono" defaultValue={filters.topic2 ?? ""} placeholder="0x…" spellCheck={false} />
          </label>
          <label className="filter-field">
            <span>Topic 3</span>
            <input name="topic3" className="mono" defaultValue={filters.topic3 ?? ""} placeholder="0x…" spellCheck={false} />
          </label>
          <label className="filter-field">
            <span>From block</span>
            <input name="from_block" className="mono" defaultValue={filters.from_block ?? ""} placeholder="0" inputMode="numeric" />
          </label>
          <label className="filter-field">
            <span>To block</span>
            <input name="to_block" className="mono" defaultValue={filters.to_block ?? ""} placeholder="latest" inputMode="numeric" />
          </label>
        </div>
        <div className="filter-actions">
          <button type="submit" className="button button-primary">
            Search logs
          </button>
          <Link href="/logs" className="button">
            Clear
          </Link>
        </div>
      </form>

      {hasFilters(filters) ? (
        <Suspense fallback={<TableSkeleton rows={LIMIT} columns={7} label="Loading logs" />}>
          <LogResults filters={filters} params={params} />
        </Suspense>
      ) : (
        <EmptyState title="No filters yet" testId="logs-no-filters">
          An unbounded log query is not sent to the backend. Provide a contract address, a
          topic or a block range to search.
        </EmptyState>
      )}

      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="Log search" />
      </Suspense>
    </>
  );
}

async function LogResults({ filters, params }: { filters: LogFilters; params: SearchParams }) {
  const state = readCursorState(params);
  const result = await getLogs(filters, { limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    return <ErrorState error={result.error} testId="logs-error" />;
  }

  const data: LogSearchResponse = result.data;
  const items = data.items ?? [];

  if (items.length === 0) {
    return (
      <EmptyState title="No logs match these filters" testId="logs-empty">
        The backend found no indexed log for this address, topic set and block range.
      </EmptyState>
    );
  }

  const query: Record<string, string | undefined> = {};
  for (const key of FILTER_KEYS) {
    const value = filters[key];
    if (typeof value === "string" && value.length > 0) query[key] = value;
  }

  const links = paginationLinks({
    pathname: "/logs",
    query,
    state,
    nextCursor: data.next_cursor,
    hasMore: data.has_more,
  });

  return (
    <section className="panel" aria-label="Log results">
      <header className="panel-head">
        <h2 className="panel-title">Results</h2>
        <Link href={buildHref("/logs", query)} className="link">
          permalink
        </Link>
      </header>
      <DataTable
        caption="Matching event logs"
        columns={[
          { key: "block", label: "Block", align: "right" },
          { key: "age", label: "Age" },
          { key: "tx", label: "Tx" },
          { key: "index", label: "Log", align: "right" },
          { key: "address", label: "Address" },
          { key: "summary", label: "Decoded" },
          { key: "topics", label: "Topics" },
          { key: "state", label: "State" },
        ]}
      >
        {items.map((log, index) => (
          <tr key={`${log.tx_hash ?? "log"}-${log.log_index ?? index}`}>
            <NumberCell>
              {typeof log.block_number === "number" ? log.block_number.toLocaleString("en-US") : MISSING}
            </NumberCell>
            <td>
              <TimeAgo timestamp={log.block_timestamp ?? null} />
            </td>
            <td>
              <HashLink hash={log.tx_hash} kind="tx" />
            </td>
            <NumberCell>{log.log_index ?? MISSING}</NumberCell>
            <td>
              <AddressLink address={log.address} />
            </td>
            <td>{log.summary ?? <span className="muted">not decoded</span>}</td>
            <td className="mono topics-cell">
              {(log.topics ?? []).map((topic, topicIndex) => (
                <span key={`${topic}-${topicIndex}`} className="topic" title={topic}>
                  {truncateMiddle(topic, 8, 6)}
                </span>
              ))}
              {(log.topics ?? []).length === 0 ? <span className="muted">{MISSING}</span> : null}
            </td>
            <td>
              <CanonicalBadge canonical={log.canonical} />
            </td>
          </tr>
        ))}
      </DataTable>
      <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(items.length)} />
    </section>
  );
}
