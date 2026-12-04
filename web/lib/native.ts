/**
 * Native asset presentation. Ethereum mainnet's native asset is ETH with 18
 * decimals (chain identity, not a price); the local test chain uses the same
 * wei unit. Overridable per deployment with NATIVE_SYMBOL / NATIVE_DECIMALS.
 */
export const NATIVE_SYMBOL = process.env.NATIVE_SYMBOL ?? "ETH";
export const NATIVE_DECIMALS = Number(process.env.NATIVE_DECIMALS ?? "18");
