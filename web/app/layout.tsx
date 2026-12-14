import { GeistSans } from "geist/font/sans";
import { GeistMono } from "geist/font/mono";
import type { Metadata } from "next";
import type { ReactNode } from "react";

import { Footer } from "@/components/footer";
import { Header } from "@/components/header";

import "./globals.css";

export const metadata: Metadata = {
  icons: { icon: "/favicon-32.png", apple: "/apple-touch-icon.png" },
  title: {
    default: "Trace Explorer",
    template: "%s · Trace Explorer",
  },
  description:
    "Read-only block explorer for a single indexed EVM chain: blocks, transactions, addresses, tokens, NFTs, contracts and event logs.",
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" className={`${GeistSans.variable} ${GeistMono.variable}`} suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: `(function(){
          var dark = window.matchMedia('(prefers-color-scheme: dark)').matches;
          try {
            var saved = localStorage.getItem('trace-theme');
            if (saved) dark = saved === 'dark';
          } catch {}
          document.documentElement.dataset.theme = dark ? 'dark' : 'light';
        })()` }} />
      </head>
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
