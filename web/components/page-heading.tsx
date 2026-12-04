import type { ReactNode } from "react";

export function PageHeading({
  title,
  subtitle,
  actions,
  testId,
}: {
  title: string;
  subtitle?: ReactNode;
  actions?: ReactNode;
  testId?: string;
}) {
  return (
    <div className="page-heading">
      <div>
        <h1 className="page-title" data-testid={testId}>
          {title}
        </h1>
        {subtitle ? <p className="page-subtitle">{subtitle}</p> : null}
      </div>
      {actions ? <div className="page-actions">{actions}</div> : null}
    </div>
  );
}

/** Small muted note under a list, e.g. "as of indexed block N". */
export function DataNote({ children }: { children: ReactNode }) {
  return <p className="data-note">{children}</p>;
}
