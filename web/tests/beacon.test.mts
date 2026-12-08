import test from "node:test";
import assert from "node:assert/strict";
import { observeBeaconBlock } from "../lib/beacon.ts";

const root = "0x" + "ab".repeat(32);
const executionHash = "0x" + "cd".repeat(32);
const block = { number: 42, hash: executionHash, timestamp: 1384, canonical: true };
function fixture() {
  return {
    "/eth/v1/beacon/genesis": { data: { genesis_time: "1000" } },
    "/eth/v1/config/spec": { data: { SECONDS_PER_SLOT: "12", SLOTS_PER_EPOCH: "32" } },
    "/eth/v1/node/syncing": { data: { is_syncing: false, is_optimistic: false, sync_distance: "0", head_slot: "32" } },
    "/eth/v1/beacon/headers/32": { execution_optimistic: false, data: { canonical: true, root,
      header: { message: { slot: "32", proposer_index: "9" } } } },
    [`/eth/v2/beacon/blocks/${root}`]: { execution_optimistic: false, finalized: true,
      data: { message: { slot: "32", proposer_index: "9", body: { execution_payload: {
        block_number: "42", block_hash: executionHash, timestamp: "1384",
      } } } } },
  } as Record<string, unknown>;
}

test("slot, epoch, proposer and finality require a real matching response", async () => {
  const data = fixture();
  const seen: string[] = [];
  const result = await observeBeaconBlock(block, async (path) => { seen.push(path); return data[path]; }, 1384000);
  assert.equal(result.state, "observed");
  assert.equal(result.slot, "32");
  assert.equal(result.epoch, "1");
  assert.equal(result.proposer, "9");
  assert.equal(result.finalized, true);
  assert.ok(seen.includes(`/eth/v2/beacon/blocks/${root}`));
});

test("an execution hash mismatch cannot produce beacon labels", async () => {
  const data = fixture();
  const result = await observeBeaconBlock({ ...block, hash: root }, async (path) => data[path], 1384000);
  assert.equal(result.state, "unavailable");
  assert.equal(result.finalized, undefined);
});

test("optimistic, syncing or stale data cannot imply finality", async () => {
  for (const change of [{ is_optimistic: true }, { is_syncing: true }, { head_slot: "1" }]) {
    const data = fixture();
    const sync = data["/eth/v1/node/syncing"] as { data: Record<string, unknown> };
    Object.assign(sync.data, change);
    const result = await observeBeaconBlock(block, async (path) => data[path], 1384000);
    assert.equal(result.state, "unavailable");
  }
});

test("a head replacement during observation invalidates the result", async () => {
  const data = fixture();
  let headers = 0;
  const result = await observeBeaconBlock(block, async (path) => {
    if (path.includes("headers") && ++headers === 2) return { data: { canonical: true, root: executionHash } };
    return data[path];
  }, 1384000);
  assert.equal(result.state, "unavailable");
});

test("unknown finality stays unknown; slot arithmetic alone never creates metadata", async () => {
  const data = fixture();
  delete (data[`/eth/v2/beacon/blocks/${root}`] as Record<string, unknown>).finalized;
  assert.equal((await observeBeaconBlock(block, async (path) => data[path], 1384000)).finalized, null);
  assert.equal((await observeBeaconBlock(block, async () => { throw new Error("offline"); }, 1384000)).state, "unavailable");
});

test("pre-beacon timestamps, noncanonical execution and unsupported payloads stay unavailable", async () => {
  const data = fixture();
  for (const changed of [{ ...block, timestamp: 999 }, { ...block, canonical: false }, { ...block, timestamp: 1385 }]) {
    assert.equal((await observeBeaconBlock(changed, async (path) => data[path], 1384000)).state, "unavailable");
  }
  delete data[`/eth/v2/beacon/blocks/${root}`];
  assert.equal((await observeBeaconBlock(block, async (path) => data[path], 1384000)).state, "unavailable");
});
