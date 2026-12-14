import type { ReactNode } from "react";

import type { CapabilityStatus, MetadataState, VerificationStatus } from "@/lib/types";

export type BadgeTone = "neutral" | "accent" | "ok" | "warn" | "bad" | "muted";

export function Badge({
  tone = "neutral",
  title,
  children,
}: {
  tone?: BadgeTone;
  title?: string;
  children: ReactNode;
}) {
  return (
    <span className={`badge badge-${tone}`} title={title}>
      {children}
    </span>
  );
}

export function RpcBadge({ reachable }: { reachable: boolean | null | undefined }) {
  if (typeof reachable !== "boolean") return null;
  return <Badge tone={reachable ? "ok" : "bad"}>RPC {reachable ? "reachable" : "down"}</Badge>;
}

export function StatusBadge({ status }: { status: number | null | undefined }) {
  if (status === 1) return <Badge tone="ok">success</Badge>;
  if (status === 0) return <Badge tone="bad">failed</Badge>;
  return (
    <Badge tone="muted" title="The backend did not report a receipt status for this transaction.">
      unknown
    </Badge>
  );
}

export function CanonicalBadge({ canonical }: { canonical: boolean | null | undefined }) {
  if (canonical === false) {
    return (
      <Badge tone="warn" title="This entry is not on the canonical chain.">
        orphaned
      </Badge>
    );
  }
  return null;
}

export function VerificationBadge({ verification }: { verification: VerificationStatus | null | undefined }) {
  if (verification === "full") return <Badge tone="ok">full match</Badge>;
  if (verification === "partial") return <Badge tone="warn">partial match</Badge>;
  if (verification === "unverified") return <Badge tone="muted">unverified</Badge>;
  return (
    <Badge tone="muted" title="Verification status was not returned by the backend.">
      unknown
    </Badge>
  );
}

const METADATA_LABELS: Record<MetadataState, { tone: BadgeTone; label: string }> = {
  ok: { tone: "ok", label: "metadata ok" },
  partial: { tone: "warn", label: "metadata partial" },
  unknown: { tone: "muted", label: "metadata unknown" },
  pending: { tone: "warn", label: "metadata pending" },
  error: { tone: "bad", label: "metadata error" },
};

export function MetadataBadge({ state }: { state: MetadataState | null | undefined }) {
  if (!state) {
    return (
      <Badge tone="muted" title="The backend did not report a metadata state.">
        metadata unknown
      </Badge>
    );
  }
  const entry = METADATA_LABELS[state];
  if (!entry) return <Badge tone="muted">{`metadata ${state}`}</Badge>;
  return <Badge tone={entry.tone}>{entry.label}</Badge>;
}

const SUPPORT_LABELS: Record<CapabilityStatus, { tone: BadgeTone; label: string }> = {
  supported: { tone: "ok", label: "supported" },
  unsupported: { tone: "bad", label: "unsupported" },
  unknown: { tone: "muted", label: "unknown" },
};

export function SupportBadge({ status }: { status: CapabilityStatus | null | undefined }) {
  if (!status) return <Badge tone="muted">unknown</Badge>;
  const entry = SUPPORT_LABELS[status];
  if (!entry) return <Badge tone="muted">{status}</Badge>;
  return <Badge tone={entry.tone}>{entry.label}</Badge>;
}

export function EstimateBadge({ isEstimate }: { isEstimate: boolean | null | undefined }) {
  if (isEstimate !== true) return null;
  return (
    <Badge
      tone="warn"
      title="The backend flagged this counter as an estimate, not a measured count."
    >
      estimate
    </Badge>
  );
}
