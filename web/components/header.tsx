import Link from "next/link";

import { NavLinks } from "./nav-links";
import { SearchForm } from "./search-form";

export function Header() {
  return (
    <header className="site-header">
      <div className="shell header-inner">
        <div className="header-top">
          <Link className="brand" href="/">
            <span className="brand-mark" aria-hidden="true">
              ◈
            </span>
            <span className="brand-text">
              Trace Explorer
              <span className="brand-sub">indexed chain data</span>
            </span>
          </Link>
          <SearchForm />
        </div>
        <nav className="main-nav" aria-label="Main navigation">
          <NavLinks />
        </nav>
      </div>
    </header>
  );
}
