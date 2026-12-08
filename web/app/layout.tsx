import type { Metadata } from "next";
import { Suspense, type ReactNode } from "react";

import { Footer } from "@/components/footer";
import { Header } from "@/components/header";
import { ChainProvider, ChainSelector } from "@/components/chain-context";
import { NetworkSummary } from "@/components/network-summary";
import { configuredChains, requestChain } from "@/lib/chain-server";
import { publicChains } from "@/lib/chains";

import "./globals.css";

export const metadata: Metadata = {
  title: {
    default: "Trace Explorer",
    template: "%s · Trace Explorer",
  },
  description:
    "Read-only explorer for indexed EVM networks: blocks, transactions, addresses, tokens, NFTs, contracts and event logs.",
};

export default async function RootLayout({ children }: { children: ReactNode }) {
  const chains = configuredChains();
  const selected = await requestChain();
  return (
    <html lang="en">
      <body>
        <ChainProvider key={selected.id} id={chains.length > 1 ? selected.id : null}>
        <a className="skip-link" href="#main">
          Skip to main content
        </a>
        <Header />
        <main id="main" className="shell main-content">
          <ChainSelector chains={publicChains(chains)} selected={selected.id} />
          <Suspense fallback={<p className="network-summary">Loading network coverage…</p>}>
            <NetworkSummary />
          </Suspense>
          {children}
        </main>
        <Footer />
        </ChainProvider>
      </body>
    </html>
  );
}
