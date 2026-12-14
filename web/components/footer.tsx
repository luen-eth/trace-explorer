import Link from "next/link";

import { Brand } from "./brand";

export function Footer() {
  return (
    <footer className="site-footer">
      <div className="shell footer-inner">
        <Brand />
        <span>Read-only data from your indexer</span>
        <nav className="footer-nav" aria-label="Footer navigation">
          <Link href="/logs">Event logs</Link>
          <Link href="/status">Network status</Link>
        </nav>
      </div>
    </footer>
  );
}
