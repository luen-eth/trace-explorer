import Link from "@/components/chain-link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { BeaconPanel } from "@/components/beacon-panel";
import { Amount } from "@/components/amount";
import { CanonicalBadge, StatusBadge } from "@/components/badge";
import { NotIndexedState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { JsonView } from "@/components/json-view";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell } from "@/components/table";
import { Badge } from "@/components/badge";
import { Field, FieldList } from "@/components/stat-card";
import { TimeAgo } from "@/components/time-ago";
import { getBlock } from "@/lib/api";
import { MISSING, formatBytes, formatCount, formatIntegerString, formatTimestamp, formatGwei, formatNative, hexText } from "@/lib/format";
import { blockHref } from "@/lib/routes";
import type { BlockDetailResponse } from "@/lib/types";

export const dynamic = "force-dynamic";

interface PageProps {
  params: Promise<{ id: string }>;
  searchParams: Promise<{ action?: string }>;
}

export async function generateMetadata({ params }: PageProps) {
  const { id } = await params;
  return { title: `Block ${id}` };
}

export default async function BlockDetailPage({ params, searchParams }: PageProps) {
  const { id } = await params;
  const { action } = await searchParams;

  return (
    <>
      <Suspense fallback={<DetailSkeleton rows={6} />}>
        <BlockDetail id={id} action={action ?? "all"} />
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

async function BlockDetail({ id, action }: { id: string; action: string }) {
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
  const byAction = (name: string) => transactions.filter((tx) => tx.action === name).length;
  const failedCount = transactions.filter((tx) => tx.status === 0).length;
  const ACTION_FILTERS = [
    { id: "all", label: "All", count: () => transactions.length },
    { id: "eth-transfer", label: "ETH Transfer", count: () => byAction("eth_transfer") },
    { id: "token-transfer", label: "Token Transfer", count: () => byAction("token_transfer") },
    { id: "token-approval", label: "Token Approval", count: () => byAction("token_approval") },
    { id: "swap", label: "Swap", count: () => byAction("swap") },
    { id: "contract-creation", label: "Contract Creation", count: () => byAction("contract_creation") },
    { id: "contract-call", label: "Contract Call", count: () => byAction("contract_call") },
    { id: "failed", label: "Failed", count: () => failedCount },
  ];
  const filtered = transactions.filter((tx) => {
    switch (action) {
      case "eth-transfer":
      case "token-transfer":
      case "token-approval":
      case "swap":
      case "contract-creation":
      case "contract-call":
        return tx.action === action.replace("-", "_");
      case "failed":
        return tx.status === 0;
      default:
        return true;
    }
  });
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
          <Field label="Internal txns">
            <span className="mono">{formatCount(block.internal_tx_count ?? null)}</span>
          </Field>
          <Field label="Gas used">
            <IntegerText value={block.gas_used} />
            {block.gas_used_pct ? (
              <span className="muted"> ({Number.parseFloat(block.gas_used_pct).toFixed(2)}%)</span>
            ) : null}
          </Field>
          <Field label="Gas limit">
            <IntegerText value={block.gas_limit} />
            {block.gas_target_pct ? (
              <span className="muted">
                {" "}
                ({Number.parseFloat(block.gas_target_pct) >= 100 ? "+" : ""}
                {(Number.parseFloat(block.gas_target_pct) - 100).toFixed(2)}% vs gas target)
              </span>
            ) : null}
          </Field>
          <Field label="Base fee">
            <span className="mono">{formatGwei(block.base_fee)}</span>
          </Field>
          <Field label="Burnt fees">
            <Amount value={block.burnt_fees} native />
          </Field>
          <Field label="Tips (block reward)">
            <Amount value={block.tips} native />
          </Field>
          <Field label="Total fees">
            <Amount value={block.total_fees} native />
          </Field>
          <Field label="Withdrawals">
            <span className="mono">
              {formatCount(block.withdrawal_count ?? null)}
              {block.withdrawal_total && block.withdrawal_total !== "0" ? (
                <span className="muted"> · {formatNative(block.withdrawal_total)}</span>
              ) : null}
            </span>
          </Field>
          <Field label="Finality">
            <Badge tone={block.finality?.status === "finalized" ? "ok" : "muted"} title={block.finality?.reason ?? undefined}>
              {block.finality?.status === "finalized" ? "finalized"
                : block.finality?.status === "not_finalized" ? "not finalized" : "not available"}
            </Badge>
          </Field>
          <Field label="Producer">
            {block.miner ? (
              <span className="mono">
                <AddressLink address={block.miner} />
                {block.miner_label ? (
                  <span className="badge badge-neutral"> {block.miner_label}</span>
                ) : null}
              </span>
            ) : (
              <span className="muted">—</span>
            )}
          </Field>
          <Field label="Size">
            <span className="mono">{formatBytes(block.size)}</span>
          </Field>
        </FieldList>
        <details className="panel-more" data-testid="block-more-details">
          <summary>More details</summary>
          <FieldList>
            <Field label="Difficulty">
              <IntegerText value={block.difficulty} />
            </Field>
            <Field label="Total difficulty">
              <IntegerText value={block.total_difficulty} />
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
              {hexText(block.extra_data) ? (
                <span className="muted"> “{hexText(block.extra_data)}”</span>
              ) : null}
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
        </details>
      </section>

      <BeaconPanel observation={block.beacon} />

      <section className="panel" aria-label="Block transactions">
        <header className="panel-head">
          <h2 className="panel-title">
            Transactions <span className="count">{filtered.length}</span>
          </h2>
        </header>
        <nav className="action-filter" aria-label="Transaction actions">
          {ACTION_FILTERS.map((entry) => (
            <Link
              key={entry.id}
              href={`${blockHref({ number: block.number })}${entry.id === "all" ? "" : `?action=${entry.id}`}`}
              className={entry.id === action ? "action-chip action-chip-active" : "action-chip"}
              aria-current={entry.id === action ? "page" : undefined}
            >
              {entry.label} <span className="count">{entry.count()}</span>
            </Link>
          ))}
        </nav>
        {transactions.length === 0 ? (
          <p className="panel-note">This block has no transactions.</p>
        ) : (
          <DataTable
            caption={`Transactions in block ${block.number}`}
            columns={[
              { key: "index", label: "#", align: "right" },
              { key: "hash", label: "Hash" },
              { key: "method", label: "Method" },
              { key: "action", label: "Action" },
              { key: "from", label: "From" },
              { key: "to", label: "To" },
              { key: "value", label: "Value", align: "right" },
              { key: "fee", label: "Fee", align: "right" },
              { key: "status", label: "Status" },
            ]}
          >
            {filtered.map((tx, index) => (
              <tr key={`${tx.hash ?? "tx"}-${tx.tx_index ?? index}`}>
                <NumberCell>{tx.tx_index ?? index}</NumberCell>
                <td>
                  <HashLink hash={tx.hash} kind="tx" />
                </td>
                <td className="mono">{tx.method ?? "—"}</td>
                <td className="mono">{tx.action ?? "—"}</td>
                <td>
                  <AddressLink address={tx.from} />
                </td>
                <td>
                  {tx.to ? <AddressLink address={tx.to} /> : <span className="muted">contract creation</span>}
                </td>
                <td className="col-right">
                  <Amount value={tx.value} native />
                </td>
                <td className="col-right">
                  <Amount value={tx.fee} native />
                </td>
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
          <span
            className="badge badge-muted"
            title="The node's block payload as stored; the transaction bodies live in the transactions table, so this copy keeps their hashes."
          >
            transactions as hashes
          </span>
        </header>
        <JsonView value={block.raw} label="Raw block payload" testId="block-raw" />
      </section>
    </>
  );
}
