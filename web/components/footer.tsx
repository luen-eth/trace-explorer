import Link from "@/components/chain-link";

export function Footer() {
  return (
    <footer className="site-footer">
      <div className="shell footer-inner">
        <p className="footer-line">
          Read-only explorer for one indexed EVM chain. Every value on this site is
          served by the indexer API; nothing is priced, inferred or cached in the browser.
        </p>
        <nav className="footer-nav" aria-label="Footer navigation">
          <Link href="/status">Indexer status</Link>
          <Link href="/blocks">Blocks</Link>
          <Link href="/txs">Transactions</Link>
          <Link href="/contracts">Contracts</Link>
          <Link href="/logs">Event logs</Link>
        </nav>
        <p className="footer-line footer-muted">
          Native values are shown in ETH; token amounts use the token&apos;s own decimals and symbol.
          No fiat or token price is displayed anywhere on this site.
        </p>
      </div>
    </footer>
  );
}
