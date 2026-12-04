// Display formatting for EVM values. All arithmetic uses bigint: nothing here
// ever calls Number()/parseFloat() on a wei or token amount.
//
// Native amounts are shown in the chain's native asset (ETH, 18 decimals on
// Ethereum mainnet) from `lib/native.ts`. Token amounts use the token's own
// `decimals` and `symbol`; a missing decimals value is shown as unknown, never
// as 18.

import { NATIVE_DECIMALS, NATIVE_SYMBOL } from "./native";

export const MISSING = "—";

export function groupDigits(digits: string): string {
  return digits.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}

function isValidDecimal(value: string): boolean {
  return /^[0-9]+$/.test(value);
}

/** Group an integer decimal string; returns null when it is not a valid integer. */
export function formatIntegerString(value: string | null | undefined): string | null {
  if (typeof value !== "string" || !isValidDecimal(value)) return null;
  return groupDigits(value);
}

function isSmall(value: number | null | undefined): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

/** Group a plain (possibly large but JSON-number) count such as `tx_count`. */
export function formatCount(value: number | null | undefined): string {
  if (!isSmall(value)) return MISSING;
  return groupDigits(value.toString(10));
}

/** Divide a decimal integer string by 10^decimals and trim trailing zeros. */
export function formatScaled(
  value: string | null | undefined,
  decimals: number,
  maxFractionDigits = 6,
): string | null {
  if (typeof value !== "string" || !isValidDecimal(value)) return null;
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 255) return null;

  const scale = 10n ** BigInt(decimals);
  const raw = BigInt(value);
  const negative = raw < 0n;
  const absolute = negative ? -raw : raw;
  const whole = absolute / scale;
  const fraction = absolute % scale;

  let fractionDigits = fraction.toString(10).padStart(decimals, "0");
  if (fractionDigits.length > maxFractionDigits) {
    fractionDigits = fractionDigits.slice(0, maxFractionDigits);
  }
  fractionDigits = fractionDigits.replace(/0+$/, "");

  const grouped = groupDigits(whole.toString(10));
  const body = fractionDigits.length > 0 ? `${grouped}.${fractionDigits}` : grouped;
  return negative ? `-${body}` : body;
}

/**
 * Token amounts: like formatScaled, but an amount whose only digits are past
 * `maxFractionDigits` (for example 1 wei of an 18-decimals token) is shown in
 * full instead of being silently rounded to "0.000000".
 */
export function formatTokenAmount(
  value: string | null | undefined,
  decimals: number,
  maxFractionDigits = 6,
): string | null {
  if (typeof value !== "string" || !isValidDecimal(value)) return null;
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 255) return null;

  const full = formatScaled(value, decimals, Math.min(decimals, 24));
  if (full === null) return null;

  const [whole = "0", fraction = ""] = full.split(".");
  if (fraction.length <= maxFractionDigits) return full;

  const significant = fraction.search(/[1-9]/);
  // Nothing significant within the short window: show every digit we have.
  if (significant === -1 || significant >= maxFractionDigits) {
    return fraction.length > 18 ? `${whole}.${fraction.slice(0, 18)}` : full;
  }
  const trimmed = fraction.slice(0, maxFractionDigits).replace(/0+$/, "");
  return trimmed.length > 0 ? `${whole}.${trimmed}` : whole;
}

function formatIntStringish(value: string | null | undefined): string {
  const grouped = formatIntegerString(value);
  return grouped === null ? MISSING : grouped;
}

export function formatWei(value: string | null | undefined): string {
  const grouped = formatIntegerString(value);
  return grouped === null ? MISSING : `${grouped} wei`;
}

/**
 * Native value in the chain's own unit, for example "0.069828196404318617 ETH".
 * Exact bigint division by the native decimals; a value that only has digits
 * past the display precision is shown in full rather than rounded to zero.
 */
export function formatNative(
  value: string | null | undefined,
  symbol: string = NATIVE_SYMBOL,
  decimals: number = NATIVE_DECIMALS,
  maxFractionDigits = NATIVE_DECIMALS,
): string {
  const scaled = formatTokenAmount(value, decimals, maxFractionDigits);
  if (scaled === null) return MISSING;
  return `${scaled} ${symbol}`;
}

/** Wei rendered as gwei (10^9 wei), a unit that is not a chain assumption. */
export function formatGwei(value: string | null | undefined): string | null {
  const scaled = formatScaled(value, 9, 9);
  return scaled === null ? null : `${scaled} gwei`;
}

/** Wei divided by 1e18, explicitly labelled so no unit is implied. */
export function formatEther18(value: string | null | undefined): string | null {
  const scaled = formatScaled(value, 18, 8);
  return scaled === null ? null : `${scaled} × 10⁻¹⁸`;
}

export function formatPercent(value: number | null | undefined): string {
  if (!isSmall(value)) return MISSING;
  const rounded = Math.round(value * 100) / 100;
  return `${rounded.toString(10)}%`;
}

/** Deterministic UTC timestamp: avoids locale/hydration differences. */
export function formatTimestamp(
  timestamp: number | null | undefined,
  iso?: string | null,
): string {
  const parsed = isSmall(timestamp) ? new Date(timestamp * 1000) : parseIso(iso);
  if (parsed === null || Number.isNaN(parsed.getTime())) return MISSING;
  return formatUtcDate(parsed);
}

function parseIso(iso: string | null | undefined): Date | null {
  if (typeof iso !== "string" || iso.length === 0) return null;
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? null : date;
}

export function formatUtcDate(date: Date): string {
  const pad = (n: number, width = 2) => n.toString(10).padStart(width, "0");
  return (
    `${date.getUTCFullYear().toString(10)}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())}` +
    ` ${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}:${pad(date.getUTCSeconds())} UTC`
  );
}

/**
 * The printable UTF-8 text of a hex value, or null when any byte is not
 * printable ASCII: extraData carries a client string, never markup.
 */
export function hexText(value: string | null | undefined): string | null {
  if (typeof value !== "string" || !value.startsWith("0x")) return null;
  const raw = value.slice(2);
  if (raw.length === 0 || raw.length % 2 !== 0) return null;
  const bytes: number[] = [];
  for (let i = 0; i < raw.length; i += 2) {
    const byte = Number.parseInt(raw.slice(i, i + 2), 16);
    if (Number.isNaN(byte)) return null;
    if (byte < 0x20 && byte !== 0x09 && byte !== 0x0a && byte !== 0x0d) return null;
    if (byte > 0x7e) return null;
    bytes.push(byte);
  }
  const text = new TextDecoder().decode(new Uint8Array(bytes)).trim();
  return text.length > 0 ? text : null;
}

export function formatBytes(value: string | null | undefined): string {
  const grouped = formatIntegerString(value);
  return grouped === null ? MISSING : `${grouped} bytes`;
}

export function formatInt(value: number | null | undefined): string {
  return isSmall(value) ? groupDigits(Math.trunc(value).toString(10)) : MISSING;
}

/** `gasUsed × effectiveGasPrice` fee display, with the formula kept visible. */
export function formatFeeBreakdown(
  gasUsed: string | null | undefined,
  effectiveGasPrice: string | null | undefined,
): { product: string; formula: string } {
  const used = typeof gasUsed === "string" && isValidDecimal(gasUsed) ? BigInt(gasUsed) : null;
  const price =
    typeof effectiveGasPrice === "string" && isValidDecimal(effectiveGasPrice)
      ? BigInt(effectiveGasPrice)
      : null;

  if (used === null || price === null) {
    return {
      product: MISSING,
      formula: `${formatIntStringish(gasUsed)} gas × ${formatGwei(effectiveGasPrice) ?? MISSING}`,
    };
  }

  const product = used * price;
  return {
    product: formatNative(product.toString(10)),
    formula: `${groupDigits(used.toString(10))} gas × ${formatGwei(effectiveGasPrice) ?? MISSING}`,
  };
}

/** "1 row on this page" / "25 rows on this page". */
export function rowsLabel(count: number): string {
  return `${count} ${count === 1 ? "row" : "rows"} on this page`;
}

export function percentageOf(part: number | null, whole: number | null): number | null {
  if (!isSmall(part) || !isSmall(whole) || whole === 0) return null;
  return (part / whole) * 100;
}
