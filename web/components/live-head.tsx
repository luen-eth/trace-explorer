"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import { Icon } from "./icon";

import { formatInt } from "@/lib/format";
import { blockPath } from "@/lib/routes";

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

/** Narrow an `event: head` payload: `{"number":..,"hash":"0x.."}`. */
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
  const router = useRouter();
  const [paused, setPaused] = useState(false);
  const [state, setState] = useState<HeadState>({
    number: initialHead,
    hash: initialHash,
    indexed: initialIndexed,
  });
  const [mode, setMode] = useState<LiveMode>("connecting");

  // Coalesce backfills and bursts of block events into a single server refresh.
  const lastRefresh = useRef(0);
  const [reorgCount, setReorgCount] = useState(0);
  const lastReorg = useRef(0);
  useEffect(() => {
    if (paused || (state.indexed === initialIndexed && lastReorg.current === reorgCount)) return;
    const wait = Math.max(0, lastRefresh.current + 8000 - Date.now());
    const timer = window.setTimeout(() => {
      lastRefresh.current = Date.now();
      lastReorg.current = reorgCount;
      router.refresh();
    }, wait);
    return () => window.clearTimeout(timer);
  }, [paused, initialIndexed, state.indexed, reorgCount, router]);

  useEffect(() => {
    if (paused) return;
    let disposed = false;
    const source = typeof EventSource === "function" ? new EventSource("/api/v1/events") : null;

    async function resync() {
      try {
        const response = await fetch("/api/v1/status", { cache: "no-store" });
        if (!response.ok) return;
        const payload: unknown = await response.json();
        if (disposed || !isRecord(payload)) return;
        const head = isRecord(payload.head) ? payload.head : null;
        const indexed = isRecord(payload.indexed) ? payload.indexed : null;
        setState({
          number: readNumber(head?.number),
          hash: readString(head?.hash),
          indexed: readNumber(indexed?.number),
        });
      } catch {
        // The poll simply tries again; the page itself renders the backend error.
      }
    }

    source?.addEventListener("open", () => {
      if (disposed) return;
      setMode("live");
      // On every (re)connect the stream is best-effort: re-read status.
      void resync();
    });

    source?.addEventListener("head", (event) => {
      if (disposed) return;
      const head = readHeadEvent(event.data);
      if (!head) return;
      setState((current) => ({
        number: head.number ?? current.number,
        hash: head.hash ?? current.hash,
        indexed: current.indexed,
      }));
    });

    source?.addEventListener("block", (event) => {
      if (disposed) return;
      const block = readHeadEvent(event.data);
      if (!block || block.number === null) return;
      setState((current) => ({ ...current, indexed: block.number }));
    });

    source?.addEventListener("reorg", () => {
      if (disposed) return;
      setReorgCount((count) => count + 1);
    });

    source?.addEventListener("status", () => {
      if (disposed) return;
      void resync();
    });

    source?.addEventListener("error", () => {
      if (disposed) return;
      setMode("polling");
    });

    if (!source) { setMode("polling"); void resync(); }
    const interval = window.setInterval(() => {
      void resync();
    }, 10_000);

    return () => {
      disposed = true;
      window.clearInterval(interval);
      source?.close();
    };
  }, [paused]);

  const lag =
    state.number !== null && state.indexed !== null ? Math.max(0, state.number - state.indexed) : null;

  const modeLabel = paused ? "Paused" : mode === "live" ? "Live" : mode === "polling" ? "Polling" : "Connecting";
  const detail = paused ? "Updates paused" : mode === "live" ? "live stream" : mode === "polling" ? "polling every 10s" : "connecting";

  return (
    <div className="live-head" data-testid="live-head">
      <button className="live-status" type="button" aria-label={paused ? "Resume updates" : "Pause updates"}
        title={paused ? "Resume updates" : "Pause updates"} onClick={() => {
          setMode("connecting");
          setPaused(!paused);
        }}>
        <span className={!paused && mode === "live" ? "dot dot-live" : "dot"} />
        {modeLabel}
        <Icon name={paused ? "play" : "pause"} size={14} />
      </button>
      <span className="visually-hidden" role="status">{detail}</span>
      <div className="live-summary">
        <span>Head block {state.hash ? (
          <Link href={blockPath(state.hash)} title={state.hash}>{formatInt(state.number)}</Link>
        ) : formatInt(state.number)}</span>
        <span>Indexed block {formatInt(state.indexed)}</span>
        <Link href="/status">{lag == null ? "Status" : lag === 0 ? "Synced" : `${formatInt(lag)} behind`}</Link>
      </div>
      {reorgCount > 0 && <p className="live-reorg" role="status">The indexer observed a chain reorganization during this session.</p>}
    </div>
  );
}
