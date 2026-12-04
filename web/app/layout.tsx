import type { Metadata } from "next";
import type { ReactNode } from "react";

import { Footer } from "@/components/footer";
import { Header } from "@/components/header";

import "./globals.css";

export const metadata: Metadata = {
  title: {
    default: "Trace Explorer",
    template: "%s · Trace Explorer",
  },
  description:
    "Read-only block explorer for a single indexed EVM chain: blocks, transactions, addresses, tokens, NFTs, contracts and event logs.",
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <a className="skip-link" href="#main">
          Skip to main content
        </a>
        <Header />
        <main id="main" className="shell main-content">
          {children}
        </main>
        <Footer />
      </body>
    </html>
  );
}
