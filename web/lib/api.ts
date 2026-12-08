import "server-only";

import { cache } from "react";
import { requestChain } from "./chain-server";
import { matchesIdentity } from "./chains";
import { blockBeacon } from "./beacon-server";

import type {
  AddressNftHolding,
  AddressResponse,
  AddressTab,
  AddressTokenHolding,
  AddressTransactionRow,
  ApiErrorKind,
  ApiResult,
  BlockDetailResponse,
  BlockSummary,
  ContractDetailResponse,
  ContractSummary,
  CreationRow,
  HolderRow,
  InternalCallRow,
  ListEnvelope,
  LogEntry,
  LogSearchResponse,
  NftCollectionResponse,
  NftDetailResponse,
  SearchResponse,
  StateDiffResponse,
  StatusResponse,
  TokenDetailResponse,
  TokenDexResponse,
  TokenSummary,
  TransactionDetailResponse,
  TransactionSummary,
  TokenTransfer,
} from "./types";

/**
 * Single server-side client for the Rust backend.
 *
 * Nothing in this module may be imported from browser code: `server-only` makes
 * that a build error, and the backend URL is read only from the server process
 * environment. Every call resolves to a typed result (never throws), so pages
 * keep rendering when the backend is down or still starting.
 */

const REQUEST_TIMEOUT_MS = 8_000;

/** Re-exported from lib/types.ts so client components can import the shape. */
export type { ApiError, ApiErrorKind, ApiResult } from "./types";

export interface CursorParams {
  limit?: number;
  cursor?: string | null;
}

/** Backend origin, trimmed. Only exported for the server-side SSE proxy route. */
export async function backendOrigin(): Promise<string> {
  return (await requestChain()).backend;
}

type Query = Record<string, string | number | null | undefined>;

async function buildUrl(path: string, query?: Query): Promise<string> {
  const suffix = path.startsWith("/") ? path : `/${path}`;
  const url = new URL(`${await backendOrigin()}/api/v1${suffix}`);
  if (query) {
    for (const [key, value] of Object.entries(query)) {
      if (value === undefined || value === null || value === "") continue;
      url.searchParams.set(key, String(value));
    }
  }
  return url.toString();
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function readErrorBody(value: unknown): { code: string | null; message: string | null } {
  if (!isRecord(value)) return { code: null, message: null };
  const error = value.error;
  if (!isRecord(error)) return { code: null, message: null };
  const code = typeof error.code === "string" ? error.code : null;
  const message = typeof error.message === "string" ? error.message : null;
  return { code, message };
}

function describeStatus(status: number): ApiErrorKind {
  if (status === 404) return "not_found";
  if (status === 400) return "bad_request";
  if (status === 503) return "not_ready";
  return "unavailable";
}

const STATUS_FALLBACK: Record<ApiErrorKind, string> = {
  not_found: "Not indexed by this explorer yet.",
  bad_request: "The explorer rejected this request as invalid.",
  not_ready: "The indexer is still starting or its database is unavailable.",
  unavailable: "The backend did not respond.",
  invalid_response: "The backend returned a response this page could not read.",
};

async function request<T>(path: string, query?: Query): Promise<ApiResult<T>> {
  let response: Response;
  try {
    const chain = await requestChain();
    if (path !== "/status" && (chain.chainId !== undefined || chain.genesisHash !== undefined)) {
      const checked = await getStatusCached();
      if (!checked.ok) return checked;
    }
    const url = await buildUrl(path, query);
    response = await fetch(url, {
      cache: "no-store",
      next: { revalidate: 0 },
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
      headers: { accept: "application/json" },
    });
  } catch {
    return {
      ok: false,
      error: {
        kind: "unavailable",
        status: null,
        code: "network_error",
        message: "The selected explorer backend did not respond. Check that its indexer is running.",
      },
    };
  }

  if (!response.ok) {
    let body: unknown = null;
    try {
      body = (await response.json()) as unknown;
    } catch {
      body = null;
    }
    const parsed = readErrorBody(body);
    const kind = describeStatus(response.status);
    return {
      ok: false,
      error: {
        kind,
        status: response.status,
        code: parsed.code,
        message: parsed.message ?? STATUS_FALLBACK[kind],
      },
    };
  }

  try {
    const payload: unknown = await response.json();
    return { ok: true, data: payload as T };
  } catch {
    return {
      ok: false,
      error: {
        kind: "invalid_response",
        status: response.status,
        code: null,
        message: STATUS_FALLBACK.invalid_response,
      },
    };
  }
}

/* ------------------------------------------------------------------ status */

export async function getStatus(): Promise<ApiResult<StatusResponse>> {
  const result = await request<StatusResponse>("/status");
  if (result.ok && !matchesIdentity(await requestChain(), result.data)) {
    return { ok: false, error: { kind: "invalid_response", status: null,
      code: "chain_mismatch", message: "The backend identity does not match the selected network." } };
  }
  return result;
}

/** Request-scoped dedupe: several sections may need the same status snapshot. */
export const getStatusCached = cache(getStatus);

/* ------------------------------------------------------------------ blocks */

export function getBlocks(params: CursorParams = {}): Promise<ApiResult<ListEnvelope<BlockSummary>>> {
  return request<ListEnvelope<BlockSummary>>("/blocks", {
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

export async function getBlock(numberOrHash: string): Promise<ApiResult<BlockDetailResponse>> {
  const result = await request<BlockDetailResponse>(`/blocks/${encodeURIComponent(numberOrHash)}`);
  if (result.ok && result.data.block) {
    const beacon = await blockBeacon(result.data.block);
    result.data.block.beacon = beacon;
    result.data.block.finality = {
      status: beacon.state === "observed" && beacon.finalized !== null
        ? (beacon.finalized ? "finalized" : "not_finalized") : "not_available",
      reason: beacon.reason ?? "Observed from the matching canonical beacon block.",
    };
  }
  return result;
}

/* ------------------------------------------------------------ transactions */

export function getTransactions(
  params: CursorParams = {},
): Promise<ApiResult<ListEnvelope<TransactionSummary>>> {
  return request<ListEnvelope<TransactionSummary>>("/transactions", {
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

export function getTransaction(hash: string): Promise<ApiResult<TransactionDetailResponse>> {
  return request<TransactionDetailResponse>(`/transactions/${encodeURIComponent(hash)}`);
}

export function getTransactionStateDiff(
  hash: string,
): Promise<ApiResult<StateDiffResponse>> {
  return request<StateDiffResponse>(`/transactions/${encodeURIComponent(hash)}/state-diff`);
}

/** Request-scoped dedupe for the state-diff probe on the transaction page. */
export const getTransactionStateDiffCached = cache(getTransactionStateDiff);

/* --------------------------------------------------------------- addresses */

export function getAddress(address: string): Promise<ApiResult<AddressResponse>> {
  return request<AddressResponse>(`/addresses/${encodeURIComponent(address)}`);
}

/** The address snapshot is needed by both the header card and the tab list. */
export const getAddressCached = cache(getAddress);

export interface AddressTabRows {
  transactions: AddressTransactionRow;
  internal: InternalCallRow;
  "token-transfers": TokenTransfer;
  tokens: AddressTokenHolding;
  nfts: AddressNftHolding;
  creations: CreationRow;
  logs: LogEntry;
}

const ADDRESS_TAB_PATHS: Record<AddressTab, string> = {
  transactions: "transactions",
  internal: "internal",
  "token-transfers": "token-transfers",
  tokens: "tokens",
  nfts: "nfts",
  creations: "creations",
  logs: "logs",
};

export function getAddressTab<K extends AddressTab>(
  address: string,
  tab: K,
  params: CursorParams = {},
): Promise<ApiResult<ListEnvelope<AddressTabRows[K]>>> {
  return request<ListEnvelope<AddressTabRows[K]>>(
    `/addresses/${encodeURIComponent(address)}/${ADDRESS_TAB_PATHS[tab]}`,
    { limit: params.limit, cursor: params.cursor ?? undefined },
  );
}

/* ------------------------------------------------------------------ tokens */

export function getTokens(params: CursorParams = {}): Promise<ApiResult<ListEnvelope<TokenSummary>>> {
  return request<ListEnvelope<TokenSummary>>("/tokens", {
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

export function getToken(address: string): Promise<ApiResult<TokenDetailResponse>> {
  return request<TokenDetailResponse>(`/tokens/${encodeURIComponent(address)}`);
}

export function getTokenTransfers(
  address: string,
  params: CursorParams = {},
): Promise<ApiResult<ListEnvelope<TokenTransfer>>> {
  return request<ListEnvelope<TokenTransfer>>(
    `/tokens/${encodeURIComponent(address)}/transfers`,
    { limit: params.limit, cursor: params.cursor ?? undefined },
  );
}

export function getTokenHolders(
  address: string,
  params: CursorParams = {},
): Promise<ApiResult<ListEnvelope<HolderRow>>> {
  return request<ListEnvelope<HolderRow>>(`/tokens/${encodeURIComponent(address)}/holders`, {
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

/**
 * DEX activity for a token, gated on the backend's known-router registry.
 * Rows only exist when a transfer's transaction targeted a known router;
 * an empty list means exactly that, never "no swaps happened".
 */
export function getTokenDex(address: string): Promise<ApiResult<TokenDexResponse>> {
  return request<TokenDexResponse>(`/tokens/${encodeURIComponent(address)}/dex`);
}

/** Same-origin BFF paths for the CSV exports; the browser downloads these. */
export function tokenExportPath(address: string, kind: "transfers" | "holders"): string {
  return `/api/v1/tokens/${encodeURIComponent(address)}/${kind}.csv`;
}

/* -------------------------------------------------------------------- NFTs */

export function getNftCollection(
  address: string,
  params: CursorParams = {},
): Promise<ApiResult<NftCollectionResponse>> {
  return request<NftCollectionResponse>(`/nft/${encodeURIComponent(address)}`, {
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

export function getNftToken(
  address: string,
  tokenId: string,
): Promise<ApiResult<NftDetailResponse>> {
  return request<NftDetailResponse>(
    `/nft/${encodeURIComponent(address)}/${encodeURIComponent(tokenId)}`,
  );
}

/* --------------------------------------------------------------- contracts */

export function getContracts(
  tab: string,
  params: CursorParams = {},
): Promise<ApiResult<ListEnvelope<ContractSummary>>> {
  return request<ListEnvelope<ContractSummary>>("/contracts", {
    tab,
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

export function getContract(address: string): Promise<ApiResult<ContractDetailResponse>> {
  return request<ContractDetailResponse>(`/contracts/${encodeURIComponent(address)}`);
}

/* -------------------------------------------------------------------- logs */

export interface LogFilters {
  address?: string | null;
  topic0?: string | null;
  topic1?: string | null;
  topic2?: string | null;
  topic3?: string | null;
  from_block?: string | null;
  to_block?: string | null;
}

export function getLogs(
  filters: LogFilters,
  params: CursorParams = {},
): Promise<ApiResult<LogSearchResponse>> {
  return request<LogSearchResponse>("/logs", {
    ...filters,
    limit: params.limit,
    cursor: params.cursor ?? undefined,
  });
}

/* ------------------------------------------------------------------ search */

export function search(query: string): Promise<ApiResult<SearchResponse>> {
  return request<SearchResponse>("/search", { q: query });
}
