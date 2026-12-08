import Link from "@/components/chain-link";

import { NavLinks } from "./nav-links";
import { SearchForm } from "./search-form";

export function Header() {
  return (
    <header className="site-header">
      <div className="shell header-inner">
        <Link className="brand" href="/">
          <span className="brand-mark" aria-hidden="true" />
          <span>Trace Explorer</span>
        </Link>
        <nav className="main-nav" aria-label="Main navigation">
          <NavLinks />
        </nav>
        <SearchForm />
      </div>
    </header>
  );
}
