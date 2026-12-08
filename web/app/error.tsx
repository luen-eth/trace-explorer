"use client";

import Link from "@/components/chain-link";
import { useEffect } from "react";

/**
 * Route-level error boundary. It renders the real failure and offers a retry; it
 * never falls back to placeholder chain data.
 */
export default function RouteError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  useEffect(() => {
    console.error("Explorer render failed:", error.message);
  }, [error]);

  return (
    <div className="state-box state-error" data-testid="route-error" role="alert">
      <h1 className="state-title">This page could not be rendered</h1>
      <p className="state-body">{error.message || "An unexpected error occurred."}</p>
      {error.digest ? <p className="state-detail mono">digest {error.digest}</p> : null}
      <p className="state-body">
        No placeholder figures are shown. Retry, or check the indexer status if the backend
        is unreachable.
      </p>
      <p className="state-actions">
        <button type="button" className="button button-primary" onClick={reset}>
          Retry
        </button>
        <Link href="/status" className="button">
          Indexer status
        </Link>
      </p>
    </div>
  );
}
