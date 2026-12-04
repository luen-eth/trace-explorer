import { AddressLink } from "@/components/address-link";
import { CanonicalBadge } from "@/components/badge";
import { DataTable, NumberCell } from "@/components/table";
import { MISSING } from "@/lib/format";
import type { LogEntry } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

/** Event log rows with the backend's decoded `summary` when it is available. */
export function LogsTable({
  logs,
  caption = "Event logs",
  showBlock = false,
}: {
  logs: LogEntry[];
  caption?: string;
  showBlock?: boolean;
}) {
  const columns = [
    { key: "index", label: "Log", align: "right" as const },
    ...(showBlock
      ? [
          { key: "block", label: "Block", align: "right" as const },
          { key: "tx", label: "Tx" },
        ]
      : []),
    { key: "address", label: "Address" },
    { key: "summary", label: "Decoded" },
    { key: "topics", label: "Topics" },
    { key: "canonical", label: "State" },
  ];

  return (
    <DataTable caption={caption} columns={columns}>
      {logs.map((log, index) => (
        <tr key={`${log.tx_hash ?? "log"}-${log.log_index ?? index}`}>
          <NumberCell>{log.log_index ?? index}</NumberCell>
          {showBlock ? (
            <>
              <NumberCell>
                {typeof log.block_number === "number" ? log.block_number.toLocaleString("en-US") : MISSING}
              </NumberCell>
              <td className="mono">{log.tx_hash ? truncateMiddle(log.tx_hash, 12, 6) : MISSING}</td>
            </>
          ) : null}
          <td>
            <AddressLink address={log.address} />
          </td>
          <td>
            {log.summary ? (
              <span title={log.summary}>{log.summary}</span>
            ) : (
              <span className="muted">not decoded</span>
            )}
          </td>
          <td className="mono topics-cell">
            {(log.topics ?? []).map((topic, topicIndex) => (
              <span key={`${topic}-${topicIndex}`} title={topic} className="topic">
                {truncateMiddle(topic, 10, 6)}
              </span>
            ))}
            {(log.topics ?? []).length === 0 ? <span className="muted">{MISSING}</span> : null}
          </td>
          <td>
            <CanonicalBadge canonical={log.canonical} />
          </td>
        </tr>
      ))}
    </DataTable>
  );
}
