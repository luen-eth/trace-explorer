import { Suspense } from "react";

import { AddressOverview } from "@/components/address/overview";
import { AddressTabsSection } from "@/components/address/tab-list";
import { CopyButton } from "@/components/copy-button";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton, TableSkeleton } from "@/components/skeleton";
import {
  firstParam,
  parseAddressTab,
  readCursorState,
  type SearchParams,
} from "@/lib/routes";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

interface PageProps {
  params: Promise<{ address: string }>;
  searchParams: Promise<SearchParams>;
}

export async function generateMetadata({ params }: PageProps) {
  const { address } = await params;
  return { title: `Address ${truncateMiddle(address, 10, 8)}` };
}

export default async function AddressPage({ params, searchParams }: PageProps) {
  const [{ address }, rawParams] = await Promise.all([params, searchParams]);
  const tab = parseAddressTab(firstParam(rawParams.tab));
  const state = readCursorState(rawParams);

  return (
    <>
      <PageHeading
        title={`Address ${truncateMiddle(address, 10, 8)}`}
        testId="page-title"
        subtitle={
          <span className="inline-value">
            <span className="mono" title={address}>
              {address}
            </span>
            <CopyButton value={address} label="Copy address" />
          </span>
        }
      />
      <Suspense fallback={<DetailSkeleton rows={8} />}>
        <AddressOverview address={address} />
      </Suspense>
      <Suspense fallback={<TableSkeleton rows={10} columns={6} label="Loading activity" />}>
        <AddressTabsSection address={address} tab={tab} state={state} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This address" />
      </Suspense>
    </>
  );
}
