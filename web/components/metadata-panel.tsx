import type { ReactNode } from "react";

import type { MetadataState } from "@/lib/types";

import { MetadataBadge } from "./badge";

/**
 * Card for token/NFT metadata. The state badge is always shown because the
 * backend distinguishes "ok", "partial", "unknown", "pending" and "error".
 */
export function MetadataPanel({
  state,
  note,
  children,
}: {
  state: MetadataState | null | undefined;
  note?: string | null;
  children?: ReactNode;
}) {
  return (
    <section className="panel" aria-label="Token metadata">
      <header className="panel-head">
        <h2 className="panel-title">Metadata</h2>
        <MetadataBadge state={state} />
      </header>
      {note ? <p className="panel-note">{note}</p> : null}
      {children}
    </section>
  );
}

/**
 * Untrusted metadata (NFT `metadata` JSON, token `name`/`symbol`, URIs) is only
 * ever rendered as text, never as HTML and never via innerHTML.
 */
export function MetadataJson({ value }: { value: unknown }) {
  if (value === null || value === undefined) {
    return <p className="muted">No metadata payload was returned.</p>;
  }

  let text: string;
  if (typeof value === "string") {
    text = value;
  } else {
    try {
      text = JSON.stringify(value, null, 2);
    } catch {
      return <p className="muted">Metadata payload could not be displayed.</p>;
    }
  }

  return (
    <>
      <p className="panel-note untrusted">
        Untrusted metadata from the token contract, shown as plain text.
      </p>
      <pre className="raw-block">{text}</pre>
    </>
  );
}
