import "server-only";
import { requestChain } from "./chain-server";
import { observeBeaconBlock, type BeaconObservation, type ExecutionBlock } from "./beacon";

export async function blockBeacon(block: ExecutionBlock): Promise<BeaconObservation> {
  const chain = await requestChain();
  if (!chain.beacon) return { state: "unavailable", reason: "No beacon API is configured for this network." };
  return observeBeaconBlock(block, async (path) => {
    const response = await fetch(chain.beacon + path, {
      cache: "no-store", headers: { accept: "application/json" }, signal: AbortSignal.timeout(4_000),
    });
    if (!response.ok) throw new Error("Beacon request unavailable");
    return response.json() as Promise<unknown>;
  });
}
