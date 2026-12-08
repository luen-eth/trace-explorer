"use client";

import Link from "@/components/chain-link";
import { useEffect, useState } from "react";

import { MISSING, formatInt } from "@/lib/format";
import { blockPath } from "@/lib/routes";
import { truncateMiddle } from "@/lib/units";
import { withChain } from "@/lib/chains";
import { useChainId } from "./chain-context";

type LiveMode = "connecting" | "live" | "polling";

interface HeadState {
  number: number | null;
  hash: string | null;
  indexed: number | null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function readString(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value : null;
}

/** Narrow an `event: head` payload: `{"number":..,"hash":"0x..","timestamp":..}`. */
function readHeadEvent(raw: string): { number: number | null; hash: string | null } | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
  if (!isRecord(parsed)) return null;
  return { number: readNumber(parsed.number), hash: readString(parsed.hash) };
}

function readReorgEvent(raw: string): number | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
  if (!isRecord(parsed)) return null;
  return readNumber(parsed.removed_from);
}

/**
 * Head widget: subscribes to `/api/v1/events` (proxied by the Next.js server,
 * so the browser never talks to the backend) and falls back to polling
 * `/api/v1/status` every 10s when the stream is unavailable.
 */
export function LiveHead({
  initialHead,
  initialHash,
  initialIndexed,
}: {
  initialHead: number | null;
  initialHash: string | null;
  initialIndexed: number | null;
}) {
  const chain = useChainId();
  const [state, setState] = useState<HeadState>({
    number: initialHead,
    hash: initialHash,
    indexed: initialIndexed,
  });
  const [mode, setMode] = useState<LiveMode>("connecting");
  const [reorgFrom, setReorgFrom] = useState<number | null>(null);

  useEffect(() => {
    let disposed = false;
    const source = new EventSource(withChain("/api/v1/events", chain));

    async function resync() {
      try {
        const response = await fetch(withChain("/api/v1/status", chain), { cache: "no-store" });
        if (!response.ok) return;
        const payload: unknown = await response.json();
        if (disposed || !isRecord(payload)) return;
        const head = isRecord(payload.head) ? payload.head : null;
        const indexed = isRecord(payload.indexed) ? payload.indexed : null;
        setState((current) => ({
          number: readNumber(head?.number) ?? current.number,
          hash: readString(head?.hash) ?? current.hash,
          indexed: readNumber(indexed?.number) ?? current.indexed,
        }));
      } catch {
        // The poll simply tries again; the page itself renders the backend error.
      }
    }

    source.addEventListener("open", () => {
      if (disposed) return;
      setMode("live");
      // On every (re)connect the stream is best-effort: re-read status.
      void resync();
    });

    source.addEventListener("head", (event) => {
      if (disposed) return;
      const head = readHeadEvent(event.data);
      if (!head) return;
      setState((current) => ({
        number: head.number ?? current.number,
        hash: head.hash ?? current.hash,
        indexed: current.indexed,
      }));
    });

    source.addEventListener("block", (event) => {
      if (disposed) return;
      const block = readHeadEvent(event.data);
      if (!block || block.number === null) return;
      setState((current) =>
        current.number !== null && block.number !== null && block.number <= current.number
          ? current
          : { number: block.number, hash: block.hash ?? current.hash, indexed: current.indexed },
      );
    });

    source.addEventListener("reorg", (event) => {
      if (disposed) return;
      setReorgFrom(readReorgEvent(event.data));
      void resync();
    });

    source.addEventListener("status", () => {
      if (disposed) return;
      void resync();
    });

    source.addEventListener("error", () => {
      if (disposed) return;
      setMode("polling");
    });

    const interval = window.setInterval(() => {
      void resync();
    }, 10_000);

    return () => {
      disposed = true;
      window.clearInterval(interval);
      source.close();
    };
  }, [chain]);

  const lag =
    state.number !== null && state.indexed !== null ? Math.max(0, state.number - state.indexed) : null;

  const modeLabel =
    mode === "live" ? "live stream" : mode === "polling" ? "polling every 10s" : "connecting";

  return (
    <section className="live-head" data-testid="live-head" aria-label="Chain head">
      <div className="live-status">
        <span className={mode === "live" ? "dot dot-live" : "dot"} aria-hidden="true" />
        <span aria-live="polite" className="live-mode">
          head updates: {modeLabel}
        </span>
      </div>
      <div className="live-grid">
        <div>
          <p className="live-label">Head block (node)</p>
          <p className="live-value mono">{formatInt(state.number)}</p>
          <p className="live-hash">
            {state.hash ? (
              <Link href={blockPath(state.hash)} title={state.hash} className="mono link">
                {truncateMiddle(state.hash, 14, 8)}
              </Link>
            ) : (
              <span className="muted">{MISSING}</span>
            )}
          </p>
        </div>
        <div>
          <p className="live-label">Indexed block</p>
          <p className="live-value mono">{formatInt(state.indexed)}</p>
        </div>
        <div>
          <p className="live-label">Head − indexed</p>
          <p className="live-value mono">{formatInt(lag)}</p>
        </div>
      </div>
      {reorgFrom !== null ? (
        <p className="live-reorg" role="status">
          Reorg reported by the indexer: blocks from {formatInt(reorgFrom)} were replaced.
        </p>
      ) : null}
    </section>
  );
}
