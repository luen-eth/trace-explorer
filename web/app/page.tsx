import Link from "next/link";
import { Suspense } from "react";
import { preload } from "react-dom";

import { LatestBlocksSection, LatestTransactionsSection } from "@/components/dashboard/latest";
import { DashboardLiveSummary, OverviewSection } from "@/components/dashboard/overview";
import { NetworkMetrics } from "@/components/dashboard/network-metrics";
import { Icon } from "@/components/icon";
import { SearchForm } from "@/components/search-form";
import { StatsSkeleton, TableSkeleton } from "@/components/skeleton";
import { getStatusCached } from "@/lib/api";

export const dynamic = "force-dynamic";

async function ChainName() {
  const status = await getStatusCached();
  return status.ok && status.data.chain?.chain_id === 1 ? "Ethereum" : "EVM";
}

export default function DashboardPage() {
  preload("/assets/mountain.webp", { as: "image", fetchPriority: "high" });
  return (
    <>
      <section className="dashboard-hero">
        <div className="shell">
          <h1 data-testid="page-title"><Suspense fallback="EVM"><ChainName /></Suspense> <span>Explorer</span></h1>
          <SearchForm />
        </div>
      </section>
      <div className="shell dashboard">
        <Suspense fallback={<div className="metrics-loading"><StatsSkeleton /></div>}>
          <NetworkMetrics />
        </Suspense>
        <div className="activity-heading">
          <h2>Network activity</h2>
          <Suspense fallback={<span className="muted">Connecting…</span>}>
            <DashboardLiveSummary />
          </Suspense>
        </div>
        <div className="dashboard-activity">
          <section className="panel" aria-labelledby="latest-blocks-title">
            <header className="panel-head">
              <h2 className="panel-title" id="latest-blocks-title">Latest blocks</h2>
              <Link href="/blocks" className="activity-link" aria-label="View all blocks">
                View all <Icon name="right" size={16} />
              </Link>
            </header>
            <Suspense fallback={<TableSkeleton rows={6} columns={3} label="Loading latest blocks" />}>
              <LatestBlocksSection />
            </Suspense>
          </section>
          <section className="panel" aria-labelledby="latest-transactions-title">
            <header className="panel-head">
              <h2 className="panel-title" id="latest-transactions-title">Latest transactions</h2>
              <Link href="/txs" className="activity-link" aria-label="View all transactions">
                View all <Icon name="right" size={16} />
              </Link>
            </header>
            <Suspense fallback={<TableSkeleton rows={6} columns={4} label="Loading latest transactions" />}>
              <LatestTransactionsSection />
            </Suspense>
          </section>
        </div>
        <div className="network-details">
          <Suspense fallback={<StatsSkeleton />}>
            <OverviewSection />
          </Suspense>
        </div>
      </div>
    </>
  );
}
