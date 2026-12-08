"use client";

import { createContext, useContext, type ReactNode } from "react";
import type { PublicChain } from "@/lib/chains";

const Context = createContext<string | null>(null);
export function ChainProvider({ id, children }: { id: string | null; children: ReactNode }) {
  return <Context.Provider value={id}>{children}</Context.Provider>;
}
export function useChainId() { return useContext(Context); }
export function ChainField() {
  const id = useChainId();
  return id ? <input type="hidden" name="chain" value={id} /> : null;
}

export function ChainSelector({ chains, selected }: { chains: PublicChain[]; selected: string }) {
  if (chains.length < 2) return null;
  return (
    <form action="/" method="get" className="chain-selector" aria-label="Select network">
      <label htmlFor="network-select">Network</label>
      <select id="network-select" name="chain" defaultValue={selected}>
        {chains.map((chain) => <option value={chain.id} key={chain.id}>{chain.label}</option>)}
      </select>
      <button type="submit" className="button">Switch</button>
    </form>
  );
}
