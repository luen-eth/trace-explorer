import Link from "next/link";
import { redirect } from "next/navigation";
import { Suspense } from "react";

import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { PageHeading } from "@/components/page-heading";
import { SearchForm } from "@/components/search-form";
import { DetailSkeleton } from "@/components/skeleton";
import { search } from "@/lib/api";
import { MISSING, formatInt } from "@/lib/format";
import {
  addressPath,
  blockPath,
  firstParam,
  parseSearchScope,
  type SearchScope,
  tokenPath,
  txPath,
  type SearchParams,
} from "@/lib/routes";
import type { SearchResult, SearchResponse } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

export const metadata = { title: "Search" };

/** Where a single result should send the browser. Never guesses: the type is the backend's. */
function targetFor(result: SearchResult): string | null {
  switch (result.type) {
    case "address":
      return result.address ? addressPath(result.address) : null;
    case "transaction":
      return result.hash ? txPath(result.hash) : null;
    case "block":
      if (typeof result.number === "number") return blockPath(result.number);
      return result.hash ? blockPath(result.hash) : null;
    case "block_number":
      return typeof result.number === "number" ? blockPath(result.number) : null;
    case "token":
      return result.address ? tokenPath(result.address) : null;
    default:
      return null;
  }
}

function labelFor(result: SearchResult): string {
  switch (result.type) {
    case "address":
      return result.is_contract === true ? "contract address" : "address";
    case "transaction":
      return "transaction";
    case "block":
      return "block";
    case "block_number":
      return "block number";
    case "token":
      return result.symbol ? `token ${result.symbol}` : "token";
    default:
      return "result";
  }
}

function primaryText(result: SearchResult): string {
  switch (result.type) {
    case "address":
    case "token":
      return result.address ?? MISSING;
    case "transaction":
      return result.hash ?? MISSING;
    case "block":
      return typeof result.number === "number"
        ? `block ${result.number.toLocaleString("en-US")}`
        : (result.hash ?? MISSING);
    case "block_number":
      return formatInt(result.number ?? null);
    default:
      return MISSING;
  }
}

function secondaryText(result: SearchResult): string | null {
  switch (result.type) {
    case "transaction":
      return typeof result.block_number === "number"
        ? `in block ${result.block_number.toLocaleString("en-US")}`
        : null;
    case "block":
      return result.hash ? truncateMiddle(result.hash, 12, 8) : null;
    case "token":
      return result.name ?? null;
    case "address":
      return result.is_contract === true ? "has code" : "no code";
    default:
      return null;
  }
}

const GROUPS: { type: SearchResult["type"]; label: string }[] = [
  { type: "address", label: "Addresses" },
  { type: "transaction", label: "Transactions" },
  { type: "block", label: "Blocks" },
  { type: "block_number", label: "Block numbers" },
  { type: "token", label: "Tokens" },
];

export default async function SearchPage({
  searchParams,
}: {
  searchParams: Promise<SearchParams>;
}) {
  const params = await searchParams;
  const scope = parseSearchScope(firstParam(params.scope));
  const raw = (firstParam(params.q) ?? "").trim();
  const query = /^#?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)$/.test(raw) ? raw.replace(/[# ,]/g, "") : raw;

  return (
    <>
      <PageHeading
        title="Search results"
        subtitle={
          query ? (
            <span>
              Query: <span className="mono">{query}</span>
            </span>
          ) : (
            "Search by address, transaction hash, block number or token address."
          )
        }
        testId="page-title"
      />
      <SearchForm key={JSON.stringify([query, scope])} defaultValue={query} defaultScope={scope} />
      {query ? (
        <Suspense fallback={<DetailSkeleton rows={4} />}>
          <SearchResults query={query} scope={scope} />
        </Suspense>
      ) : (
        <EmptyState title="No query" testId="search-empty-query">
          Enter a search term in the box above.
        </EmptyState>
      )}
    </>
  );
}

async function SearchResults({ query, scope }: { query: string; scope: SearchScope }) {
  const result = await search(query);

  if (!result.ok) {
    if (result.error.kind === "not_found" || result.error.kind === "bad_request") {
      return (
        <EmptyState title="Nothing matched this query" testId="search-empty">
          The backend has no indexed address, transaction, block or token matching{" "}
          <span className="mono">{query}</span>. Hash types are resolved by querying the
          index, never guessed in the browser.
        </EmptyState>
      );
    }
    return <ErrorState error={result.error} testId="search-error" />;
  }

  const data: SearchResponse = result.data;
  const results = (data.results ?? []).filter(
    (item) => !scope || item.type === scope || (scope === "block" && item.type === "block_number"),
  );

  if (results.length === 0) {
    return (
      <EmptyState title="Nothing matched this query" testId="search-empty">
        No indexed result for <span className="mono">{query}</span> in this category.
        {scope && <> <Link href={`/search?q=${encodeURIComponent(query)}`}>Search all categories</Link></>}
      </EmptyState>
    );
  }

  if (results.length === 1) {
    const only = results[0];
    const target = only ? targetFor(only) : null;
    if (target) redirect(target);
  }

  return (
    <div className="stack" data-testid="search-results">
      {data.kind ? (
        <p className="panel-note">
          The backend classified this query as <span className="mono">{data.kind}</span>.
        </p>
      ) : null}
      {GROUPS.map((group) => {
        const rows = results.filter((item) => item.type === group.type);
        if (rows.length === 0) return null;
        return (
          <section className="panel" key={group.type} aria-label={group.label}>
            <header className="panel-head">
              <h2 className="panel-title">{group.label}</h2>
              <span className="badge badge-neutral">{rows.length}</span>
            </header>
            <ul className="mini-list">
              {rows.map((row, index) => {
                const href = targetFor(row);
                const text = primaryText(row);
                return (
                  <li key={`${group.type}-${index}`}>
                    <span className="badge badge-muted">{labelFor(row)}</span>{" "}
                    {href ? (
                      <Link href={href} className="mono link" title={text}>
                        {text}
                      </Link>
                    ) : (
                      <span className="mono">{text}</span>
                    )}
                    {secondaryText(row) ? (
                      <span className="muted"> · {secondaryText(row)}</span>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </div>
  );
}
