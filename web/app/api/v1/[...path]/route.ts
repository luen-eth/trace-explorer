import { backendOrigin, getBlock, getStatusCached } from "@/lib/api";
import { requestChain } from "@/lib/chain-server";

/**
 * Streaming BFF proxy. The browser only ever calls this Next.js route; the
 * backend origin never leaves the server. GET only, nothing buffered, so SSE
 * (`text/event-stream`) is forwarded chunk by chunk.
 */
export const dynamic = "force-dynamic";
export const runtime = "nodejs";

const BACKEND_UNAVAILABLE = {
  error: {
    code: "backend_unavailable",
    message: "The explorer backend did not respond.",
  },
};

interface RouteContext {
  params: Promise<{ path: string[] }>;
}

export async function GET(request: Request, context: RouteContext): Promise<Response> {
  const { path } = await context.params;
  const incoming = new URL(request.url);

  if (path.length === 0) {
    return Response.json({ error: { code: "bad_request", message: "Missing API path." } }, { status: 400 });
  }

  const chain = await requestChain();
  if (chain.beacon && path.length === 2 && path[0] === "blocks") {
    const result = await getBlock(path[1]!);
    return result.ok
      ? Response.json(result.data, { headers: { "cache-control": "no-store" } })
      : Response.json({ error: result.error }, { status: result.error.status ?? 502 });
  }
  if (chain.chainId !== undefined || chain.genesisHash !== undefined) {
    const identity = await getStatusCached();
    if (!identity.ok) return Response.json({ error: identity.error }, { status: 502 });
  }

  const target = new URL(`${await backendOrigin()}/api/v1/${path.map((segment) => encodeURIComponent(segment)).join("/")}`);
  incoming.searchParams.forEach((value, key) => {
    if (key !== "chain") target.searchParams.append(key, value);
  });

  const wantsStream = (request.headers.get("accept") ?? "").includes("text/event-stream");

  let upstream: Response;
  try {
    upstream = await fetch(target, {
      method: "GET",
      cache: "no-store",
      redirect: "manual",
      headers: {
        accept: wantsStream ? "text/event-stream" : "application/json",
        "cache-control": "no-cache",
      },
      signal: request.signal,
    });
  } catch {
    return Response.json(BACKEND_UNAVAILABLE, { status: 502 });
  }

  const headers = new Headers();
  const contentType = upstream.headers.get("content-type");
  headers.set("content-type", contentType ?? (wantsStream ? "text/event-stream" : "application/json"));
  headers.set("cache-control", "no-store, no-cache, must-revalidate");
  // Disable proxy buffering so SSE events arrive immediately.
  headers.set("x-accel-buffering", "no");
  // CSV exports arrive as attachments; the download headers must survive the
  // proxy or the browser would render the file instead of offering it.
  for (const name of ["content-disposition", "x-export-truncated", "x-export-next-cursor"]) {
    const value = upstream.headers.get(name);
    if (value) headers.set(name, value);
  }

  return new Response(upstream.body, {
    status: upstream.status,
    statusText: upstream.statusText,
    headers,
  });
}

export function POST(): Response {
  return Response.json(
    { error: { code: "method_not_allowed", message: "This proxy only forwards GET." } },
    { status: 405 },
  );
}
