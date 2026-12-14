import Link from "next/link";
import { cache } from "react";

import { AddressLink } from "@/components/address-link";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { DataTable } from "@/components/table";
import { TimeAgo } from "@/components/time-ago";
import { getBlocks, getTransactions } from "@/lib/api";
import { MISSING, formatCount, formatIntegerString, formatScaled } from "@/lib/format";
import { NATIVE_DECIMALS, NATIVE_SYMBOL } from "@/lib/native";
import { blockHref, blockPath, contractPath, txPath } from "@/lib/routes";
import type { BlockSummary, TransactionSummary } from "@/lib/types";
import { decimalToBigInt, truncateMiddle } from "@/lib/units";

const ROWS = 6;

// The charts and visible block rows use the same canonical snapshot per request.
export const getRecentBlocks = cache(() => getBlocks({ limit: 24 }));

function GasUsage({ block }: { block: BlockSummary }) {
  const used = decimalToBigInt(block.gas_used);
  const limit = decimalToBigInt(block.gas_limit);
  if (used === null || !limit) return MISSING;

  // Round to one decimal only after computing the ratio with integer arithmetic.
  const tenths = (used * 1000n + limit / 2n) / limit;
  const percent = formatScaled(tenths.toString(), 1, 1);
  const label = used > 0n && tenths === 0n ? "<0.1%" : `${percent}%`;
  const width = tenths >= 1000n ? "100%" : `${percent}%`;
  return (
    <span
      className="activity-gas"
      title={`${formatIntegerString(block.gas_used)} / ${formatIntegerString(block.gas_limit)} gas`}
    >
      <span className="activity-meter" aria-hidden="true">
        <span style={{ width, minWidth: used > 0n ? 1 : 0 }} />
      </span>
      {label}
    </span>
  );
}

function CompactValue({ value }: { value: TransactionSummary["value"] }) {
  const precise = formatScaled(value, NATIVE_DECIMALS, NATIVE_DECIMALS);
  const short = formatScaled(value, NATIVE_DECIMALS, 5);
  if (precise === null || short === null) return MISSING;
  const label = short === "0" && precise !== "0" ? "<0.00001" : short;
  return (
    <span title={`${precise} ${NATIVE_SYMBOL}`}>
      {label} {NATIVE_SYMBOL}
    </span>
  );
}

export async function LatestBlocksSection() {
  const result = await getRecentBlocks();
  if (!result.ok) return <ErrorState error={result.error} testId="latest-blocks-error" />;

  const items = result.data.items?.slice(0, ROWS) ?? [];
  if (!items.length) {
    return (
      <EmptyState title="No blocks indexed yet" testId="latest-blocks-empty">
        Canonical blocks will appear here as the indexer stores them.
      </EmptyState>
    );
  }

  return (
    <div className="activity-table activity-blocks">
      <DataTable
        caption="Latest canonical blocks"
        columns={[
          { key: "number", label: "Block" },
          { key: "txs", label: "Transactions" },
          { key: "gas", label: "Gas usage" },
        ]}
      >
        {items.map((block, index) => (
          <tr key={block.hash ?? block.number ?? index}>
            <td>
              <div className="activity-id">
                <div>
                  {typeof block.number === "number" ? (
                    <Link href={blockHref(block)} title={block.hash ?? undefined}>
                      {formatCount(block.number)}
                    </Link>
                  ) : MISSING}
                  <div className="activity-age">
                    <TimeAgo timestamp={block.timestamp} iso={block.iso} />
                  </div>
                </div>
              </div>
            </td>
            <td>
              {block.tx_count != null ? (
                <Link className="activity-count" href={`${blockHref(block)}#transactions`}>
                  {formatCount(block.tx_count)} <span>{block.tx_count === 1 ? "txn" : "txns"}</span>
                </Link>
              ) : MISSING}
            </td>
            <td><GasUsage block={block} /></td>
          </tr>
        ))}
      </DataTable>
    </div>
  );
}

function TransactionAge({ tx }: { tx: TransactionSummary }) {
  const age = <TimeAgo timestamp={tx.timestamp} iso={tx.iso} />;
  return (
    <div className="activity-age">
      {tx.block_number != null ? (
        <Link href={blockPath(tx.block_number)} aria-label={`Block ${formatCount(tx.block_number)}`}>
          {age}
        </Link>
      ) : age}
      {tx.status === 0 ? <span className="activity-failed"> · Failed</span> : null}
      {tx.status == null ? <span title="Receipt status unavailable"> · Unknown</span> : null}
    </div>
  );
}

export async function LatestTransactionsSection() {
  const result = await getTransactions({ limit: ROWS });
  if (!result.ok) return <ErrorState error={result.error} testId="latest-txs-error" />;

  const items = result.data.items ?? [];
  if (!items.length) {
    return (
      <EmptyState title="No transactions indexed yet" testId="latest-txs-empty">
        Transactions will appear here once the indexer records them.
      </EmptyState>
    );
  }

  return (
    <div className="activity-table activity-txs">
      <DataTable
        caption="Latest indexed transactions"
        columns={[
          { key: "hash", label: "Transaction hash" },
          { key: "from", label: "From" },
          { key: "to", label: "To" },
          { key: "value", label: "Value", align: "right" },
        ]}
      >
        {items.map((tx, index) => (
          <tr key={tx.hash ?? index}>
            <td>
              <div className="activity-id">
                <div>
                  {tx.hash ? (
                    <Link className="mono" href={txPath(tx.hash)} title={tx.hash}>
                      {truncateMiddle(tx.hash, 8, 5)}
                    </Link>
                  ) : MISSING}
                  <TransactionAge tx={tx} />
                </div>
              </div>
            </td>
            <td><AddressLink address={tx.from} head={5} tail={3} /></td>
            <td>
              {tx.to ? (
                <AddressLink address={tx.to} head={5} tail={3} />
              ) : tx.created_contract ? (
                <Link href={contractPath(tx.created_contract)} title={tx.created_contract}>
                  Created
                </Link>
              ) : (
                <span className="muted">Creation</span>
              )}
            </td>
            <td className="col-right mono">
              <CompactValue value={tx.value} />
            </td>
          </tr>
        ))}
      </DataTable>
    </div>
  );
}
