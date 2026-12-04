import type { ReactNode } from "react";

export function EmptyState({
  title,
  testId,
  children,
}: {
  title: string;
  testId?: string;
  children?: ReactNode;
}) {
  return (
    <div className="state-box state-empty" data-testid={testId}>
      <p className="state-title">{title}</p>
      {children ? <div className="state-body">{children}</div> : null}
    </div>
  );
}

/**
 * The backend answered 404 for a chain object. That means "not indexed yet",
 * not "does not exist on chain": the indexer may simply be behind.
 */
export function NotIndexedState({
  subject,
  detail,
  indexedBlock,
}: {
  subject: string;
  detail?: string | null;
  indexedBlock?: number | null;
}) {
  return (
    <div className="state-box state-indexed" data-testid="not-indexed">
      <p className="state-title">Not indexed yet</p>
      <p className="state-body">
        {subject} is not in the explorer index. The indexer may still be catching up.
      </p>
      {typeof indexedBlock === "number" ? (
        <p className="state-detail">Indexed head: block {indexedBlock.toLocaleString("en-US")}.</p>
      ) : null}
      {detail ? <p className="state-detail">{detail}</p> : null}
    </div>
  );
}
