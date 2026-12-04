import Link from "next/link";
import { Suspense } from "react";

import { LatestBlocksSection, LatestTransactionsSection } from "@/components/dashboard/latest";
import { OverviewSection } from "@/components/dashboard/overview";
import { PageHeading } from "@/components/page-heading";
import { StatsSkeleton, TableSkeleton } from "@/components/skeleton";

// Chain data changes constantly: render on every request, never prerender.
export const dynamic = "force-dynamic";

export default function DashboardPage() {
  return (
    <>
      <PageHeading
        title="Chain overview"
        subtitle="Blocks, transactions and indexer health for the chain this explorer indexes. Every figure below comes from the indexer API at request time."
        testId="page-title"
      />

      {/* The overview streams in (three stat grids and a coverage banner).
          The slot reserves its loaded height so nothing below moves. */}
      <div className="overview-slot">
        <Suspense fallback={<StatsSkeleton cards={4} />}>
          <OverviewSection />
        </Suspense>
      </div>

      <div className="grid-2 lists">
        <section className="panel" aria-label="Latest blocks">
          <header className="panel-head">
            <h2 className="panel-title">Latest blocks</h2>
            <Link href="/blocks" className="link">
              All blocks
            </Link>
          </header>
          <Suspense fallback={<TableSkeleton rows={10} columns={6} label="Loading latest blocks" />}>
            <LatestBlocksSection />
          </Suspense>
        </section>

        <section className="panel" aria-label="Latest transactions">
          <header className="panel-head">
            <h2 className="panel-title">Latest transactions</h2>
            <Link href="/txs" className="link">
              All transactions
            </Link>
          </header>
          <Suspense
            fallback={<TableSkeleton rows={10} columns={6} label="Loading latest transactions" />}
          >
            <LatestTransactionsSection />
          </Suspense>
        </section>
      </div>
    </>
  );
}
