import Link from "next/link";
import { Suspense } from "react";

import { getStatusCached } from "@/lib/api";
import { formatInt } from "@/lib/format";

import { Brand } from "./brand";
import { HeaderTools } from "./header-tools";
import { Icon } from "./icon";
import { NavLinks } from "./nav-links";

async function Network() {
  const result = await getStatusCached();
  const chain = result.ok ? result.data.chain : undefined;
  const name = chain?.chain_id === 1 ? "Mainnet" : chain?.label || "Network";

  return (
    <details className="network">
      <summary aria-label={`${name} network information`}>
        <Icon name={chain?.chain_id === 1 ? "eth" : "blocks"} size={20} />
        <span>{name}</span><Icon name="down" size={15} />
      </summary>
      <div className="network-info">
        <strong>{chain?.label || name}</strong>
        <p>{chain?.chain_id != null ? `Chain ID ${formatInt(chain.chain_id)}` : "Network details unavailable"}</p>
        <Link href="/status">Network status <Icon name="right" size={16} /></Link>
      </div>
    </details>
  );
}

export function Header() {
  return (
    <HeaderTools
      brand={<Brand />}
      links={<NavLinks />}
      network={<Suspense fallback={<Link className="network" href="/status">Network</Link>}><Network /></Suspense>}
    />
  );
}
