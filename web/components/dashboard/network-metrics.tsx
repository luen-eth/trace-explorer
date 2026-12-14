import Link from "next/link";

import { ErrorState } from "@/components/error-state";
import { Icon } from "@/components/icon";
import { getStatusCached } from "@/lib/api";
import { MISSING, formatInt, formatScaled } from "@/lib/format";
import type { BlockSummary } from "@/lib/types";
import { decimalToBigInt } from "@/lib/units";

import { getRecentBlocks } from "./latest";

// Project only normalized coordinates onto the SVG. Chain quantities stay bigint.
function Sparkline({ points, caption, id }: { points: (bigint | null)[]; caption: string; id: string }) {
  const values = points.filter((point) => point !== null);
  if (values.length < 2) return null;
  const lo = values.reduce((a, b) => a < b ? a : b);
  const hi = values.reduce((a, b) => a > b ? a : b);
  const line = values.map((value, i) => {
    const y = hi === lo ? 20 : 36 - Number((value - lo) * 320n / (hi - lo)) / 10;
    return `${(i * 100 / (values.length - 1)).toFixed(2)},${y}`;
  }).join(" ");
  return (
    <svg className="metric-chart" role="img" aria-label={caption} viewBox="0 0 100 44" preserveAspectRatio="none">
      <title>{caption}</title>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop stopColor="currentColor" stopOpacity=".24" />
          <stop offset="1" stopColor="currentColor" stopOpacity="0" />
        </linearGradient>
      </defs>
      <polygon points={`0,44 ${line} 100,44`} fill={`url(#${id})`} />
      <polyline points={line} fill="none" stroke="currentColor" strokeWidth="1.5"
        strokeLinejoin="round" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

function gasRatio(block: BlockSummary) {
  const used = decimalToBigInt(block.gas_used);
  const limit = decimalToBigInt(block.gas_limit);
  return used === null || !limit ? null : (used * 10000n + limit / 2n) / limit;
}

function interval(block: BlockSummary, previous?: BlockSummary) {
  if (block.timestamp == null || previous?.timestamp == null || block.number == null
    || previous.number !== block.number - 1 || block.timestamp < previous.timestamp) return null;
  return block.timestamp - previous.timestamp;
}

export async function NetworkMetrics() {
  const [status, blocks] = await Promise.all([getStatusCached(), getRecentBlocks()]);
  if (!status.ok) return <ErrorState error={status.error} testId="dashboard-error" />;
  const { stats, indexed } = status.data;
  const sample = blocks.ok ? [...(blocks.data.items ?? [])].reverse() : [];
  const latest = sample.at(-1);
  const gas = latest && gasRatio(latest);
  const times = sample.map((v, i) => interval(v, sample[i - 1])).filter((t) => t !== null);
  const average = times.length ? times.reduce((a, b) => a + b, 0) / times.length : null;
  const fee = formatScaled(latest?.base_fee, 9, 6);
  const height = latest?.number ?? indexed?.number;
  const measures = [
    {
      icon: "gas", label: "Gas usage", href: "/blocks",
      value: gas == null ? MISSING : formatScaled(String(gas), 2), unit: gas == null ? "" : "%",
      foot: "Latest indexed block", chart: sample.map(gasRatio), caption: "Gas used as a share of the block limit",
    },
    {
      icon: "blocks", label: "Latest block", href: "/blocks",
      value: formatInt(height), unit: "",
      foot: average === null ? "Indexed height" : `${Number(average.toFixed(2))}s avg. block time`,
      chart: times.map((t) => BigInt(t)), caption: "Seconds between consecutive blocks",
    },
    {
      icon: "transfer", label: "Transactions", href: "/txs",
      value: formatInt(stats?.transactions), unit: "",
      foot: stats?.is_estimate ? "Estimated total" : "Indexed total",
      chart: sample.map((b) => b.tx_count == null ? null : BigInt(b.tx_count)), caption: "Transactions per block",
    },
    {
      icon: "eth", label: "Base fee", href: "/status",
      value: fee === "0" && decimalToBigInt(latest?.base_fee) ? "<0.000001" : fee ?? MISSING,
      unit: fee == null ? "" : "Gwei", foot: fee == null ? "Unavailable" : "Per gas unit",
      chart: sample.map((b) => decimalToBigInt(b.base_fee)), caption: "Base fee per gas unit",
    },
  ] as const;

  return (
    <div className="metrics" data-testid="dashboard-stats">
      {measures.map(({ icon, label, href, value, unit, foot, chart, caption }) => (
        <Link key={icon} href={href} className="metric">
          <span className="metric-label"><Icon name={icon} size={17} />{label}</span>
          <span className="metric-value">{value}{unit && <small>{unit}</small>}</span>
          <span className="metric-foot">{foot}</span>
          <Sparkline points={chart} id={`chart-${icon}`} caption={`${caption} · last ${sample.length} indexed blocks`} />
        </Link>
      ))}
    </div>
  );
}
