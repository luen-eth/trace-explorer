/** Beacon observations are tied to a canonical execution hash, never to height alone. */
export interface BeaconObservation {
  state: "observed" | "unavailable";
  reason?: string;
  slot?: string;
  epoch?: string;
  proposer?: string;
  root?: string;
  finalized?: boolean | null;
  observedAt?: string;
}

export interface ExecutionBlock {
  number?: number | null;
  hash?: string | null;
  timestamp?: number | null;
  canonical?: boolean | null;
}

type RecordValue = Record<string, unknown>;
function record(value: unknown): RecordValue {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error("missing beacon response fields");
  return value as RecordValue;
}
function integer(value: unknown): number {
  if (typeof value !== "string" || !/^\d+$/.test(value)) throw new Error("invalid beacon integer");
  const result = Number(value);
  if (!Number.isSafeInteger(result)) throw new Error("beacon integer outside supported range");
  return result;
}
function hash(value: unknown): string {
  if (typeof value !== "string" || !/^0x[0-9a-fA-F]{64}$/.test(value)) throw new Error("invalid beacon hash");
  return value.toLowerCase();
}

export async function observeBeaconBlock(
  block: ExecutionBlock,
  load: (path: string) => Promise<unknown>,
  now = Date.now(),
): Promise<BeaconObservation> {
  try {
    if (!Number.isSafeInteger(block.number) || !Number.isSafeInteger(block.timestamp) || block.canonical !== true) {
      return { state: "unavailable", reason: "A canonical indexed execution block is required." };
    }
    const [genesisBody, specBody, syncBody] = await Promise.all([
      load("/eth/v1/beacon/genesis"), load("/eth/v1/config/spec"), load("/eth/v1/node/syncing"),
    ]);
    const genesis = record(record(genesisBody).data);
    const spec = record(record(specBody).data);
    const sync = record(record(syncBody).data);
    const genesisTime = integer(genesis.genesis_time);
    const seconds = integer(spec.SECONDS_PER_SLOT);
    const epochSlots = integer(spec.SLOTS_PER_EPOCH);
    if (seconds <= 0 || epochSlots <= 0) throw new Error("invalid beacon timing");
    const currentSlot = Math.floor((now / 1000 - genesisTime) / seconds);
    const headSlot = integer(sync.head_slot);
    if (sync.is_syncing !== false || sync.is_optimistic !== false || sync.el_offline === true
        || integer(sync.sync_distance) > 1 || headSlot < currentSlot - 2 || headSlot > currentSlot + 1) {
      return { state: "unavailable", reason: "Beacon data is stale, syncing, or execution is not validated." };
    }
    const delta = block.timestamp! - genesisTime;
    if (delta < 0 || delta % seconds !== 0) {
      return { state: "unavailable", reason: "This execution timestamp has no matching beacon slot." };
    }
    const candidate = delta / seconds;
    if (candidate > headSlot) return { state: "unavailable", reason: "The beacon node has not observed this slot yet." };
    const headerBody = record(await load(`/eth/v1/beacon/headers/${candidate}`));
    const header = record(headerBody.data);
    const message = record(record(header.header).message);
    const root = hash(header.root);
    if (header.canonical !== true || headerBody.execution_optimistic !== false || integer(message.slot) !== candidate) {
      return { state: "unavailable", reason: "The beacon header is not validated canonical data." };
    }
    // Read by the observed root so a reorg between requests cannot bind the
    // execution payload of one block to the header of another.
    const body = record(await load(`/eth/v2/beacon/blocks/${root}`));
    const beacon = record(record(body.data).message);
    const execution = record(record(beacon.body).execution_payload);
    if (body.execution_optimistic !== false || integer(beacon.slot) !== candidate
        || integer(beacon.proposer_index) !== integer(message.proposer_index)
        || integer(execution.block_number) !== block.number
        || hash(execution.block_hash) !== hash(block.hash)
        || integer(execution.timestamp) !== block.timestamp) {
      return { state: "unavailable", reason: "Beacon and indexed execution blocks do not match." };
    }
    const confirmed = record(record(await load(`/eth/v1/beacon/headers/${candidate}`)).data);
    if (confirmed.canonical !== true || hash(confirmed.root) !== root) {
      return { state: "unavailable", reason: "The beacon block changed during observation." };
    }
    return { state: "observed", slot: String(candidate), epoch: String(Math.floor(candidate / epochSlots)),
      proposer: String(integer(beacon.proposer_index)), root,
      finalized: typeof body.finalized === "boolean" ? body.finalized : null,
      observedAt: new Date(now).toISOString() };
  } catch {
    // A provider may echo its authenticated endpoint in an error. Return only
    // a controlled message and never infer metadata for an unsupported fork.
    return { state: "unavailable", reason: "No matching supported beacon response is available." };
  }
}
