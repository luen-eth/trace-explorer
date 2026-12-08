/** Pure validation and URL helpers. Only server modules receive private URLs. */
export interface ChainConfig {
  id: string;
  label: string;
  backend: string;
  beacon?: string;
  chainId?: number;
  genesisHash?: string;
}

export interface PublicChain { id: string; label: string }

function origin(value: unknown): string {
  if (typeof value !== "string") throw new Error("Network endpoint is missing.");
  const url = new URL(value.trim());
  if (!["http:", "https:"].includes(url.protocol) || url.search || url.hash) {
    throw new Error("Network endpoints must use HTTP(S) without query or fragment.");
  }
  return value.trim().replace(/\/+$/, "");
}

export function parseChains(raw: string | undefined, backend = "http://backend:8080", beacon?: string): ChainConfig[] {
  if (!raw?.trim()) return [{ id: "default", label: "Current network", backend: origin(backend.trim() || "http://backend:8080"),
    ...(beacon ? { beacon: origin(beacon) } : {}) }];
  const value: unknown = JSON.parse(raw);
  if (!Array.isArray(value) || value.length === 0 || value.length > 20) throw new Error("Configure 1–20 networks.");
  const seen = new Set<string>();
  return value.map((item: unknown) => {
    if (!item || typeof item !== "object") throw new Error("Invalid network configuration.");
    const row = item as Record<string, unknown>;
    if (typeof row.id !== "string" || !/^[a-z][a-z0-9-]{0,31}$/.test(row.id) || seen.has(row.id)) {
      throw new Error("Network IDs must be unique URL-safe names.");
    }
    if (typeof row.label !== "string" || !row.label.trim() || row.label.length > 80) throw new Error("Invalid network label.");
    if (row.chainId !== undefined && (!Number.isSafeInteger(row.chainId) || (row.chainId as number) < 0)) {
      throw new Error("Invalid expected chain ID.");
    }
    if (row.genesisHash !== undefined && (typeof row.genesisHash !== "string" || !/^0x[0-9a-fA-F]{64}$/.test(row.genesisHash))) {
      throw new Error("Invalid expected genesis hash.");
    }
    seen.add(row.id);
    return { id: row.id, label: row.label, backend: origin(row.backend),
      ...(row.beacon ? { beacon: origin(row.beacon) } : {}),
      ...(row.chainId !== undefined ? { chainId: row.chainId as number } : {}),
      ...(row.genesisHash ? { genesisHash: (row.genesisHash as string).toLowerCase() } : {}) };
  });
}

export function selectChain(chains: ChainConfig[], id: string | null): ChainConfig {
  const chain = id === null ? chains[0] : chains.find((item) => item.id === id);
  if (!chain) throw new Error("Unknown network.");
  return chain;
}

export function publicChains(chains: ChainConfig[]): PublicChain[] {
  return chains.map(({ id, label }) => ({ id, label }));
}

/** Keep a network in shareable URLs, including exports and SSE. Never rewrite external links. */
export function withChain(href: string, id: string | null | undefined): string {
  if (!id || !href.startsWith("/") || href.startsWith("//")) return href;
  const url = new URL(href, "http://explorer.invalid");
  url.searchParams.set("chain", id);
  return url.pathname + url.search + url.hash;
}

export function matchesIdentity(chain: ChainConfig, status: { chain?: { chain_id?: number | null; genesis_hash?: string | null } }): boolean {
  return (chain.chainId === undefined || status.chain?.chain_id === chain.chainId)
    && (chain.genesisHash === undefined || status.chain?.genesis_hash?.toLowerCase() === chain.genesisHash);
}
