import Link from "@/components/chain-link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CopyButton } from "@/components/copy-button";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { MetadataBadge } from "@/components/badge";
import { MetadataPanel } from "@/components/metadata-panel";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { Field, FieldList } from "@/components/stat-card";
import { DataTable, NumberCell } from "@/components/table";
import { TablePagination } from "@/components/table-pagination";
import { getNftCollection } from "@/lib/api";
import { MISSING, formatInt, rowsLabel } from "@/lib/format";
import {
  nftCollectionPath,
  nftTokenPath,
  paginationLinks,
  readCursorState,
  type SearchParams,
} from "@/lib/routes";
import type { NftCollectionResponse } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

const LIMIT = 25;

interface PageProps {
  params: Promise<{ address: string }>;
  searchParams: Promise<SearchParams>;
}

export async function generateMetadata({ params }: PageProps) {
  const { address } = await params;
  return { title: `NFT ${truncateMiddle(address, 8, 6)}` };
}

export default async function NftCollectionPage({ params, searchParams }: PageProps) {
  const [{ address }, rawParams] = await Promise.all([params, searchParams]);

  return (
    <>
      <PageHeading
        title={`NFT collection ${truncateMiddle(address, 8, 6)}`}
        testId="page-title"
        subtitle={
          <span className="inline-value">
            <span className="mono" title={address}>
              {address}
            </span>
            <CopyButton value={address} label="Copy collection address" />
          </span>
        }
      />
      <Suspense fallback={<DetailSkeleton rows={5} />}>
        <CollectionTokens address={address} params={rawParams} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This collection" />
      </Suspense>
    </>
  );
}

async function CollectionTokens({ address, params }: { address: string; params: SearchParams }) {
  const state = readCursorState(params);
  const result = await getNftCollection(address, { limit: LIMIT, cursor: state.cursor });

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return (
        <EmptyState title="Collection not indexed" testId="collection-not-indexed">
          The backend has no NFT collection at this address yet. It may not have been
          detected, or the indexer may still be backfilling.
        </EmptyState>
      );
    }
    return <ErrorState error={result.error} testId="collection-error" />;
  }

  const data: NftCollectionResponse = result.data;
  const collection = data.collection ?? null;
  const items = data.items ?? data.tokens ?? [];
  const links = paginationLinks({
    pathname: nftCollectionPath(address),
    query: {},
    state,
    nextCursor: data.next_cursor,
    hasMore: data.has_more,
  });

  return (
    <div className="stack">
      <MetadataPanel state={collection?.metadata_state ?? null}>
        <FieldList>
          <Field label="Address" wide>
            <AddressLink address={collection?.address ?? address} full />
          </Field>
          <Field label="Name">
            <span>{collection?.name ?? <span className="muted">unnamed</span>}</span>
          </Field>
          <Field label="Symbol">
            <span className="mono">{collection?.symbol ?? <span className="muted">—</span>}</span>
          </Field>
          <Field label="Standard">
            <span>{collection?.standard ?? MISSING}</span>
          </Field>
          <Field label="Tokens indexed">
            <span className="mono">{formatInt(collection?.token_count ?? null)}</span>
          </Field>
        </FieldList>
      </MetadataPanel>

      {data.clamped === true ? (
        <div className="state-box state-indexed">
          <p className="state-title">Range request clamped</p>
          <p className="state-body">
            The backend stores ERC-2309 ownership as ranges and clamps an expansion to 1000
            token ids, so this list may not be exhaustive for a single range.
          </p>
          {data.note ? <p className="state-detail">{data.note}</p> : null}
        </div>
      ) : null}

      <section className="panel" aria-label="Collection tokens">
        <header className="panel-head">
          <h2 className="panel-title">Tokens</h2>
          <span className="badge badge-muted">ERC-2309 ranges are shown as ranges</span>
        </header>
        {items.length === 0 ? (
          <p className="panel-note">No tokens were indexed for this collection.</p>
        ) : (
          <DataTable
            caption="Tokens of this collection"
            columns={[
              { key: "id", label: "Token / range", align: "right" },
              { key: "owner", label: "Owner" },
              { key: "standard", label: "Standard" },
              { key: "since", label: "Owned since", align: "right" },
              { key: "state", label: "Metadata" },
            ]}
          >
            {items.map((item, index) => {
              const isRange = Boolean(item.range_start || item.range_end);
              const idLabel = isRange
                ? `${item.range_start ?? "?"}–${item.range_end ?? "?"}`
                : (item.token_id ?? MISSING);
              return (
                <tr key={`${item.token_id ?? item.range_start ?? "nft"}-${index}`}>
                  <td className="col-right mono">
                    {isRange ? (
                      <span title="ERC-2309 ownership range">{idLabel}</span>
                    ) : item.token_id ? (
                      <Link href={nftTokenPath(address, item.token_id)} className="link">
                        {item.token_id}
                      </Link>
                    ) : (
                      <span className="muted">{MISSING}</span>
                    )}
                  </td>
                  <td>
                    {item.owner ? <AddressLink address={item.owner} /> : <span className="muted">—</span>}
                  </td>
                  <td>{item.standard ?? MISSING}</td>
                  <NumberCell>{formatInt(item.owned_since_block ?? null)}</NumberCell>
                  <td>
                    <MetadataBadge state={item.metadata_state} />
                  </td>
                </tr>
              );
            })}
          </DataTable>
        )}
        <TablePagination prev={links.prev} next={links.next} caption={rowsLabel(items.length)} />
      </section>
    </div>
  );
}
