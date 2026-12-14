"use client";

import { useEffect, useRef, useState } from "react";

import { SEARCH_SCOPES, type SearchScope } from "@/lib/routes";
import { Icon } from "./icon";

export function SearchForm({ defaultValue, defaultScope = "", compact = false }: {
  defaultValue?: string;
  defaultScope?: SearchScope;
  compact?: boolean;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [scope, setScope] = useState<SearchScope>(defaultScope);
  const [narrow, setNarrow] = useState(false);

  useEffect(() => {
    const media = window.matchMedia("(max-width: 730px)");
    const update = () => setNarrow(media.matches);
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);

  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (event.key !== "/" || event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
      const target = event.target;
      if (target instanceof HTMLElement && (target.isContentEditable || target.closest("input,textarea,select"))) return;
      event.preventDefault();
      input.current?.focus();
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, []);

  return (
    <form className={compact ? "search-form compact" : "search-form"} action="/search" method="get" role="search">
      <label className="search-scope">
        <span className="visually-hidden">Search category</span>
        <select value={scope} onChange={(event) => setScope(event.target.value as SearchScope)}>
          {Object.entries(SEARCH_SCOPES).map(([key, name]) => <option key={key} value={key}>{name}</option>)}
        </select>
        <Icon name="down" size={16} />
      </label>
      <input
        id="site-search"
        ref={input}
        name="q"
        type="search"
        className="search-input"
        aria-label="Search by address, transaction hash, block number or token"
        aria-keyshortcuts="/"
        placeholder={compact || narrow ? "Search the chain" : "Search by address, transaction hash, block or token"}
        defaultValue={defaultValue}
        autoComplete="off"
        spellCheck={false}
        required
      />
      {scope && <input type="hidden" name="scope" value={scope} />}
      <kbd aria-hidden="true">/</kbd>
      <button type="submit" className="search-submit" aria-label="Search"><Icon name="search" size={22} /></button>
    </form>
  );
}
