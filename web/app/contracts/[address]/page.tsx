import Link from "@/components/chain-link";
import { Suspense } from "react";

import { AddressLink } from "@/components/address-link";
import { CopyButton } from "@/components/copy-button";
import { EmptyState } from "@/components/empty-state";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { IndexedAsOf } from "@/components/indexed-as-of";
import { JsonView, TextBlock } from "@/components/json-view";
import { PageHeading } from "@/components/page-heading";
import { DetailSkeleton } from "@/components/skeleton";
import { Field, FieldList } from "@/components/stat-card";
import { VerificationBadge } from "@/components/badge";
import { DataTable, NumberCell } from "@/components/table";
import { getContract } from "@/lib/api";
import { MISSING, formatInt } from "@/lib/format";
import { tokenPath } from "@/lib/routes";
import type { ContractDetailResponse, ImmutableRef } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

export const dynamic = "force-dynamic";

interface PageProps {
  params: Promise<{ address: string }>;
}

export async function generateMetadata({ params }: PageProps) {
  const { address } = await params;
  return { title: `Contract ${truncateMiddle(address, 8, 6)}` };
}

export default async function ContractPage({ params }: PageProps) {
  const { address } = await params;

  return (
    <>
      <PageHeading
        title={`Contract ${truncateMiddle(address, 8, 6)}`}
        testId="page-title"
        subtitle={
          <span className="inline-value">
            <span className="mono" title={address}>
              {address}
            </span>
            <CopyButton value={address} label="Copy contract address" />
          </span>
        }
      />
      <Suspense fallback={<DetailSkeleton rows={10} />}>
        <ContractDetailView address={address} />
      </Suspense>
      <Suspense fallback={<p className="data-note">Checking indexed head…</p>}>
        <IndexedAsOf prefix="This contract" />
      </Suspense>
    </>
  );
}

async function ContractDetailView({ address }: { address: string }) {
  const result = await getContract(address);

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return (
        <EmptyState title="Contract not indexed" testId="contract-not-indexed">
          No contract is indexed at this address yet. The indexer may still be backfilling.
        </EmptyState>
      );
    }
    return <ErrorState error={result.error} testId="contract-error" />;
  }

  const data: ContractDetailResponse = result.data;
  const contract = data.contract;
  if (!contract) {
    return (
      <EmptyState title="Contract not indexed" testId="contract-not-indexed">
        The backend returned no contract record for this address.
      </EmptyState>
    );
  }

  const proxy = data.proxy ?? null;
  const creations = data.creations ?? [];
  const history = proxy?.history ?? [];

  return (
    <div className="stack">
      <section className="panel" aria-label="Contract overview" data-testid="contract-overview">
        <header className="panel-head">
          <h2 className="panel-title">Overview</h2>
          <VerificationBadge verification={contract.verification} />
        </header>
        <FieldList>
          <Field label="Address" wide>
            <AddressLink address={contract.address ?? address} full />
          </Field>
          <Field label="Creator">
            <AddressLink address={contract.creator} />
          </Field>
          <Field label="Creation transaction" wide>
            <HashLink hash={contract.creation_tx_hash} kind="tx" />
          </Field>
          <Field label="Creation block">
            <span className="mono">{formatInt(contract.creation_block ?? null)}</span>
          </Field>
          <Field label="Code size">
            <span className="mono">{formatInt(contract.code_len ?? null)} bytes</span>
          </Field>
          <Field label="Code hash" wide>
            <HashLink hash={contract.code_hash} kind="plain" />
          </Field>
          <Field label="Match type">
            <span className="mono">{contract.match_type ?? MISSING}</span>
          </Field>
          <Field label="Source name">
            <span className="mono">{contract.source_name ?? MISSING}</span>
          </Field>
          <Field label="Token">
            {data.is_token === true || contract.is_token === true ? (
              <span>
                <span className="badge badge-accent">token</span>{" "}
                <Link href={tokenPath(address)} className="link">
                  open token page
                </Link>
              </span>
            ) : (
              <span className="badge badge-neutral">not a detected token</span>
            )}
          </Field>
        </FieldList>
        <p className="panel-note">
          A verification value is only full, partial or unverified. An ABI alone never
          implies that the source code is verified.
        </p>
      </section>

      <section className="panel" aria-label="Bytecode">
        <header className="panel-head">
          <h2 className="panel-title">Bytecode</h2>
          <span className="badge badge-muted">{formatInt(contract.code_len ?? null)} bytes</span>
        </header>
        <TextBlock
          value={contract.bytecode}
          label="Deployed bytecode"
          emptyLabel="The backend did not include bytecode for this contract."
        />
      </section>

      <section className="panel" aria-label="Proxy">
        <header className="panel-head">
          <h2 className="panel-title">Proxy</h2>
          {proxy?.kind ? <span className="badge badge-accent mono">{proxy.kind}</span> : null}
          {proxy?.uups_candidate === true ? (
            <span className="badge badge-warn" title="The backend flagged this as a possible UUPS proxy.">
              UUPS candidate
            </span>
          ) : null}
        </header>
        {!proxy ? (
          <p className="panel-note">No proxy pattern was detected for this address.</p>
        ) : (
          <>
            <FieldList>
              <Field label="Kind" wide>
                <span className="mono">{proxy.kind ?? MISSING}</span>
              </Field>
              <Field label="Implementation" wide>
                <AddressLink address={proxy.implementation} full />
              </Field>
              <Field label="Beacon" wide>
                <AddressLink address={proxy.beacon} full />
              </Field>
              <Field label="Admin" wide>
                <AddressLink address={proxy.admin} full />
              </Field>
              <Field label="UUPS candidate">
                <span>{proxy.uups_candidate === true ? "yes" : proxy.uups_candidate === false ? "no" : MISSING}</span>
              </Field>
            </FieldList>
            {proxy.implementation_abi ? (
              <div className="panel-sub">
                <p className="panel-note">
                  Calls to this proxy are delegated to the implementation, so its ABI is the ABI a
                  caller of this address is actually interacting with. It is shown here for
                  reference and never presented as this proxy&apos;s own source.
                </p>
                <header className="panel-head">
                  <h3 className="panel-subtitle">Implementation ABI</h3>
                  <VerificationBadge verification={proxy.implementation_abi.verification} />
                </header>
                {proxy.implementation_abi.abi ? (
                  <JsonView value={proxy.implementation_abi.abi} label="Implementation ABI" />
                ) : (
                  <p className="panel-note">
                    The implementation contract has no verified ABI on record.
                  </p>
                )}
              </div>
            ) : null}
            {history.length === 0 ? (
              <p className="panel-note">No proxy implementation history was recorded.</p>
            ) : (
              <DataTable
                caption="Proxy implementation history"
                columns={[
                  { key: "kind", label: "Kind" },
                  { key: "impl", label: "Implementation" },
                  { key: "first", label: "First seen", align: "right" },
                  { key: "last", label: "Last seen", align: "right" },
                ]}
              >
                {history.map((entry, index) => (
                  <tr key={`${entry.implementation ?? "impl"}-${index}`}>
                    <td className="mono">{entry.kind ?? MISSING}</td>
                    <td>
                      <AddressLink address={entry.implementation} />
                    </td>
                    <NumberCell>{formatInt(entry.first_seen_block ?? null)}</NumberCell>
                    <NumberCell>
                      {entry.last_seen_block === null || entry.last_seen_block === undefined
                        ? "current"
                        : formatInt(entry.last_seen_block)}
                    </NumberCell>
                  </tr>
                ))}
              </DataTable>
            )}
          </>
        )}
      </section>

      <section className="panel" aria-label="Creation attempts">
        <header className="panel-head">
          <h2 className="panel-title">Creation attempts</h2>
        </header>
        {creations.length === 0 ? (
          <p className="panel-note">No creation attempt was recorded for this address.</p>
        ) : (
          <DataTable
            caption="Creation attempts"
            columns={[
              { key: "tx", label: "Transaction" },
              { key: "factory", label: "Factory" },
              { key: "block", label: "Block", align: "right" },
              { key: "result", label: "Result" },
            ]}
          >
            {creations.map((creation, index) => (
              <tr key={`${creation.tx_hash ?? "creation"}-${index}`}>
                <td>
                  <HashLink hash={creation.tx_hash} kind="tx" />
                </td>
                <td>
                  {creation.factory ? <AddressLink address={creation.factory} /> : <span className="muted">direct</span>}
                </td>
                <NumberCell>{formatInt(creation.block_number ?? null)}</NumberCell>
                <td>
                  {creation.succeeded === true ? (
                    <span className="badge badge-ok">succeeded</span>
                  ) : creation.succeeded === false ? (
                    <span className="badge badge-bad">failed</span>
                  ) : (
                    <span className="muted">unknown</span>
                  )}
                </td>
              </tr>
            ))}
          </DataTable>
        )}
        <p className="panel-note">
          Failed creation attempts are kept: a revert does not remove the attempt from the
          index.
        </p>
      </section>

      <section className="panel" aria-label="Source code and ABI">
        <header className="panel-head">
          <h2 className="panel-title">Source &amp; ABI</h2>
          <VerificationBadge verification={contract.verification} />
        </header>
        {(contract.compiler_version || contract.verified_at) && (
          <FieldList>
            {contract.compiler_version && (
              <Field label="Compiler">
                <span className="mono">{contract.compiler_version}</span>
              </Field>
            )}
            {contract.verified_at && (
              <Field label="Verified at">
                <span className="mono">{contract.verified_at}</span>
              </Field>
            )}
          </FieldList>
        )}
        {contract.abi ? (
          <JsonView value={contract.abi} label="ABI" />
        ) : (
          <p className="panel-note">No ABI was returned for this contract.</p>
        )}
        <TextBlock
          value={contract.source_code}
          label="Source code"
          emptyLabel="No verified source code was returned."
        />
        {Array.isArray(contract.immutable_refs) && contract.immutable_refs.length > 0 && (
          <>
            <p className="panel-note">
              This match is partial: the deployed bytecode differs from the artifact only inside
              the windows below, which were recorded as embedded values.
            </p>
            <DataTable
              caption="Immutable windows accepted in the bytecode match"
              columns={[
                { key: "offset", label: "Offset", align: "right" },
                { key: "length", label: "Length", align: "right" },
                { key: "observed", label: "Observed on chain" },
              ]}
            >
              {(contract.immutable_refs as ImmutableRef[]).map((w, index) => (
                <tr key={`immutable-${index}`}>
                  <NumberCell>{w.start !== undefined ? String(w.start) : MISSING}</NumberCell>
                  <NumberCell>{w.length !== undefined ? String(w.length) : MISSING}</NumberCell>
                  <td className="mono">{w.observed ?? MISSING}</td>
                </tr>
              ))}
            </DataTable>
          </>
        )}
      </section>

      <section className="panel" aria-label="Raw contract record">
        <header className="panel-head">
          <h2 className="panel-title">Raw contract record</h2>
        </header>
        <JsonView value={contract} label="Contract JSON" />
      </section>
    </div>
  );
}
