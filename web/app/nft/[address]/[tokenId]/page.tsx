import Link from "@/components/chain-link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CopyButton } from "@/components/copy-button";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { MetadataBadge } from "@/components/badge";
import { MetadataJson, MetadataPanel } from "@/components/metadata-panel";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { Field, FieldList } from "@/components/stat-card";
import { DataTable, NumberCell } from "@/components/table";
import { TransfersTable } from "@/components/tx/transfers-table";
import { getNftToken } from "@/lib/api";
import { MISSING, formatInt } from "@/lib/format";
import { nftCollectionPath } from "@/lib/routes";
import type { NftDetailResponse, NftOwner } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

interface PageProps {
  params: Promise<{ address: string; tokenId: string }>;
}

export async function generateMetadata({ params }: PageProps) {
  const { address, tokenId } = await params;
  return { title: `NFT ${truncateMiddle(address, 8, 6)} #${tokenId}` };
}

export default async function NftTokenPage({ params }: PageProps) {
  const { address, tokenId } = await params;

  return (
    <>
      <Suspense fallback={<DetailSkeleton rows={8} />}>
        <NftTokenDetail address={address} tokenId={tokenId} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This NFT" />
      </Suspense>
    </>
  );
}

async function NftTokenDetail({ address, tokenId }: { address: string; tokenId: string }) {
  const result = await getNftToken(address, tokenId);

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return (
        <EmptyState title="Token not indexed" testId="nft-not-indexed">
          The backend has no ownership record for this token id yet. It may not have been
          minted, or the indexer may still be backfilling.
        </EmptyState>
      );
    }
    return <ErrorState error={result.error} testId="nft-error" />;
  }

  const data: NftDetailResponse = result.data;
  const nft = data.nft;
  if (!nft) {
    return (
      <EmptyState title="Token not indexed" testId="nft-not-indexed">
        The backend returned no NFT record for this token id.
      </EmptyState>
    );
  }

  const owners: NftOwner[] = data.owners ?? nft.owners ?? [];
  const transfers = data.transfers ?? [];
  const isRange = Boolean(nft.range_start || nft.range_end);
  const title = `Token #${nft.token_id ?? tokenId}`;

  return (
    <>
      <PageHeading
        title={title}
        testId="page-title"
        subtitle={
          <span className="heading-meta">
            <Link href={nftCollectionPath(address)} className="link mono">
              {truncateMiddle(address, 8, 6)}
            </Link>
            {nft.standard ? <span className="badge badge-neutral">{nft.standard}</span> : null}
            <MetadataBadge state={nft.metadata_state} />
          </span>
        }
      />

      <MetadataPanel
        state={nft.metadata_state}
        note={
          nft.metadata_state === "pending"
            ? "Metadata has not been fetched yet; the fields below are what the backend stored at index time."
            : nft.metadata_state === "error"
              ? "The token metadata request failed. The URI below is kept as returned."
              : null
        }
      >
        <FieldList>
          <Field label="Collection" wide>
            <AddressLink address={nft.token ?? address} full />
          </Field>
          <Field label="Token ID">
            <span className="mono inline-value">
              <span>{nft.token_id ?? tokenId}</span>
              <CopyButton value={nft.token_id ?? tokenId} label="Copy token id" compact />
            </span>
          </Field>
          <Field label="Standard">
            <span>{nft.standard ?? MISSING}</span>
          </Field>
          <Field label="Ownership state">
            <span className="mono">{nft.ownership ?? MISSING}</span>
          </Field>
          <Field label="Owned since block">
            <span className="mono">{formatInt(nft.owned_since_block ?? null)}</span>
          </Field>
          <Field label="Metadata state">
            <MetadataBadge state={nft.metadata_state} />
          </Field>
          <Field label="Token URI" wide>
            <span className="mono inline-value break">
              <span>{nft.token_uri ?? MISSING}</span>
              {nft.token_uri ? <CopyButton value={nft.token_uri} label="Copy token URI" compact /> : null}
            </span>
          </Field>
        </FieldList>
        {isRange ? (
          <div className="state-box state-indexed">
            <p className="state-title">ERC-2309 range</p>
            <p className="state-body">
              This ownership row was recorded as a range ({nft.range_start ?? "?"}–
              {nft.range_end ?? "?"}). The backend clamps an expansion of a range to 1000
              token ids, so a single request may return only part of it.
            </p>
          </div>
        ) : null}
      </MetadataPanel>

      <section className="panel" aria-label="Owner">
        <header className="panel-head">
          <h2 className="panel-title">
            {owners.length > 1 ? "Owners (multi-owner)" : "Owner"}
          </h2>
          {nft.standard === "erc1155" ? (
            <span className="badge badge-accent">ERC-1155 balances</span>
          ) : null}
        </header>
        {owners.length > 0 ? (
          <DataTable
            caption="Owners of this token"
            columns={[
              { key: "owner", label: "Owner" },
              { key: "balance", label: "Balance", align: "right" },
              { key: "block", label: "Read at", align: "right" },
            ]}
          >
            {owners.map((owner, index) => (
              <tr key={`${owner.owner ?? "owner"}-${index}`}>
                <td>
                  <AddressLink address={owner.owner} />
                </td>
                <td className="col-right mono">{owner.balance ?? MISSING}</td>
                <NumberCell>{formatInt(owner.block_number ?? null)}</NumberCell>
              </tr>
            ))}
          </DataTable>
        ) : (
          <FieldList>
            <Field label="Owner" wide>
              {nft.owner ? <AddressLink address={nft.owner} full /> : <span className="muted">no owner indexed</span>}
            </Field>
          </FieldList>
        )}
      </section>

      <section className="panel" aria-label="Token metadata payload">
        <header className="panel-head">
          <h2 className="panel-title">Metadata payload</h2>
          <MetadataBadge state={nft.metadata_state} />
        </header>
        <MetadataJson value={nft.metadata} />
      </section>

      <section className="panel" aria-label="Transfers">
        <header className="panel-head">
          <h2 className="panel-title">Transfers</h2>
        </header>
        {transfers.length === 0 ? (
          <p className="panel-note">No transfers were indexed for this token id.</p>
        ) : (
          <TransfersTable transfers={transfers} caption="Transfers of this token id" showTx />
        )}
      </section>
    </>
  );
}
