import Link from "@/components/chain-link";

import { MISSING } from "@/lib/format";
import { blockPath, nftCollectionPath, tokenPath, txPath } from "@/lib/routes";
import { truncateMiddle } from "@/lib/units";

import { CopyButton } from "./copy-button";

export type HashKind = "tx" | "block" | "token" | "nft" | "plain" | "contract";

function hrefFor(kind: HashKind, value: string): string | null {
  switch (kind) {
    case "tx":
      return txPath(value);
    case "block":
      return blockPath(value);
    case "token":
      return tokenPath(value);
    case "nft":
      return nftCollectionPath(value);
    case "contract":
      return `/contracts/${encodeURIComponent(value)}`;
    case "plain":
      return null;
  }
}

/** A hash or code hash, truncated with its full value in the title. */
export function HashLink({
  hash,
  kind = "plain",
  full = false,
  head,
  tail,
}: {
  hash: string | null | undefined;
  kind?: HashKind;
  full?: boolean;
  head?: number;
  tail?: number;
}) {
  if (!hash) return <span className="muted">{MISSING}</span>;

  const text = full ? hash : truncateMiddle(hash, head ?? 10, tail ?? 8);
  const href = kind === "plain" ? null : hrefFor(kind, hash);

  return (
    <span className="mono inline-value">
      {href ? (
        <Link href={href} title={hash} className="link">
          {text}
        </Link>
      ) : (
        <span title={hash}>{text}</span>
      )}
      <CopyButton value={hash} label="Copy hash" compact />
    </span>
  );
}
