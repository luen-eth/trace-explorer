import Link from "next/link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CopyButton } from "@/components/copy-button";
import { CanonicalBadge, StatusBadge } from "@/components/badge";
import { NotIndexedState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { JsonView, TextBlock } from "@/components/json-view";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { Field, FieldList } from "@/components/stat-card";
import { TabNav } from "@/components/tab-nav";
import { LogsTable } from "@/components/tx/logs-table";
import { UserOperationList } from "@/components/tx/user-ops";
import { StateDiffTable } from "@/components/tx/state-diff";
import { TraceTree } from "@/components/tx/trace-tree";
import { TransfersTable } from "@/components/tx/transfers-table";
import { getBlock, getTransaction, getTransactionStateDiffCached } from "@/lib/api";
import { MISSING, formatCount, formatFeeBreakdown, formatIntegerString, formatInt, formatTimestamp, formatNative, formatGwei } from "@/lib/format";
import { blockPath, firstParam, parseTxTab, txTabPath, TX_TABS, type SearchParams } from "@/lib/routes";
import type { TransactionDetailResponse } from "@/lib/types";

export const dynamic = "force-dynamic";

interface PageProps {
  params: Promise<{ hash: string }>;
  searchParams: Promise<SearchParams>;
}

export async function generateMetadata({ params }: PageProps) {
  const { hash } = await params;
  const short = hash.length > 18 ? `${hash.slice(0, 12)}…${hash.slice(-6)}` : hash;
  return { title: `Transaction ${short}` };
}

export default async function TransactionPage({ params, searchParams }: PageProps) {
  const [{ hash }, rawParams] = await Promise.all([params, searchParams]);
  const tab = parseTxTab(firstParam(rawParams.tab));

  return (
    <>
      <Suspense key={`${hash}:${tab}`} fallback={<DetailSkeleton rows={8} />}>
        <TransactionDetailView hash={hash} tab={tab} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This transaction" />
      </Suspense>
    </>
  );
}

async function BlockTimestamp({ blockNumber }: { blockNumber: number }) {
  const result = await getBlock(String(blockNumber));
  if (!result.ok) {
    return <span className="muted">timestamp unavailable</span>;
  }
  const block = result.data.block;
  return (
    <span className="mono">
      {formatTimestamp(block?.timestamp, block?.iso)}{" "}
      <span className="muted">(from block header)</span>
    </span>
  );
}

function IntText({ value }: { value: string | null | undefined }) {
  return <span className="mono">{formatIntegerString(value) ?? MISSING}</span>;
}

async function TransactionDetailView({ hash, tab }: { hash: string; tab: string }) {
  const [result, stateDiff] = await Promise.all([
    getTransaction(hash),
    getTransactionStateDiffCached(hash),
  ]);

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return <NotIndexedState subject={`Transaction ${hash}`} detail={result.error.message} />;
    }
    if (result.error.kind === "bad_request") {
      return (
        <NotIndexedState
          subject={`Transaction ${hash}`}
          detail="The backend rejected this identifier. A transaction hash is 32 bytes of 0x hex."
        />
      );
    }
    return <ErrorState error={result.error} testId="tx-error" />;
  }

  const data: TransactionDetailResponse = result.data;
  const tx = data.transaction;
  if (!tx || !tx.hash) {
    return <NotIndexedState subject={`Transaction ${hash}`} detail="The backend returned no transaction body." />;
  }
  const txHash = tx.hash;

  const receipt = data.receipt ?? null;
  const breakdown = tx.fee_breakdown ?? null;
  const gasUsed = breakdown?.gas_used ?? tx.gas_used;
  const effectivePrice = breakdown?.effective_gas_price ?? tx.effective_gas_price;
  const fee = formatFeeBreakdown(gasUsed, effectivePrice);
  const logs = data.logs ?? [];
  const transfers = data.token_transfers ?? [];
  const occurrences = data.occurrences ?? [];
  // The tree includes the outer transaction. Only count internal calls once
  // the indexer has returned a complete trace.
  const internalCallCount = data.trace?.complete && data.trace.frames?.length
    ? data.trace.frames.length - (data.trace.frames[0]?.top_level ? 1 : 0)
    : null;

  // The State tab exists only when the node actually serves a diff; when the
  // user lands on ?tab=state anyway, the honest reason is shown instead.
  const state = stateDiff.ok && stateDiff.data.supported ? stateDiff.data : null;
  const stateReason = stateDiff.ok
    ? stateDiff.data.reason ?? "the node did not return a prestate diff"
    : stateDiff.error.message;

  const tabs = TX_TABS.filter((entry) => entry.id !== "state" || state !== null).map(
    (entry) => ({
      href: txTabPath(txHash, entry.id),
      label: entry.label,
      active: entry.id === tab,
      count:
        entry.id === "logs"
          ? logs.length
          : entry.id === "transfers"
            ? transfers.length
            : entry.id === "internal"
              ? internalCallCount
              : null,
    }),
  );

  return (
    <>
      <PageHeading
        title="Transaction"
        testId="tx-title"
        subtitle={
          <span className="heading-meta">
            <span className="mono inline-value">
              <span title={tx.hash}>{tx.hash}</span>
              <CopyButton value={tx.hash} label="Copy transaction hash" compact />
            </span>
            <StatusBadge status={tx.status} />
            <CanonicalBadge canonical={tx.canonical} />
            {typeof tx.block_number === "number" ? (
              <Link href={blockPath(tx.block_number)} className="link mono">
                in block {tx.block_number.toLocaleString("en-US")}
              </Link>
            ) : (
              <span className="muted">pending / not in a block</span>
            )}
          </span>
        }
        actions={
          data.occurrences && data.occurrences.length > 1 ? (
            <span className="badge badge-warn">
              {data.occurrences.length} occurrences of this hash
            </span>
          ) : null
        }
      />

      <TabNav tabs={tabs} label="Transaction sections" />

      {tab === "overview" && (
        <>
          <section className="panel" aria-label="Transaction overview">
            <header className="panel-head">
              <h2 className="panel-title">Overview</h2>
            </header>
            <FieldList>
              <Field label="Status">
                <StatusBadge status={receipt?.status ?? tx.status} />
              </Field>
              <Field label="Block">
                {typeof tx.block_number === "number" ? (
                  <span className="mono">
                    <Link href={blockPath(tx.block_number)} className="link">
                      {tx.block_number.toLocaleString("en-US")}
                    </Link>{" "}
                    <HashLink hash={tx.block_hash} kind="block" />
                  </span>
                ) : (
                  <span className="muted">{MISSING}</span>
                )}
              </Field>
              <Field label="Timestamp">
                {typeof tx.block_number === "number" ? (
                  <Suspense fallback={<span className="muted">loading block header…</span>}>
                    <BlockTimestamp blockNumber={tx.block_number} />
                  </Suspense>
                ) : (
                  <span className="muted">{MISSING}</span>
                )}
              </Field>
              <Field label="From">
                <AddressLink address={tx.from} full />
                {tx.from_label ? <span className="badge badge-neutral"> {tx.from_label}</span> : null}
              </Field>
              <Field label="To">
                {tx.to ? (
                  <span className="mono">
                    <AddressLink address={tx.to} full />
                    {tx.to_label ? <span className="badge badge-neutral"> {tx.to_label}</span> : null}
                  </span>
                ) : tx.created_contract ? (
                  <span className="mono">
                    created <AddressLink address={tx.created_contract} full />
                  </span>
                ) : (
                  <span className="muted">contract creation</span>
                )}
              </Field>
              {Array.isArray(tx.authorization_list) && tx.authorization_list.length > 0 ? (
                <Field label="Authorization list" wide>
                  <span className="mono">
                    {tx.authorization_list.length} authorization(s):{" "}
                    {tx.authorization_list
                      .map((entry: unknown) => {
                        const item = entry as { address?: string; chainId?: string; nonce?: string };
                        return `${item.address ?? "?"} (chain ${item.chainId ?? "?"}, nonce ${item.nonce ?? "?"})`;
                      })
                      .join(", ")}
                  </span>
                </Field>
              ) : null}
              <Field label="Value">
                <span className="mono">
                  {formatNative(tx.value)}{" "}
                  {tx.value_hex ? <span className="muted">({tx.value_hex})</span> : null}
                </span>
              </Field>
              <Field label="Fee">
                <span className="mono">{formatNative(tx.fee)}</span>
              </Field>
              <Field label="Nonce">
                <IntText value={tx.nonce} />
              </Field>
              <Field label="Type">
                <span className="mono">{typeof tx.type === "number" ? tx.type : MISSING}</span>
              </Field>
              <Field label="Method">
                {tx.method ? (
                  <span className="mono" title={tx.method.signature ?? undefined}>
                    {tx.method.name}
                  </span>
                ) : (
                  <span className="muted">not decoded</span>
                )}
              </Field>
              <Field label="Input length">
                <span className="mono">{formatInt(tx.input_len ?? null)} bytes</span>
              </Field>
              <Field label="Transaction index">
                <span className="mono">{formatInt(tx.tx_index ?? null)}</span>
              </Field>
              <Field label="Confirmations">
                <span className="mono">{formatInt(tx.confirmations ?? null)}</span>
              </Field>
            </FieldList>
          </section>

          <section className="panel" aria-label="Fee breakdown">
            <header className="panel-head">
              <h2 className="panel-title">Fee breakdown</h2>
              <span className="badge badge-neutral mono">gasUsed × effectiveGasPrice</span>
            </header>
            <FieldList>
              <Field label="Gas used" wide>
                <IntText value={gasUsed} />
              </Field>
              <Field label="Effective gas price" wide>
                <IntText value={effectivePrice} />
              </Field>
              <Field label="Computed fee" wide>
                <span className="mono">{fee.product}</span>
              </Field>
              <Field label="Formula" wide>
                <span className="mono formula">{fee.formula}</span>
              </Field>
              <Field label="Reported fee">
                <span className="mono">{formatNative(tx.fee)}</span>
              </Field>
              <Field label="Gas limit">
                <IntText value={tx.gas_limit} />
              </Field>
              <Field label="Gas price">
                <span className="mono">{formatGwei(tx.gas_price)}</span>
              </Field>
              <Field label="Max fee per gas">
                <span className="mono">{formatGwei(tx.max_fee_per_gas)}</span>
              </Field>
              <Field label="Max priority fee">
                <span className="mono">{formatGwei(tx.max_priority_fee_per_gas)}</span>
              </Field>
              <Field label="L1 data fee">
                <span className="mono">{formatNative(breakdown?.l1_data_fee)}</span>
              </Field>
              <Field label="Blob fee">
                <span className="mono">{formatNative(breakdown?.blob_fee)}</span>
              </Field>
            </FieldList>
            <p className="panel-note">
              L1 data fee and blob fee are only shown when the backend reports them; this
              explorer never estimates an L2 or blob cost.
            </p>
          </section>

          <section className="panel" aria-label="Calldata">
            <header className="panel-head">
              <h2 className="panel-title">Calldata</h2>
              <span className="badge badge-accent mono">
                selector {tx.selector ?? MISSING}
              </span>
            </header>
            {tx.decoded ? (
              <>
                <p className="panel-note">
                  Decoded by the backend:{" "}
                  <span className="mono">{tx.decoded.name ?? tx.decoded.signature ?? "unnamed"}</span>
                </p>
                <JsonView
                  value={tx.decoded.arguments ?? tx.decoded.parameters ?? tx.decoded}
                  label="Decoded arguments"
                  testId="tx-decoded"
                />
              </>
            ) : (
              <p className="panel-note">
                No selector decode was returned for this call, so only the raw calldata is shown.
              </p>
            )}
            <TextBlock value={tx.input} label="Raw input" emptyLabel="This transaction carried no calldata." />
          </section>
        </>
      )}

      {tab === "internal" && (
        <section className="panel" aria-label="Internal calls">
          <header className="panel-head">
            <h2 className="panel-title">Internal calls</h2>
            {data.trace?.complete === true ? <span className="badge badge-ok">trace complete</span> : null}
          </header>
          <TraceTree trace={data.trace} />
        </section>
      )}

      {tab === "logs" && (
        <section className="panel" aria-label="Event logs">
          <header className="panel-head">
            <h2 className="panel-title">
              Logs <span className="count">{formatCount(receipt?.logs_count ?? logs.length)}</span>
            </h2>
          </header>
          {logs.length === 0 ? (
            <p className="panel-note">This transaction emitted no logs.</p>
          ) : (
            <LogsTable logs={logs} caption={`Event logs of ${tx.hash}`} />
          )}
        </section>
      )}

      {tab === "logs" && <UserOperationList logs={logs} />}

      {tab === "transfers" && (
        <section className="panel" aria-label="Token transfers">
          <header className="panel-head">
            <h2 className="panel-title">Token transfers</h2>
          </header>
          {transfers.length === 0 ? (
            <p className="panel-note">No token transfers were indexed for this transaction.</p>
          ) : (
            <TransfersTable transfers={transfers} caption={`Token transfers of ${tx.hash}`} />
          )}
        </section>
      )}

      {tab === "state" && (
        <section className="panel" aria-label="State diff" data-testid="tx-state-diff">
          <header className="panel-head">
            <h2 className="panel-title">State diff</h2>
            {state ? <span className="badge badge-accent mono">{state.tracer ?? "prestateTracer"}</span> : null}
          </header>
          {state ? (
            <StateDiffTable data={state} />
          ) : (
            <p className="panel-note" data-testid="state-diff-unavailable">
              State diff is not available: {stateReason}. The explorer does not invent a diff.
            </p>
          )}
        </section>
      )}

      {tab === "advanced" && (
        <>
          {occurrences.length > 1 ? (
            <section className="panel" aria-label="Occurrences">
              <header className="panel-head">
                <h2 className="panel-title">Occurrences</h2>
                <span className="badge badge-warn">same hash in several blocks</span>
              </header>
              <ul className="occurrence-list">
                {occurrences.map((occurrence, index) => (
                  <li key={`${occurrence.block_hash ?? "occurrence"}-${index}`}>
                    <span className="mono">
                      block{" "}
                      {typeof occurrence.block_number === "number"
                        ? occurrence.block_number.toLocaleString("en-US")
                        : MISSING}
                    </span>{" "}
                    <HashLink hash={occurrence.block_hash} kind="block" />{" "}
                    <CanonicalBadge canonical={occurrence.canonical} />
                  </li>
                ))}
              </ul>
            </section>
          ) : null}

          <section className="panel" aria-label="Raw transaction and receipt">
            <header className="panel-head">
              <h2 className="panel-title">Raw payloads</h2>
            </header>
            <JsonView value={tx.raw} label="Raw transaction JSON" testId="tx-raw" />
            <JsonView value={receipt?.raw} label="Raw receipt JSON" testId="receipt-raw" />
          </section>
        </>
      )}
    </>
  );
}
