import Link from "@/components/chain-link";

import { addressPath } from "@/lib/routes";
import { MISSING } from "@/lib/format";
import { truncateMiddle } from "@/lib/units";

import { CopyButton } from "./copy-button";

/**
 * Address rendered exactly as returned by the API (already checksummed),
 * truncated for dense tables, with the full value in the title and a copy button.
 */
export function AddressLink({
  address,
  full = false,
  label,
  head = 8,
  tail = 6,
}: {
  address: string | null | undefined;
  full?: boolean;
  label?: string;
  head?: number;
  tail?: number;
}) {
  if (!address) {
    return <span className="muted">{label ?? MISSING}</span>;
  }
  const text = full ? address : truncateMiddle(address, head, tail);
  return (
    <span className="mono inline-value">
      <Link href={addressPath(address)} title={address} className="link">
        {label ? `${label} ${text}` : text}
      </Link>
      <CopyButton value={address} label="Copy address" compact />
    </span>
  );
}
