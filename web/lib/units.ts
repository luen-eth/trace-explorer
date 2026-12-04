// Hex/decimal conversions. Every numeric EVM value is kept as a string or a
// bigint: values above 2^53 must never pass through Number() or parseFloat().

const HEX_PATTERN = /^0x[0-9a-fA-F]*$/;
const DECIMAL_PATTERN = /^[0-9]+$/;

export function isHex(value: string | null | undefined): boolean {
  return typeof value === "string" && HEX_PATTERN.test(value);
}

export function isDecimalString(value: string | null | undefined): boolean {
  return typeof value === "string" && DECIMAL_PATTERN.test(value);
}

/** 0x-prefixed hex (or a bare digit string) to bigint, or null when invalid. */
export function hexToBigInt(value: string | null | undefined): bigint | null {
  if (typeof value !== "string") return null;
  try {
    if (HEX_PATTERN.test(value)) {
      const digits = value.slice(2);
      return digits.length === 0 ? BigInt(0) : BigInt(`0x${digits}`);
    }
    if (DECIMAL_PATTERN.test(value)) return BigInt(value);
  } catch {
    return null;
  }
  return null;
}

/** Decimal string (the documented wire format) to bigint, or null when invalid. */
export function decimalToBigInt(value: string | null | undefined): bigint | null {
  if (typeof value !== "string" || !DECIMAL_PATTERN.test(value)) return null;
  try {
    return BigInt(value);
  } catch {
    return null;
  }
}

export function bigIntToHex(value: bigint): string {
  return `0x${value.toString(16)}`;
}

export function bigIntToDecimal(value: bigint): string {
  return value.toString(10);
}

/** Middle-truncate a long hex string, keeping the head and tail readable. */
export function truncateMiddle(value: string, head = 10, tail = 8): string {
  if (value.length <= head + tail + 1) return value;
  return `${value.slice(0, head)}…${value.slice(-tail)}`;
}
