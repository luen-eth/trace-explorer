"use client";

import { useEffect, useState } from "react";

import { MISSING, formatTimestamp } from "@/lib/format";

function relative(seconds: number): string {
  const diff = Math.max(0, Math.round(seconds));
  if (diff < 5) return "just now";
  if (diff < 60) return `${diff}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86_400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 2_592_000) return `${Math.floor(diff / 86_400)}d ago`;
  return `${Math.floor(diff / 2_592_000)}mo ago`;
}

function toSeconds(timestamp: number | null | undefined, iso: string | null | undefined): number | null {
  if (typeof timestamp === "number" && Number.isFinite(timestamp)) return timestamp;
  if (typeof iso === "string" && iso.length > 0) {
    const parsed = Date.parse(iso);
    if (!Number.isNaN(parsed)) return Math.floor(parsed / 1000);
  }
  return null;
}

/**
 * Relative block age. The clock starts after mount so server and client markup
 * match, and the absolute UTC timestamp is always available in the title.
 */
export function TimeAgo({
  timestamp,
  iso,
}: {
  timestamp: number | null | undefined;
  iso?: string | null;
}) {
  const [now, setNow] = useState<number | null>(null);
  const seconds = toSeconds(timestamp, iso);
  const absolute = formatTimestamp(timestamp, iso);

  useEffect(() => {
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(id);
  }, []);

  if (seconds === null) {
    return <span className="muted">{MISSING}</span>;
  }

  return (
    <time
      dateTime={typeof iso === "string" && iso.length > 0 ? iso : new Date(seconds * 1000).toISOString()}
      title={absolute}
      className="time-ago"
    >
      {now === null ? absolute : relative(now / 1000 - seconds)}
    </time>
  );
}
