import { MISSING, formatIntegerString, formatTokenAmount } from "@/lib/format";

import { Badge } from "./badge";

/**
 * Renders an integer amount from the API.
 *
 * - `native`: the value is wei; it is shown as grouped decimal digits with the
 *   "wei" unit. No native symbol or fiat price is ever invented.
 * - token: the value is scaled with the token's own `decimals`. When the backend
 *   could not read `decimals`, the raw value is shown and the decimals are
 *   labelled unknown — never assumed to be 18.
 */
export function Amount({
  value,
  decimals,
  symbol,
  native = false,
}: {
  value: string | null | undefined;
  decimals?: number | null;
  symbol?: string | null;
  native?: boolean;
}) {
  const grouped = formatIntegerString(value);
  const title = grouped === null ? undefined : `${grouped} (base units)`;

  if (native) {
    return (
      <span className="amount" title={title}>
        <span className="amount-value">{grouped ?? MISSING}</span>
        <span className="amount-unit">wei</span>
      </span>
    );
  }

  if (typeof decimals === "number") {
    const scaled = formatTokenAmount(value, decimals, 6);
    return (
      <span className="amount" title={title}>
        <span className="amount-value">{scaled ?? MISSING}</span>
        <span className="amount-unit">{symbol ?? `${decimals} dp`}</span>
      </span>
    );
  }

  return (
    <span className="amount" title={title}>
      <span className="amount-value">{grouped ?? MISSING}</span>
      <Badge tone="muted" title="Token decimals could not be read; the raw base-unit value is shown.">
        decimals unknown
      </Badge>
    </span>
  );
}
