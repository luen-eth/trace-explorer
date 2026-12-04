"use client";

import { useRouter } from "next/navigation";
import { useTransition } from "react";

import type { ApiError } from "@/lib/types";

/**
 * Backend error state. It never renders placeholder data: it names what failed
 * and offers a retry that re-runs the same server render with fresh data.
 */
export function ErrorState({
  error,
  title,
  testId = "backend-error",
}: {
  error: ApiError;
  title?: string;
  testId?: string;
}) {
  const router = useRouter();
  const [pending, startTransition] = useTransition();

  const heading =
    title ??
    (error.kind === "not_ready"
      ? "Indexer not ready yet"
      : error.kind === "invalid_response"
        ? "Unreadable backend response"
        : "Backend unavailable");

  return (
    <div className="state-box state-error" data-testid={testId} role="alert">
      <p className="state-title">{heading}</p>
      <p className="state-body">{error.message}</p>
      <dl className="state-meta">
        {error.status !== null ? (
          <>
            <dt>HTTP</dt>
            <dd>{error.status}</dd>
          </>
        ) : null}
        {error.code ? (
          <>
            <dt>Code</dt>
            <dd className="mono">{error.code}</dd>
          </>
        ) : null}
        <dt>Kind</dt>
        <dd>{error.kind}</dd>
      </dl>
      <p className="state-body">
        This page shows no placeholder figures. Retry once the backend is reachable; the
        page re-reads the API on every request.
      </p>
      <button
        type="button"
        className="button"
        disabled={pending}
        onClick={() => startTransition(() => router.refresh())}
      >
        {pending ? "Retrying…" : "Retry"}
      </button>
    </div>
  );
}
