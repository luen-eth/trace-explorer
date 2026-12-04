import Link from "next/link";

import { AddressLink } from "@/components/address-link";
import { StatusBadge } from "@/components/badge";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { DataTable, NumberCell } from "@/components/table";
import { TimeAgo } from "@/components/time-ago";
import { getBlocks, getTransactions } from "@/lib/api";
import { MISSING, formatCount, formatIntegerString } from "@/lib/format";
import { blockPath } from "@/lib/routes";

const LATEST_LIMIT = 10;

export async function LatestBlocksSection() {
  const result = await getBlocks({ limit: LATEST_LIMIT });

  if (!result.ok) {
    return <ErrorState error={result.error} testId="latest-blocks-error" />;
  }

  const items = result.data.items ?? [];
  if (items.length === 0) {
    return (
      <EmptyState title="No blocks indexed yet" testId="latest-blocks-empty">
        The indexer has not stored a canonical block. This is not an error: nothing has
        been indexed so far.
      </EmptyState>
    );
  }

  return (
    <>
      <DataTable
        caption="Latest indexed blocks"
        columns={[
          { key: "number", label: "Block" },
          { key: "age", label: "Age" },
          { key: "txs", label: "Txs", align: "right" },
          { key: "gas", label: "Gas used", align: "right" },
          { key: "fee", label: "Base fee", align: "right" },
          { key: "miner", label: "Producer" },
        ]}
      >
        {items.map((block, index) => (
          <tr key={`${block.number ?? "block"}-${block.hash ?? index}`}>
            <td className="mono">
              {typeof block.number === "number" ? (
                <Link href={blockPath(block.number)} className="link">
                  {block.number.toLocaleString("en-US")}
                </Link>
              ) : (
                <span className="muted">{MISSING}</span>
              )}
            </td>
            <td>
              <TimeAgo timestamp={block.timestamp} iso={block.iso} />
            </td>
            <NumberCell>{formatCount(block.tx_count)}</NumberCell>
            <NumberCell>{formatIntegerString(block.gas_used) ?? MISSING}</NumberCell>
            <NumberCell>{formatIntegerString(block.base_fee) ?? MISSING}</NumberCell>
            <td>
              {block.miner ? (
                <AddressLink address={block.miner} head={4} tail={4} />
              ) : (
                <span className="muted">—</span>
              )}
            </td>
          </tr>
        ))}
      </DataTable>
      <p className="panel-note">
        Newest {items.length} canonical blocks in the index.{" "}
        <Link href="/blocks" className="link">
          All blocks →
        </Link>
      </p>
    </>
  );
}

export async function LatestTransactionsSection() {
  const result = await getTransactions({ limit: LATEST_LIMIT });

  if (!result.ok) {
    return <ErrorState error={result.error} testId="latest-txs-error" />;
  }

  const items = result.data.items ?? [];
  if (items.length === 0) {
    return (
      <EmptyState title="No transactions indexed yet" testId="latest-txs-empty">
        The indexer has not stored a transaction yet. Nothing is being faked here: the
        list is genuinely empty.
      </EmptyState>
    );
  }

  return (
    <>
      <DataTable
        caption="Latest indexed transactions"
        columns={[
          { key: "hash", label: "Hash" },
          { key: "block", label: "Block" },
          { key: "from", label: "From" },
          { key: "to", label: "To" },
          { key: "status", label: "Status" },
        ]}
      >
        {items.map((tx, index) => (
          <tr key={`${tx.hash ?? "tx"}-${index}`}>
            <td>
              <HashLink hash={tx.hash} kind="tx" head={8} tail={4} />
            </td>
            <td className="mono">
              {typeof tx.block_number === "number" ? (
                <Link href={blockPath(tx.block_number)} className="link">
                  {tx.block_number.toLocaleString("en-US")}
                </Link>
              ) : (
                <span className="muted">{MISSING}</span>
              )}
            </td>
            <td>
              <AddressLink address={tx.from} head={4} tail={4} />
            </td>
            <td>
              {tx.to ? (
                <AddressLink address={tx.to} head={4} tail={4} />
              ) : tx.created_contract ? (
                <Link href={`/contracts/${encodeURIComponent(tx.created_contract)}`} className="link mono">
                  created contract
                </Link>
              ) : (
                <span className="muted">contract creation</span>
              )}
            </td>
            <td>
              <StatusBadge status={tx.status} />
            </td>
          </tr>
        ))}
      </DataTable>
      <p className="panel-note">
        Newest {items.length} transactions in the index; values are on each transaction
        page.{" "}
        <Link href="/txs" className="link">
          All transactions →
        </Link>
      </p>
    </>
  );
}
