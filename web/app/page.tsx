import Link from "@/components/chain-link";
import { Suspense } from "react";

import { LatestBlocksSection, LatestTransactionsSection } from "@/components/dashboard/latest";
import { DashboardLiveSummary, OverviewSection } from "@/components/dashboard/overview";
import { PageHeading } from "@/components/page-heading";
import { StatsSkeleton, TableSkeleton } from "@/components/skeleton";

// Chain data changes constantly: render on every request, never prerender.
export const dynamic = "force-dynamic";

export default function DashboardPage() {
  return (
    <>
      <div className="dashboard-hero">
        <div className="dashboard-intro">
          <PageHeading
            title="Chain overview"
            subtitle="Explore indexed blocks, transactions, accounts and contracts."
            testId="page-title"
          />
          <Link href="/status" className="dashboard-status-link">
            Network status <span aria-hidden="true">→</span>
          </Link>
        </div>
        <div className="dashboard-head-slot">
          <Suspense fallback={<StatsSkeleton cards={3} />}>
            <DashboardLiveSummary />
          </Suspense>
        </div>
      </div>

      <div className="grid-2 dashboard-activity">
        <section className="panel" aria-labelledby="latest-blocks-title">
          <header className="panel-head">
            <h2 className="panel-title" id="latest-blocks-title">Latest blocks</h2>
            <Link href="/blocks" className="activity-link">
              All blocks <span aria-hidden="true">→</span>
            </Link>
          </header>
          <Suspense fallback={<TableSkeleton rows={10} columns={6} label="Loading latest blocks" />}>
            <LatestBlocksSection />
          </Suspense>
        </section>

        <section className="panel" aria-labelledby="latest-transactions-title">
          <header className="panel-head">
            <h2 className="panel-title" id="latest-transactions-title">Latest transactions</h2>
            <Link href="/txs" className="activity-link">
              All transactions <span aria-hidden="true">→</span>
            </Link>
          </header>
          <Suspense
            fallback={<TableSkeleton rows={10} columns={6} label="Loading latest transactions" />}
          >
            <LatestTransactionsSection />
          </Suspense>
        </section>
      </div>

      <Suspense fallback={<StatsSkeleton cards={4} />}>
        <OverviewSection />
      </Suspense>
    </>
  );
}
