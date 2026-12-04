import { CopyButton } from "./copy-button";

function serialise(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return null;
  }
}

/**
 * Collapsible raw payload. Values are rendered as escaped text inside <pre>,
 * never as HTML, so an untrusted payload cannot inject markup.
 */
export function JsonView({
  value,
  label = "Raw JSON",
  open = false,
  testId,
}: {
  value: unknown;
  label?: string;
  open?: boolean;
  testId?: string;
}) {
  const text = serialise(value);
  if (text === null) {
    return (
      <div className="panel" data-testid={testId}>
        <p className="panel-title">{label}</p>
        <p className="muted">The backend did not include a raw payload for this entry.</p>
      </div>
    );
  }

  const lines = text.split("\n").length;
  return (
    <details className="json-view" open={open} data-testid={testId}>
      <summary className="json-summary">
        <span>{label}</span>
        <span className="json-meta">
          {text.length.toLocaleString("en-US")} chars · {lines.toLocaleString("en-US")} lines
        </span>
      </summary>
      <div className="json-body">
        <CopyButton value={text} label="Copy raw payload" />
        <pre className="raw-block">{text}</pre>
      </div>
    </details>
  );
}

/** Fixed-height collapsible block used for bytecode, calldata and ABI. */
export function TextBlock({
  value,
  label,
  open = false,
  emptyLabel = "Not provided by the backend.",
}: {
  value: string | null | undefined;
  label: string;
  open?: boolean;
  emptyLabel?: string;
}) {
  if (!value) {
    return (
      <details className="json-view">
        <summary className="json-summary">
          <span>{label}</span>
        </summary>
        <p className="muted">{emptyLabel}</p>
      </details>
    );
  }

  return (
    <details className="json-view" open={open}>
      <summary className="json-summary">
        <span>{label}</span>
        <span className="json-meta">{value.length.toLocaleString("en-US")} chars</span>
      </summary>
      <div className="json-body">
        <CopyButton value={value} label={`Copy ${label.toLowerCase()}`} />
        <pre className="raw-block raw-wrap">{value}</pre>
      </div>
    </details>
  );
}
