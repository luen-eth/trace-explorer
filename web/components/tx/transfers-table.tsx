import { AddressLink } from "@/components/address-link";
import { HashLink } from "@/components/hash-link";
import { DataTable } from "@/components/table";
import { MISSING } from "@/lib/format";
import type { TokenTransfer } from "@/lib/types";

/**
 * Token transfer rows. `amount` is shown raw: this component does not know the
 * token's decimals, so it never rescales the value. Token pages show scaled
 * amounts with the token's own decimals.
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
            <AddressLink address={transfer.token} />
          </td>
          <td>{transfer.from ? <AddressLink address={transfer.from} /> : <span className="muted">mint</span>}</td>
          <td>{transfer.to ? <AddressLink address={transfer.to} /> : <span className="muted">burn</span>}</td>
          <td className="col-right mono">{transfer.amount ?? MISSING}</td>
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
