import { backendOrigin } from "@/lib/api";

export const dynamic = "force-dynamic";

/**
 * Container liveness endpoint. It always answers 200 when the Next.js server is
 * serving; the backend state is reported in the body so the orchestrator does
 * not restart the frontend because the API is briefly down.
 */
export async function GET() {
  const started = Date.now();
  let backend = false;
  try {
    const res = await fetch(`${await backendOrigin()}/health/live`, {
      cache: "no-store",
      signal: AbortSignal.timeout(2000),
    });
    backend = res.ok;
  } catch {
    backend = false;
  }
  return Response.json(
    {
      status: "ok",
      backend,
      duration_ms: Date.now() - started,
    },
    { status: 200, headers: { "cache-control": "no-store" } },
  );
}
