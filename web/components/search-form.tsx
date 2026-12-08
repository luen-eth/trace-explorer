"use client";

import { ChainField } from "./chain-context";

export function SearchForm({ defaultValue }: { defaultValue?: string }) {
  return (
    <form className="search-form" action="/search" method="get" role="search">
      <ChainField />
      <label className="visually-hidden" htmlFor="site-search">
        Search by address, transaction hash, block number or token
      </label>
      <input
        id="site-search"
        name="q"
        type="search"
        className="search-input mono"
        placeholder="0x address, tx hash, block number…"
        defaultValue={defaultValue}
        autoComplete="off"
        spellCheck={false}
        required
      />
      <button type="submit" className="button button-primary">
        Search
      </button>
    </form>
  );
}
