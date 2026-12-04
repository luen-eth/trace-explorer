import { AddressLink } from "@/components/address-link";
import { HashLink } from "@/components/hash-link";
import { DataTable } from "@/components/table";
import { Amount } from "@/components/amount";
import { MISSING } from "@/lib/format";
import type { TokenTransfer } from "@/lib/types";

/**
 * Token transfer rows. The token's own `symbol`, `name` and `decimals` are
 * joined by the API; the amount is scaled with those digits, and a token whose
 * decimals could not be read shows the raw value with an explicit label.
 */
export function TransfersTable({
  transfers,
  caption = "Token transfers",
  showTx = false,
}: {
  transfers: TokenTransfer[];
  caption?: string;
  showTx?: boolean;
}) {
  return (
    <DataTable
      caption={caption}
      columns={[
        { key: "standard", label: "Standard" },
        { key: "kind", label: "Kind" },
        ...(showTx ? [{ key: "tx", label: "Tx" }] : []),
        { key: "token", label: "Token" },
        { key: "from", label: "From" },
        { key: "to", label: "To" },
        { key: "amount", label: "Amount", align: "right" },
        { key: "tokenid", label: "Token ID", align: "right" },
      ]}
    >
      {transfers.map((transfer, index) => (
        <tr key={`${transfer.tx_hash ?? "transfer"}-${index}`}>
          <td>{transfer.standard ? <span className="badge badge-neutral">{transfer.standard}</span> : <span className="muted">{MISSING}</span>}</td>
          <td>{transfer.kind ?? MISSING}</td>
          {showTx ? (
            <td>
              <HashLink hash={transfer.tx_hash} kind="tx" />
            </td>
          ) : null}
          <td>
            <span className="token-cell">
              {transfer.name || transfer.symbol ? (
                <span className="token-symbol" title={`${transfer.name ?? ""}${transfer.name && transfer.symbol ? " (" + transfer.symbol + ")" : transfer.symbol ?? ""}`}>
                  {transfer.name && transfer.symbol && transfer.name !== transfer.symbol
                    ? `${transfer.name} (${transfer.symbol})`
                    : transfer.name ?? transfer.symbol}
                </span>
              ) : (
                <span className="token-symbol muted">token not detected</span>
              )}
              <AddressLink address={transfer.token} />
            </span>
          </td>
          <td>{transfer.from ? <AddressLink address={transfer.from} /> : <span className="muted">mint</span>}</td>
          <td>{transfer.to ? <AddressLink address={transfer.to} /> : <span className="muted">burn</span>}</td>
          <td className="col-right">
            {typeof transfer.decimals === "number" ? (
              <Amount value={transfer.amount} decimals={transfer.decimals} symbol={transfer.symbol} />
            ) : (
              <span className="mono">{transfer.amount ?? MISSING}</span>
            )}
          </td>
          <td className="col-right mono">
            {transfer.token_id ?? MISSING}
            {typeof transfer.batch_index === "number" ? (
              <span className="batch-index"> #{transfer.batch_index}</span>
            ) : null}
          </td>
        </tr>
      ))}
    </DataTable>
  );
}
