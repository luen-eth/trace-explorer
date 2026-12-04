import { MISSING, formatIntegerString, formatNative, formatTokenAmount } from "@/lib/format";
import { NATIVE_DECIMALS, NATIVE_SYMBOL } from "@/lib/native";

import { Badge } from "./badge";

/**
 * Renders an integer amount from the API.
 *
 * - `native`: the value is in the chain's native unit (ETH on mainnet, 18
 *   decimals) and is scaled exactly with bigint; the raw base units stay in the
 *   title. No fiat price is ever shown.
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
    const label = formatNative(value, NATIVE_SYMBOL, NATIVE_DECIMALS, NATIVE_DECIMALS);
    const [shown = MISSING, unit = ""] = [label.slice(0, label.lastIndexOf(" ")), label.slice(label.lastIndexOf(" ") + 1)];
    return (
      <span className="amount" title={title}>
        <span className="amount-value">{shown}</span>
        <span className="amount-unit">{unit}</span>
      </span>
    );
  }

  if (typeof decimals === "number") {
    const scaled = formatTokenAmount(value, decimals, Math.min(decimals, 18));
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
