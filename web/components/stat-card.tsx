import type { ReactNode } from "react";

import { MISSING } from "@/lib/format";

export function StatCard({
  label,
  value,
  hint,
  tone = "neutral",
  testId,
}: {
  label: string;
  value: ReactNode;
  hint?: ReactNode;
  tone?: "neutral" | "accent" | "warn" | "bad" | "ok";
  testId?: string;
}) {
  return (
    <div className={`stat-card stat-${tone}`} data-testid={testId}>
      <p className="stat-label">{label}</p>
      <p className="stat-value">{value ?? MISSING}</p>
      {hint ? <p className="stat-hint">{hint}</p> : null}
    </div>
  );
}

/** Definition list of key/value fields used across detail pages. */
export function FieldList({ children }: { children: ReactNode }) {
  return <dl className="field-list">{children}</dl>;
}

export function Field({
  label,
  children,
  wide = false,
}: {
  label: string;
  children: ReactNode;
  wide?: boolean;
}) {
  return (
    <div className={wide ? "field field-wide" : "field"}>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}
