import Link from "next/link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CanonicalBadge, StatusBadge } from "@/components/badge";
import { NotIndexedState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { JsonView } from "@/components/json-view";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell, WeiCell } from "@/components/table";
import { Field, FieldList } from "@/components/stat-card";
import { TimeAgo } from "@/components/time-ago";
import { getBlock } from "@/lib/api";
import {
  MISSING,
  formatBytes,
  formatCount,
  formatIntegerString,
  formatTimestamp,
  formatWei,
} from "@/lib/format";
import { blockHref } from "@/lib/routes";
import type { BlockDetailResponse } from "@/lib/types";

export const dynamic = "force-dynamic";

interface PageProps {
  params: Promise<{ id: string }>;
}

export async function generateMetadata({ params }: PageProps) {
  const { id } = await params;
  return { title: `Block ${id}` };
}

export default async function BlockDetailPage({ params }: PageProps) {
  const { id } = await params;

  return (
    <>
      <Suspense fallback={<DetailSkeleton rows={6} />}>
        <BlockDetail id={id} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This block" />
      </Suspense>
    </>
  );
}

function IntegerText({ value }: { value: string | null | undefined }) {
  return <span className="mono">{formatIntegerString(value) ?? MISSING}</span>;
}

async function BlockDetail({ id }: { id: string }) {
  const result = await getBlock(id);

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return <NotIndexedState subject={`Block ${id}`} detail={result.error.message} />;
    }
    if (result.error.kind === "bad_request") {
      return (
        <NotIndexedState
          subject={`Block ${id}`}
          detail="The backend rejected this block identifier. Use a block number or a 32-byte block hash."
        />
      );
    }
    return <ErrorState error={result.error} testId="block-error" />;
  }

  const data: BlockDetailResponse = result.data;
  const block = data.block;

  if (!block || typeof block.number !== "number") {
    return <NotIndexedState subject={`Block ${id}`} detail="The backend returned no block body." />;
  }

  const transactions = data.transactions ?? [];
  const prev = data.neighbors?.prev ?? null;
  const next = data.neighbors?.next ?? null;

  return (
    <>
      <PageHeading
        title={`Block ${block.number.toLocaleString("en-US")}`}
        testId="block-title"
        subtitle={
          <span className="heading-meta">
            <CanonicalBadge canonical={block.canonical} />
            <span>
              <TimeAgo timestamp={block.timestamp} iso={block.iso} /> ·{" "}
              {formatTimestamp(block.timestamp, block.iso)}
            </span>
          </span>
        }
        actions={
          <nav className="neighbors" aria-label="Adjacent blocks">
            {prev && typeof prev.number === "number" ? (
              <Link href={blockHref(prev)} className="button">
                ← Block {prev.number.toLocaleString("en-US")}
              </Link>
            ) : (
              <span className="button button-disabled" aria-disabled="true">
                ← Previous
              </span>
            )}
            {next && typeof next.number === "number" ? (
              <Link href={blockHref(next)} className="button">
                Block {next.number.toLocaleString("en-US")} →
              </Link>
            ) : (
              <span className="button button-disabled" aria-disabled="true">
                Next →
              </span>
            )}
          </nav>
        }
      />

      <section className="panel" aria-label="Block fields">
        <FieldList>
          <Field label="Hash" wide>
            <HashLink hash={block.hash} kind="block" full />
          </Field>
          <Field label="Parent hash" wide>
            <HashLink hash={block.parent_hash} kind="block" />
          </Field>
          <Field label="Timestamp">
            <span className="mono">{formatTimestamp(block.timestamp, block.iso)}</span>
          </Field>
          <Field label="Transactions">
            <span className="mono">{formatCount(block.tx_count)}</span>
          </Field>
          <Field label="Gas used">
            <IntegerText value={block.gas_used} />
          </Field>
          <Field label="Gas limit">
            <IntegerText value={block.gas_limit} />
          </Field>
          <Field label="Base fee">
            <span className="mono">{formatWei(block.base_fee)}</span>
          </Field>
          <Field label="Producer">
            {block.miner ? <AddressLink address={block.miner} /> : <span className="muted">—</span>}
          </Field>
          <Field label="Difficulty">
            <IntegerText value={block.difficulty} />
          </Field>
          <Field label="Total difficulty">
            <IntegerText value={block.total_difficulty} />
          </Field>
          <Field label="Size">
            <span className="mono">{formatBytes(block.size)}</span>
          </Field>
          <Field label="Blob gas used">
            <IntegerText value={block.blob_gas_used} />
          </Field>
          <Field label="Excess blob gas">
            <IntegerText value={block.excess_blob_gas} />
          </Field>
          <Field label="State root" wide>
            <HashLink hash={block.state_root} kind="plain" />
          </Field>
          <Field label="Transactions root" wide>
            <HashLink hash={block.transactions_root} kind="plain" />
          </Field>
          <Field label="Receipts root" wide>
            <HashLink hash={block.receipts_root} kind="plain" />
          </Field>
          <Field label="Withdrawals root" wide>
            <HashLink hash={block.withdrawals_root} kind="plain" />
          </Field>
          <Field label="Logs bloom" wide>
            <HashLink hash={block.logs_bloom} kind="plain" head={18} tail={10} />
          </Field>
          <Field label="Extra data" wide>
            <span className="mono break">{block.extra_data ?? MISSING}</span>
          </Field>
          <Field label="Mix hash">
            <HashLink hash={block.mix_hash} kind="plain" />
          </Field>
          <Field label="Nonce">
            <span className="mono">{block.nonce ?? MISSING}</span>
          </Field>
          <Field label="Sha3 uncles">
            <HashLink hash={block.sha3_uncles} kind="plain" />
          </Field>
        </FieldList>
      </section>

      <section className="panel" aria-label="Block transactions">
        <header className="panel-head">
          <h2 className="panel-title">
            Transactions <span className="count">{transactions.length}</span>
          </h2>
        </header>
        {transactions.length === 0 ? (
          <p className="panel-note">This block has no transactions.</p>
        ) : (
          <DataTable
            caption={`Transactions in block ${block.number}`}
            columns={[
              { key: "index", label: "#", align: "right" },
              { key: "hash", label: "Hash" },
              { key: "from", label: "From" },
              { key: "to", label: "To" },
              { key: "value", label: "Value (wei)", align: "right" },
              { key: "fee", label: "Fee (wei)", align: "right" },
              { key: "status", label: "Status" },
            ]}
          >
            {transactions.map((tx, index) => (
              <tr key={`${tx.hash ?? "tx"}-${tx.tx_index ?? index}`}>
                <NumberCell>{tx.tx_index ?? index}</NumberCell>
                <td>
                  <HashLink hash={tx.hash} kind="tx" />
                </td>
                <td>
                  <AddressLink address={tx.from} />
                </td>
                <td>
                  {tx.to ? <AddressLink address={tx.to} /> : <span className="muted">contract creation</span>}
                </td>
                <WeiCell value={tx.value} />
                <WeiCell value={tx.fee} />
                <td>
                  <StatusBadge status={tx.status} />
                </td>
              </tr>
            ))}
          </DataTable>
        )}
      </section>

      <section className="panel" aria-label="Raw block">
        <header className="panel-head">
          <h2 className="panel-title">Raw block JSON</h2>
          <span className="badge badge-muted">verbatim from the node</span>
        </header>
        <JsonView value={block.raw} label="Raw block payload" testId="block-raw" />
      </section>
    </>
  );
}
