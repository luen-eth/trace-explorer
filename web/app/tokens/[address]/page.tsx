import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CopyButton } from "@/components/copy-button";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { MetadataPanel } from "@/components/metadata-panel";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton, TableSkeleton } from "@/components/skeleton";
import { Field, FieldList } from "@/components/stat-card";
import { Amount } from "@/components/amount";
import { DataTable, NumberCell } from "@/components/table";
import { TablePagination } from "@/components/table-pagination";
import { TransfersTable } from "@/components/tx/transfers-table";
import { getToken, getTokenTransfers } from "@/lib/api";
import { MISSING, formatInt, rowsLabel } from "@/lib/format";
import { paginationLinks, readCursorState, tokenPath, type SearchParams } from "@/lib/routes";
import type { TokenDetailResponse } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

const LIMIT = 25;

interface PageProps {
  params: Promise<{ address: string }>;
  searchParams: Promise<SearchParams>;
}

export async function generateMetadata({ params }: PageProps) {
  const { address } = await params;
  return { title: `Token ${truncateMiddle(address, 8, 6)}` };
}

export default async function TokenPage({ params, searchParams }: PageProps) {
  const [{ address }, rawParams] = await Promise.all([params, searchParams]);

  return (
    <>
      <PageHeading
        title={`Token ${truncateMiddle(address, 8, 6)}`}
        testId="page-title"
        subtitle={
          <span className="inline-value">
            <span className="mono" title={address}>
              {address}
            </span>
            <CopyButton value={address} label="Copy token address" />
          </span>
        }
      />
      <Suspense fallback={<DetailSkeleton rows={7} />}>
        <TokenDetailView address={address} />
      </Suspense>
      <Suspense fallback={<TableSkeleton rows={10} columns={6} label="Loading transfers" />}>
        <TokenTransfersSection address={address} params={rawParams} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This token" />
      </Suspense>
    </>
  );
}

async function TokenDetailView({ address }: { address: string }) {
  const result = await getToken(address);

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return (
        <EmptyState title="Token not indexed" testId="token-not-indexed">
          The backend has no token at this address yet. It may not have been detected, or
          the indexer may still be backfilling.
        </EmptyState>
      );
    }
    return <ErrorState error={result.error} testId="token-error" />;
  }

  const data: TokenDetailResponse = result.data;
  const token = data.token;
  if (!token) {
    return (
      <EmptyState title="Token not indexed" testId="token-not-indexed">
        The backend returned no token record for this address.
      </EmptyState>
    );
  }

  const decimals = typeof token.decimals === "number" ? token.decimals : null;
  const symbol = token.symbol ?? null;
  const holders = data.holders ?? [];
  const supply = data.supply ?? null;
  const detection = token.detection ?? null;

  return (
    <div className="stack">
      <MetadataPanel
        state={token.metadata_state}
        note={
          decimals === null
            ? "The backend could not read decimals for this token. Amounts are shown in base units; 18 is never assumed."
            : null
        }
      >
        <FieldList>
          <Field label="Address" wide>
            <AddressLink address={token.address ?? address} full />
          </Field>
          <Field label="Name">
            <span>{token.name ?? <span className="muted">unnamed</span>}</span>
          </Field>
          <Field label="Symbol">
            <span className="mono">{symbol ?? <span className="muted">—</span>}</span>
          </Field>
          <Field label="Standard">
            <span>{token.standard ?? MISSING}</span>
          </Field>
          <Field label="Decimals">
            <span className="mono">
              {decimals === null ? (
                <span className="muted" title="A null decimals value is never defaulted to 18.">
                  decimals unknown
                </span>
              ) : (
                decimals
              )}
            </span>
          </Field>
          <Field label="Total supply" wide>
            {decimals === null ? (
              <Amount value={token.total_supply} />
            ) : (
              <Amount value={token.total_supply} decimals={decimals} symbol={symbol} />
            )}
          </Field>
          <Field label="First seen block">
            <span className="mono">{formatInt(token.first_seen_block ?? null)}</span>
          </Field>
          <Field label="Confidence">
            <span>{token.confidence ?? MISSING}</span>
          </Field>
          <Field label="Transfers indexed">
            <span className="mono">{formatInt(data.transfers_count ?? null)}</span>
          </Field>
          <Field label="Holders (derived)">
            <span className="mono">{formatInt(data.holder_count ?? null)}</span>
          </Field>
          <Field label="Transfers (24h)">
            <span className="mono">{formatInt(data.transfers_24h ?? null)}</span>
          </Field>
        </FieldList>
      </MetadataPanel>

      <section className="panel" aria-label="Supply">
        <header className="panel-head">
          <h2 className="panel-title">Supply</h2>
          {supply?.source ? <span className="badge badge-neutral mono">{supply.source}</span> : null}
        </header>
        {!supply || supply.value === null || supply.value === undefined ? (
          <p className="panel-note">The backend did not report a total supply read.</p>
        ) : (
          <FieldList>
            <Field label="Value" wide>
              {decimals === null ? (
                <Amount value={supply.value} />
              ) : (
                <Amount value={supply.value} decimals={decimals} symbol={symbol} />
              )}
            </Field>
            <Field label="Source" wide>
              <span className="mono">{supply.source ?? MISSING}</span>
            </Field>
            <Field label="Read at block">
              <span className="mono">{formatInt(supply.block_number ?? null)}</span>
            </Field>
          </FieldList>
        )}
      </section>

      <section className="panel" aria-label="Holders">
        <header className="panel-head">
          <h2 className="panel-title">
            Holders <span className="count">{holders.length}</span>
          </h2>
          <span className="badge badge-muted">source: balanceOf</span>
        </header>
        {holders.length === 0 ? (
          <p className="panel-note">No holders were indexed for this token.</p>
        ) : (
          <DataTable
            caption="Token holders"
            columns={[
              { key: "holder", label: "Holder" },
              { key: "balance", label: "Balance", align: "right" },
              { key: "source", label: "Source" },
              { key: "block", label: "Read at", align: "right" },
            ]}
          >
            {holders.map((holder, index) => (
              <tr key={`${holder.address ?? "holder"}-${index}`}>
                <td>
                  <AddressLink address={holder.address} />
                </td>
                <td className="col-right">
                  {decimals === null ? (
                    <Amount value={holder.balance} />
                  ) : (
                    <Amount value={holder.balance} decimals={decimals} symbol={symbol} />
                  )}
                </td>
                <td>{holder.source ?? MISSING}</td>
                <NumberCell>{formatInt(holder.block_number ?? null)}</NumberCell>
              </tr>
            ))}
          </DataTable>
        )}
        <p className="panel-note">
          Holder balances come from <span className="mono">balanceOf</span> reads at the
          indexed head; they are never computed from transfer history on this page.
        </p>
      </section>

      {detection ? (
        <section className="panel" aria-label="Detection evidence">
          <header className="panel-head">
            <h2 className="panel-title">Detection evidence</h2>
          </header>
          <FieldList>
            <Field label="ERC-165" wide>
              <span className="mono">
                {(() => {
                  const raw: unknown = detection.erc165;
                  const list = Array.isArray(raw)
                    ? raw.filter((item): item is string => typeof item === "string")
                    : raw
                      ? ["0x01ffc9a7"]
                      : [];
                  return list.length === 0 ? "none reported" : list.join(", ");
                })()}
              </span>
            </Field>
          </FieldList>
          {(detection.evidence ?? []).length > 0 ? (
            <ul className="mini-list">
              {(detection.evidence ?? []).map((line, index) => (
                <li key={index} className="mono">
                  {line}
                </li>
              ))}
            </ul>
          ) : (
            <p className="panel-note">No evidence lines were returned for this token.</p>
          )}
        </section>
      ) : null}
    </div>
  );
}

async function TokenTransfersSection({
  address,
  params,
}: {
  address: string;
  params: SearchParams;
}) {
  const state = readCursorState(params);
  const result = await getTokenTransfers(address, { limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return <EmptyState title="No transfers indexed">The backend has no transfer rows for this token.</EmptyState>;
    }
    return <ErrorState error={result.error} testId="token-transfers-error" />;
  }

  const items = result.data.items ?? [];
  const links = paginationLinks({
    pathname: tokenPath(address),
    query: {},
    state,
    nextCursor: result.data.next_cursor,
    hasMore: result.data.has_more,
  });

  return (
    <section className="panel" aria-label="Token transfers">
      <header className="panel-head">
        <h2 className="panel-title">Transfers</h2>
      </header>
      {items.length === 0 ? (
        <p className="panel-note">No transfers were indexed for this token.</p>
      ) : (
        <TransfersTable transfers={items} caption="Transfers of this token" showTx />
      )}
      <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(items.length)} />
    </section>
  );
}
