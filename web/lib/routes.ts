// URL helpers: every filter and every cursor lives in the query string, so a
// page is always reproducible from its URL and linkable.

import type { AddressTab, TxTab } from "./types";

export type SearchParams = Record<string, string | string[] | undefined>;

export function firstParam(value: string | string[] | undefined): string | undefined {
  if (Array.isArray(value)) return value[0];
  return value;
}

/** Serialise a query object, dropping empty values, keeping key order stable. */
export function buildHref(
  pathname: string,
  query: Record<string, string | number | boolean | null | undefined> = {},
): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null || value === "") continue;
    search.set(key, String(value));
  }
  const qs = search.toString();
  return qs.length > 0 ? `${pathname}?${qs}` : pathname;
}

/* ------------------------------------------------------- cursor trail */

export interface CursorState {
  /** Cursor of the page being rendered, if any. */
  cursor: string | undefined;
  /** Ancestor cursors, oldest first. The last one is the previous page. */
  trail: string[];
}

export function decodeTrail(raw: string | undefined): string[] {
  if (!raw) return [];
  return raw
    .split(",")
    .map((part) => {
      try {
        return decodeURIComponent(part);
      } catch {
        return part;
      }
    })
    .filter((part) => part.length > 0);
}

export function encodeTrail(trail: string[]): string | undefined {
  if (trail.length === 0) return undefined;
  return trail.map((cursor) => encodeURIComponent(cursor)).join(",");
}

export function readCursorState(params: SearchParams): CursorState {
  return {
    cursor: firstParam(params.cursor),
    trail: decodeTrail(firstParam(params.trail)),
  };
}

export interface PagedLinks {
  prev: string | null;
  next: string | null;
}

interface PaginationOptions {
  pathname: string;
  /** Base query shared by both directions (filters, tab, ...). */
  query: Record<string, string | undefined>;
  state: CursorState;
  nextCursor: string | null | undefined;
  hasMore?: boolean | null;
}

/** Previous/next hrefs for a keyset-paginated list. */
export function paginationLinks(options: PaginationOptions): PagedLinks {
  const { pathname, query, state, nextCursor, hasMore } = options;

  // A cursor alone is enough to know a previous page exists: either the last
  // trail entry, or the first page when the trail is empty.
  let prev: string | null = null;
  if (state.trail.length > 0) {
    const trail = state.trail.slice(0, -1);
    const cursor = state.trail[state.trail.length - 1];
    prev = buildHref(pathname, { ...query, cursor, trail: encodeTrail(trail) });
  } else if (state.cursor) {
    prev = buildHref(pathname, { ...query });
  }

  const canGoNext =
    hasMore === true || (nextCursor !== undefined && nextCursor !== null && nextCursor.length > 0);
  let next: string | null = null;
  if (canGoNext && nextCursor) {
    const trail = state.cursor ? [...state.trail, state.cursor] : [...state.trail];
    next = buildHref(pathname, { ...query, cursor: nextCursor, trail: encodeTrail(trail) });
  }

  return { prev, next };
}

/* ------------------------------------------------------------- entities */

export function blockHref(ref: { number?: number | null; hash?: string | null }): string {
  if (typeof ref.number === "number") return `/blocks/${ref.number}`;
  if (typeof ref.hash === "string") return `/blocks/${ref.hash}`;
  return "/blocks";
}

export function blockPath(numberOrHash: string | number): string {
  return `/blocks/${encodeURIComponent(String(numberOrHash))}`;
}

export function txPath(hash: string): string {
  return `/txs/${encodeURIComponent(hash)}`;
}

export function addressPath(address: string): string {
  return `/address/${encodeURIComponent(address)}`;
}

export function tokenPath(address: string): string {
  return `/tokens/${encodeURIComponent(address)}`;
}

export function nftCollectionPath(address: string): string {
  return `/nft/${encodeURIComponent(address)}`;
}

export function nftTokenPath(address: string, tokenId: string): string {
  return `/nft/${encodeURIComponent(address)}/${encodeURIComponent(tokenId)}`;
}

export function contractPath(address: string): string {
  return `/contracts/${encodeURIComponent(address)}`;
}

export function addressTabPath(address: string, tab: AddressTab): string {
  return buildHref(addressPath(address), { tab: tab === "transactions" ? undefined : tab });
}

export const ADDRESS_TABS: { id: AddressTab; label: string }[] = [
  { id: "transactions", label: "Transactions" },
  { id: "internal", label: "Internal" },
  { id: "token-transfers", label: "Token transfers" },
  { id: "tokens", label: "Tokens" },
  { id: "nfts", label: "NFTs" },
  { id: "creations", label: "Creations" },
  { id: "logs", label: "Logs" },
];

export function parseAddressTab(value: string | undefined): AddressTab {
  const match = ADDRESS_TABS.find((tab) => tab.id === value);
  return match ? match.id : "transactions";
}

export const TX_TABS: { id: TxTab; label: string }[] = [
  { id: "overview", label: "Overview" },
  { id: "internal", label: "Internal calls" },
  { id: "logs", label: "Logs" },
  { id: "transfers", label: "Token transfers" },
  { id: "state", label: "State" },
  { id: "advanced", label: "Advanced" },
];

export function parseTxTab(value: string | undefined): TxTab {
  const match = TX_TABS.find((tab) => tab.id === value);
  return match ? match.id : "overview";
}

export function txTabPath(hash: string, tab: TxTab): string {
  return buildHref(txPath(hash), { tab: tab === "overview" ? undefined : tab });
}

export const NAV_LINKS: { href: string; label: string }[] = [
  { href: "/", label: "Overview" },
  { href: "/blocks", label: "Blocks" },
  { href: "/txs", label: "Transactions" },
  { href: "/tokens", label: "Tokens" },
  { href: "/contracts", label: "Contracts" },
  { href: "/logs", label: "Logs" },
];

export const SEARCH_SCOPES = {
  "": "All filters",
  block: "Blocks",
  transaction: "Transactions",
  address: "Addresses",
  token: "Tokens",
} as const;

export type SearchScope = keyof typeof SEARCH_SCOPES;

export function parseSearchScope(raw?: string): SearchScope {
  return raw && Object.hasOwn(SEARCH_SCOPES, raw) ? raw as SearchScope : "";
}
