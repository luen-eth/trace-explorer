import { NextResponse, type NextRequest } from "next/server";
import { parseChains, selectChain } from "./lib/chains";

export function middleware(request: NextRequest) {
  try {
    const choices = request.nextUrl.searchParams.getAll("chain");
    if (choices.length > 1) return new NextResponse("Select one network.", { status: 400 });
    const chain = selectChain(parseChains(process.env.EXPLORER_CHAINS,
      process.env.BACKEND_URL, process.env.BEACON_API_URL), choices[0] ?? null);
    const headers = new Headers(request.headers);
    headers.set("x-explorer-chain", chain.id);
    return NextResponse.next({ request: { headers } });
  } catch {
    // Neither configuration text nor authenticated endpoint URLs belong in a response.
    return new NextResponse("Network unavailable or not configured.", { status: 404 });
  }
}

export const config = { matcher: ["/((?!_next/static|_next/image|favicon.ico|robots.txt|health).*)"] };
