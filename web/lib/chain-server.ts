import "server-only";
import { cache } from "react";
import { headers } from "next/headers";
import { parseChains, selectChain } from "./chains";

export function configuredChains() {
  return parseChains(process.env.EXPLORER_CHAINS, process.env.BACKEND_URL, process.env.BEACON_API_URL);
}

/** Middleware overwrites this header from the URL; arbitrary backend URLs never come from a request. */
export const requestChain = cache(async () => {
  const requestHeaders = await headers();
  return selectChain(configuredChains(), requestHeaders.get("x-explorer-chain"));
});
