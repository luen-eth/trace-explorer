import type { ReactNode } from "react";

import { MISSING, formatIntegerString } from "@/lib/format";

export interface Column {
  key: string;
  label: string;
  align?: "left" | "right";
  width?: string;
}

/**
 * Dense table shell: a real <table> with real <th scope="col"> headers, inside
 * a keyboard-focusable scroll region so a 360px viewport can still read it.
 */
export function DataTable({
  caption,
  columns,
  children,
}: {
  caption: string;
  columns: Column[];
  children: ReactNode;
}) {
  return (
    <div className="table-scroll" role="region" aria-label={caption} tabIndex={0}>
      <table className="data-table">
        <caption className="visually-hidden">{caption}</caption>
        <thead>
          <tr>
            {columns.map((column) => (
              <th
                key={column.key}
                scope="col"
                className={column.align === "right" ? "col-right" : undefined}
                style={column.width ? { width: column.width } : undefined}
              >
                {column.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}

/** Numeric cell: right aligned and monospace so columns line up. */
export function NumberCell({ children }: { children: ReactNode }) {
  return <td className="col-right mono">{children}</td>;
}

/**
 * Wei value in a dense table: grouped digits only. The column header names the
 * unit, so the cell stays narrow without losing the value.
 */
export function WeiCell({ value }: { value: string | null | undefined }) {
  return <td className="col-right mono">{formatIntegerString(value) ?? MISSING}</td>;
}
