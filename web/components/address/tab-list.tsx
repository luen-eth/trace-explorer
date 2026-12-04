import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { Amount } from "@/components/amount";
import { StatusBadge } from "@/components/badge";
import { HashLink } from "@/components/hash-link";
import { TableSkeleton } from "@/components/skeleton";
import { DataTable, NumberCell } from "@/components/table";
import { TabNav } from "@/components/tab-nav";
import { TimeAgo } from "@/components/time-ago";
import { TransfersTable } from "@/components/tx/transfers-table";
import { LogsTable } from "@/components/tx/logs-table";
import { getAddressCached, getAddressTab } from "@/lib/api";
import { MISSING, formatInt, formatIntegerString } from "@/lib/format";
import { ADDRESS_TABS, addressTabPath, type CursorState } from "@/lib/routes";
import type { AddressTab } from "@/lib/types";

import { Pagination, TAB_LIMIT as LIMIT, TabEmpty, errorFor } from "./tab-common";

/** Tab navigation is a set of links (`?tab=`), and each tab keeps its own cursor. */
export async function AddressTabsSection({
  address,
  tab,
  state,
}: {
  address: string;
  tab: AddressTab;
  state: CursorState;
}) {
  const info = await getAddressCached(address);
  const counters = info.ok ? (info.data.counters ?? {}) : {};
  const counts: Record<AddressTab, number | null> = {
    transactions: counters.transactions ?? null,
    internal: counters.internal ?? null,
    "token-transfers": counters.token_transfers ?? null,
    tokens: info.ok ? (info.data.tokens?.length ?? null) : null,
    nfts: info.ok ? (info.data.nfts?.length ?? null) : null,
    creations: counters.creations ?? null,
    logs: counters.logs ?? null,
  };

  return (
    <section className="panel" aria-label="Address activity">
      <TabNav
        label="Address activity sections"
        tabs={ADDRESS_TABS.map((entry) => ({
          href: addressTabPath(address, entry.id),
          label: entry.label,
          active: entry.id === tab,
          count: counts[entry.id],
        }))}
      />
      <Suspense fallback={<TableSkeleton rows={10} columns={6} label="Loading rows" />}>
        {tab === "transactions" ? <TransactionsTab address={address} state={state} /> : null}
        {tab === "internal" ? <InternalTab address={address} state={state} /> : null}
        {tab === "token-transfers" ? <TransfersTab address={address} state={state} /> : null}
        {tab === "tokens" ? <TokensTab address={address} state={state} /> : null}
        {tab === "nfts" ? <NftsTab address={address} state={state} /> : null}
        {tab === "creations" ? <CreationsTab address={address} state={state} /> : null}
        {tab === "logs" ? <LogsTab address={address} state={state} /> : null}
      </Suspense>
    </section>
  );
}

async function TransactionsTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "transactions", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-transactions-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="transactions" />;

  return (
    <>
      <DataTable
        caption="Transactions of this address"
        columns={[
          { key: "hash", label: "Hash" },
          { key: "block", label: "Block", align: "right" },
          { key: "age", label: "Age" },
          { key: "method", label: "Method" },
          { key: "direction", label: "Direction" },
          { key: "from", label: "From" },
          { key: "to", label: "To" },
          { key: "value", label: "Value", align: "right" },
          { key: "status", label: "Status" },
        ]}
      >
        {items.map((tx, index) => (
          <tr key={`${tx.hash ?? "tx"}-${index}`}>
            <td>
              <HashLink hash={tx.hash} kind="tx" />
            </td>
            <NumberCell>
              {typeof tx.block_number === "number" ? tx.block_number.toLocaleString("en-US") : MISSING}
            </NumberCell>
            <td>
              <TimeAgo timestamp={tx.timestamp} iso={tx.iso} />
            </td>
            <td className="mono">{tx.method ?? "transfer"}</td>
            <td>
              <span className={tx.direction === "out" ? "badge badge-warn" : "badge badge-neutral"}>
                {tx.direction === "out" ? "OUT" : "IN"}
              </span>
            </td>
            <td>
              <AddressLink address={tx.from} />
            </td>
            <td>
              {tx.to ? <AddressLink address={tx.to} /> : <span className="muted">contract creation</span>}
            </td>
            <td className="col-right">
              <Amount value={tx.value} native />
            </td>
            <td>
              <StatusBadge status={tx.status} />
            </td>
          </tr>
        ))}
      </DataTable>
      <Pagination
        address={address}
        tab="transactions"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}

async function InternalTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "internal", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-internal-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="internal calls" />;

  return (
    <>
      <DataTable
        caption="Internal calls touching this address"
        columns={[
          { key: "tx", label: "Tx" },
          { key: "path", label: "Path" },
          { key: "type", label: "Type" },
          { key: "from", label: "From" },
          { key: "to", label: "To" },
          { key: "value", label: "Value (wei)", align: "right" },
          { key: "error", label: "Result" },
        ]}
      >
        {items.map((row, index) => (
          <tr key={`${row.tx_hash ?? "call"}-${row.path ?? index}`}>
            <td>
              <HashLink hash={row.tx_hash} kind="tx" />
            </td>
            <td className="mono">{row.path ?? MISSING}</td>
            <td>{row.call_type ? <span className="badge badge-neutral">{row.call_type}</span> : MISSING}</td>
            <td>
              <AddressLink address={row.from} />
            </td>
            <td>
              <AddressLink address={row.to} />
            </td>
            <NumberCell>{formatIntegerString(row.value) ?? MISSING}</NumberCell>
            <td>
              {row.error ? <span className="badge badge-bad">{row.error}</span> : <span className="badge badge-ok">ok</span>}
            </td>
          </tr>
        ))}
      </DataTable>
      <Pagination
        address={address}
        tab="internal"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}

async function TransfersTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "token-transfers", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-transfers-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="token transfers" />;

  return (
    <>
      <TransfersTable transfers={items} caption="Token transfers of this address" showTx />
      <Pagination
        address={address}
        tab="token-transfers"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}

async function TokensTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "tokens", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-tokens-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="token holdings" />;

  return (
    <>
      <DataTable
        caption="Token holdings of this address"
        columns={[
          { key: "token", label: "Token" },
          { key: "symbol", label: "Symbol" },
          { key: "standard", label: "Standard" },
          { key: "balance", label: "Balance (base units)", align: "right" },
          { key: "source", label: "Source" },
          { key: "block", label: "Read at", align: "right" },
        ]}
      >
        {items.map((row, index) => (
          <tr key={`${row.token ?? "token"}-${index}`}>
            <td>
              <AddressLink address={row.token} />
            </td>
            <td>{row.symbol ?? MISSING}</td>
            <td>{row.standard ?? MISSING}</td>
            <td className="col-right mono">{row.balance ?? MISSING}</td>
            <td>{row.source ?? MISSING}</td>
            <NumberCell>{formatInt(row.block_number ?? null)}</NumberCell>
          </tr>
        ))}
      </DataTable>
      <Pagination
        address={address}
        tab="tokens"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}

async function NftsTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "nfts", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-nfts-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="NFT holdings" />;

  return (
    <>
      <DataTable
        caption="NFT holdings of this address"
        columns={[
          { key: "token", label: "Collection" },
          { key: "id", label: "Token ID / range", align: "right" },
          { key: "standard", label: "Standard" },
          { key: "since", label: "Owned since", align: "right" },
          { key: "owner", label: "Owner" },
        ]}
      >
        {items.map((row, index) => (
          <tr key={`${row.token ?? "nft"}-${index}`}>
            <td>
              <AddressLink address={row.token} />
            </td>
            <td className="col-right mono">
              {row.range_start || row.range_end
                ? `${row.range_start ?? "?"}–${row.range_end ?? "?"}`
                : (row.token_id ?? MISSING)}
            </td>
            <td>{row.standard ?? MISSING}</td>
            <NumberCell>{formatInt(row.owned_since_block ?? null)}</NumberCell>
            <td>
              {row.owner ? <AddressLink address={row.owner} /> : <span className="muted">—</span>}
            </td>
          </tr>
        ))}
      </DataTable>
      <Pagination
        address={address}
        tab="nfts"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}

async function CreationsTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "creations", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-creations-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="contract creations" />;

  return (
    <>
      <DataTable
        caption="Contract creations attributed to this address"
        columns={[
          { key: "tx", label: "Tx" },
          { key: "contract", label: "Contract" },
          { key: "factory", label: "Factory" },
          { key: "block", label: "Block", align: "right" },
          { key: "result", label: "Result" },
        ]}
      >
        {items.map((row, index) => (
          <tr key={`${row.tx_hash ?? "creation"}-${index}`}>
            <td>
              <HashLink hash={row.tx_hash} kind="tx" />
            </td>
            <td>
              <AddressLink address={row.contract} />
            </td>
            <td>
              {row.factory ? <AddressLink address={row.factory} /> : <span className="muted">direct</span>}
            </td>
            <NumberCell>
              {formatInt(row.block_number ?? row.created_at_block ?? null)}
            </NumberCell>
            <td>
              {row.succeeded === true ? (
                <span className="badge badge-ok">succeeded</span>
              ) : row.succeeded === false ? (
                <span className="badge badge-bad">failed</span>
              ) : (
                <span className="muted">unknown</span>
              )}
            </td>
          </tr>
        ))}
      </DataTable>
      <Pagination
        address={address}
        tab="creations"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}

async function LogsTab({ address, state }: { address: string; state: CursorState }) {
  const result = await getAddressTab(address, "logs", { limit: LIMIT, cursor: state.cursor });
  if (!result.ok) return errorFor(result.error, "address-logs-error");
  const items = result.data.items ?? [];
  if (items.length === 0) return <TabEmpty what="event logs" />;

  return (
    <>
      <LogsTable logs={items} caption="Event logs emitted by this address" showBlock />
      <Pagination
        address={address}
        tab="logs"
        state={state}
        nextCursor={result.data.next_cursor}
        hasMore={result.data.has_more}
        count={items.length}
      />
    </>
  );
}
