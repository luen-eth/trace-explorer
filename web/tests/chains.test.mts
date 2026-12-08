import test from "node:test";
import assert from "node:assert/strict";
import { parseChains, selectChain, publicChains, withChain, matchesIdentity } from "../lib/chains.ts";

const config = JSON.stringify([
  { id: "local", label: "Local", backend: "http://localhost:8081", chainId: 1337 },
  { id: "pos", label: "PoS", backend: "http://localhost:8084", chainId: 1337,
    genesisHash: "0x" + "ab".repeat(32), beacon: "http://localhost:5052" },
]);

test("selection changes the real backend; an unknown selection never falls back", () => {
  const chains = parseChains(config);
  assert.equal(selectChain(chains, "pos").backend, "http://localhost:8084");
  assert.equal(selectChain(chains, null).id, "local");
  assert.throws(() => selectChain(chains, "https://example.org"));
  assert.throws(() => selectChain(chains, ""));
});

test("public choices contain no server endpoints or expected identity secrets", () => {
  assert.deepEqual(publicChains(parseChains(config)), [{ id: "local", label: "Local" }, { id: "pos", label: "PoS" }]);
});

test("links, search, pagination, exports and events preserve a network", () => {
  for (const href of ["/", "/search?q=1", "/blocks?cursor=2", "/api/v1/tokens/0x1/holders.csv", "/api/v1/events"]) {
    const url = new URL(withChain(href, "pos"), "http://localhost");
    assert.equal(url.searchParams.get("chain"), "pos");
  }
  assert.equal(withChain("/txs/0xabc?tab=logs&chain=local#details", "pos"), "/txs/0xabc?tab=logs&chain=pos#details");
  assert.equal(withChain("https://example.org/source", "pos"), "https://example.org/source");
  assert.equal(withChain("//example.org", "pos"), "//example.org");
  assert.equal(withChain("#main", "pos"), "#main");
});

test("chain ID alone cannot conflate two development networks", () => {
  const chain = selectChain(parseChains(config), "pos");
  assert.equal(matchesIdentity(chain, { chain: { chain_id: 1337, genesis_hash: "0x" + "cd".repeat(32) } }), false);
  assert.equal(matchesIdentity(chain, { chain: { chain_id: 1337, genesis_hash: "0x" + "ab".repeat(32) } }), true);
  assert.equal(matchesIdentity(chain, { chain: { chain_id: 1 } }), false);
});

test("invalid and duplicate registry entries are rejected", () => {
  for (const value of ["[]", "{}", config.replace('"pos"', '"local"'), config.replace("http://localhost:8081", "file:///tmp/db")]) {
    assert.throws(() => parseChains(value));
  }
});

test("single backend remains compatible and URL scoping is optional", () => {
  assert.equal(parseChains(undefined, "http://backend:8080/")[0]?.backend, "http://backend:8080");
  assert.equal(withChain("/blocks", null), "/blocks");
});
