"use client";

import { useEffect } from "react";

/**
 * Root error boundary. It replaces the whole document, so it renders its own
 * <html> and <body>, and it still never invents chain data.
 */
export default function GlobalError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  useEffect(() => {
    console.error("Explorer root render failed:", error.message);
  }, [error]);

  return (
    <html lang="en">
      <body>
        <main className="shell main-content">
          <div className="state-box state-error" data-testid="global-error" role="alert">
            <h1 className="state-title">The explorer could not start this page</h1>
            <p className="state-body">{error.message || "An unexpected error occurred."}</p>
            {error.digest ? <p className="state-detail mono">digest {error.digest}</p> : null}
            <p className="state-body">
              The layout itself failed to render. Nothing is displayed in place of the real
              data.
            </p>
            <p className="state-actions">
              <button type="button" className="button button-primary" onClick={reset}>
                Retry
              </button>
            </p>
          </div>
        </main>
      </body>
    </html>
  );
}
