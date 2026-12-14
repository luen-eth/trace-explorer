"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { Icon } from "./icon";
import { SearchForm } from "./search-form";

function toggleTheme() {
  const root = document.documentElement;
  const next = root.dataset.theme === "dark" ? "light" : "dark";
  root.dataset.theme = next;
  try {
    localStorage.setItem("trace-theme", next);
  } catch {
    // The current page can still change themes if storage is unavailable.
  }
}

export function HeaderTools({ brand, links, network }: {
  brand: ReactNode;
  links: ReactNode;
  network: ReactNode;
}) {
  const pathname = usePathname();
  const [expanded, setExpanded] = useState(false);
  const mast = useRef<HTMLElement>(null);
  const menu = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (expanded) mast.current?.querySelector<HTMLAnchorElement>("nav a")?.focus();
  }, [expanded]);

  useEffect(() => {
    function close(event: Event) {
      if (event instanceof KeyboardEvent && event.key !== "Escape") return;
      if (event.target instanceof Node && !(event instanceof KeyboardEvent) && mast.current?.contains(event.target)) return;
      const info = mast.current?.querySelector("details[open]");
      if (event instanceof KeyboardEvent) {
        if (info) info.querySelector("summary")?.focus();
        else if (menu.current?.getAttribute("aria-expanded") === "true") menu.current.focus();
      }
      info?.removeAttribute("open");
      setExpanded(false);
    }
    document.addEventListener("pointerdown", close);
    document.addEventListener("focusin", close);
    document.addEventListener("keydown", close);
    return () => {
      document.removeEventListener("pointerdown", close);
      document.removeEventListener("focusin", close);
      document.removeEventListener("keydown", close);
    };
  }, []);

  return (
    <>
      <header className="site-header" ref={mast} onClick={(e) => {
        if (!(e.target instanceof Element)) return;
        if (!e.target.closest("summary")) mast.current?.querySelector("details[open]")?.removeAttribute("open");
        if (!e.target.closest(".menu-toggle")) setExpanded(false);
      }}>
        <div className="shell header-inner">
          {brand}
          <nav className={expanded ? "main-nav expanded" : "main-nav"} aria-label="Main navigation" id="primary-nav">
            {links}
          </nav>
          {network}
          <button className="theme-toggle" aria-label="Toggle color theme" onClick={toggleTheme} type="button">
            <Icon name="moon" size={21} /><Icon name="sun" size={21} />
          </button>
          <button className="menu-toggle" type="button" ref={menu} aria-label="Main menu"
            aria-expanded={expanded} aria-controls="primary-nav" onClick={() => setExpanded(!expanded)}>
            <Icon name={expanded ? "close" : "menu"} size={21} />
          </button>
        </div>
      </header>
      {pathname !== "/" && pathname !== "/search" && (
        <div className="subhead">
          <div className="shell">
            <Link href="/"><Icon name="left" size={16} />Overview</Link>
            <SearchForm compact />
          </div>
        </div>
      )}
    </>
  );
}
