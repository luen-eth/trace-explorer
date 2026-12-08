import Link from "@/components/chain-link";

import { AddressLink } from "@/components/address-link";
import { Amount } from "@/components/amount";
import { EstimateBadge, VerificationBadge } from "@/components/badge";
import { ErrorState } from "@/components/error-state";
import { HashLink } from "@/components/hash-link";
import { Field, FieldList, StatCard } from "@/components/stat-card";
import { NotIndexedState } from "@/components/empty-state";
import { getAddressCached } from "@/lib/api";
import { MISSING, formatInt, formatNative, formatTimestamp } from "@/lib/format";
import { contractPath, nftCollectionPath, nftTokenPath, tokenPath } from "@/lib/routes";
import type { AddressResponse } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";


function text(value: string | null | undefined): string {
  return typeof value === "string" && value.length > 0 ? value : MISSING;
}

/** Identity, native balance (with the block it was read at), counters, contract. */
export async function AddressOverview({ address }: { address: string }) {
  const result = await getAddressCached(address);

  if (!result.ok) {
    if (result.error.kind === "not_found") {
      return <NotIndexedState subject={`Address ${address}`} detail={result.error.message} />;
    }
    return <ErrorState error={result.error} testId="address-error" />;
  }

  const data: AddressResponse = result.data;
  const identity = data.address ?? {};
  const native = data.native ?? null;
  const counters = data.counters ?? {};
  const contract = data.contract ?? null;
  const tokens = data.tokens ?? [];
  const nfts = data.nfts ?? [];

  return (
    <div className="stack">
      <section className="panel" aria-label="Address identity" data-testid="address-identity">
        <header className="panel-head">
          <h2 className="panel-title">
            <span className="mono" title={identity.address ?? address}>
              {truncateMiddle(identity.address ?? address, 14, 10)}
            </span>
          </h2>
          {identity.is_contract === true ? (
            <span className="badge badge-accent">contract</span>
          ) : identity.is_contract === false ? (
            <span className="badge badge-neutral">externally owned</span>
          ) : (
            <span className="badge badge-muted">kind unknown</span>
          )}
        </header>
        <FieldList>
          <Field label="Name tag">
            {identity.label ? (
              <span className="badge badge-neutral">{identity.label}</span>
            ) : (
              <span className="muted">no local label</span>
            )}
          </Field>
          <Field label="First activity">
            <span className="mono">
              {formatInt(data.first_activity?.block_number ?? null)} ·{" "}
              {formatTimestamp(data.first_activity?.timestamp ?? null, data.first_activity?.iso ?? null)}
            </span>
          </Field>
          <Field label="Last activity">
            <span className="mono">
              {formatInt(data.last_activity?.block_number ?? null)} ·{" "}
              {formatTimestamp(data.last_activity?.timestamp ?? null, data.last_activity?.iso ?? null)}
            </span>
          </Field>
          <Field label="First seen block">
            <span className="mono">{formatInt(identity.first_seen_block ?? null)}</span>
          </Field>
          <Field label="Last seen block">
            <span className="mono">{formatInt(identity.last_seen_block ?? null)}</span>
          </Field>
          <Field label="Code hash" wide>
            <HashLink hash={identity.code_hash} kind="plain" />
          </Field>
          <Field label="Code size">
            <span className="mono">{formatInt(identity.code_len ?? null)} bytes</span>
          </Field>
          <Field label="Funded by">
            {data.funded_by?.address ? (
              <span className="mono">
                <AddressLink address={data.funded_by.address} />{" "}
                <span className="muted">
                  block {formatInt(data.funded_by.block_number ?? null)}
                </span>
              </span>
            ) : (
              <span className="muted">no inbound native transfer indexed</span>
            )}
          </Field>
        </FieldList>
      </section>

      <section className="panel" aria-label="Native balance" data-testid="native-balance">
        <header className="panel-head">
          <h2 className="panel-title">Native balance</h2>
          {native?.source ? <span className="badge badge-neutral mono">{native.source}</span> : null}
        </header>
        {!native || native.balance === undefined || native.balance === null ? (
          <p className="panel-note">
            The backend did not report a native balance for this address. A balance is
            never derived from token transfers here.
          </p>
        ) : (
          <FieldList>
            <Field label="Balance" wide>
              <span className="mono balance-value">{formatNative(native.balance)}</span>
            </Field>
            <Field label="Read at block">
              <span className="mono">
                {formatInt(native.block_number ?? null)}{" "}
                <HashLink hash={native.block_hash} kind="block" />
              </span>
            </Field>
            <Field label="Source" wide>
              <span className="mono">{text(native.source)}</span>
            </Field>
          </FieldList>
        )}
        <p className="panel-note">
          Balances computed from transfers are never shown as a balance; only the value
          read from the node is displayed.
        </p>
      </section>

      <section className="panel" aria-label="Counters" data-testid="address-counters">
        <header className="panel-head">
          <h2 className="panel-title">Indexed counters</h2>
          <EstimateBadge isEstimate={counters.is_estimate} />
        </header>
        <div className="stat-grid">
          <StatCard label="Transactions" value={formatInt(counters.transactions ?? null)} />
          <StatCard label="Internal calls" value={formatInt(counters.internal ?? null)} />
          <StatCard label="Token transfers" value={formatInt(counters.token_transfers ?? null)} />
          <StatCard label="Logs" value={formatInt(counters.logs ?? null)} />
          <StatCard label="Creations" value={formatInt(counters.creations ?? null)} />
        </div>
        {counters.is_estimate === true ? (
          <p className="panel-note">
            Counters are flagged as an estimate by the backend; they are not exact counts.
          </p>
        ) : null}
      </section>

      {identity.is_contract === true || contract ? (
        <section className="panel" aria-label="Contract" data-testid="contract-card">
          <header className="panel-head">
            <h2 className="panel-title">Contract</h2>
            <Link href={contractPath(address)} className="link">
              Open contract page →
            </Link>
          </header>
          {contract ? (
            <FieldList>
              <Field label="Creator">
                <AddressLink address={contract.creator} />
              </Field>
              <Field label="Creation tx" wide>
                <HashLink hash={contract.creation_tx_hash} kind="tx" />
              </Field>
              <Field label="Creation block">
                <span className="mono">{formatInt(contract.creation_block ?? null)}</span>
              </Field>
              <Field label="Verification">
                <VerificationBadge verification={contract.verification} />
              </Field>
              <Field label="Code hash" wide>
                <HashLink hash={contract.code_hash} kind="plain" />
              </Field>
              <Field label="Code size">
                <span className="mono">{formatInt(contract.code_len ?? null)} bytes</span>
              </Field>
              {contract.delegation ? (
                <Field label="EIP-7702 delegation" wide>
                  <span className="mono">
                    delegates to <AddressLink address={contract.delegation} />
                  </span>
                </Field>
              ) : null}
            </FieldList>
          ) : (
            <p className="panel-note">
              This address holds code, but the backend has no contract record for it yet.
            </p>
          )}
        </section>
      ) : null}

      <div className="grid-2">
        <section className="panel" aria-label="Token holdings">
          <header className="panel-head">
            <h2 className="panel-title">Tokens held</h2>
            <span className="badge badge-neutral">{tokens.length}</span>
          </header>
          {tokens.length === 0 ? (
            <p className="panel-note">No token holdings indexed for this address.</p>
          ) : (
            <ul className="mini-list">
              {tokens.map((holding, index) => (
                <li key={`${holding.token ?? "token"}-${index}`}>
                  <Link href={tokenPath(holding.token ?? "")} className="mono link">
                    {holding.symbol ?? truncateMiddle(holding.token ?? "", 8, 6)}
                  </Link>{" "}
                  <Amount
                    value={holding.balance}
                    decimals={typeof holding.decimals === "number" ? holding.decimals : null}
                    symbol={null}
                  />
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel" aria-label="NFT holdings">
          <header className="panel-head">
            <h2 className="panel-title">NFTs held</h2>
            <span className="badge badge-neutral">{nfts.length}</span>
          </header>
          {nfts.length === 0 ? (
            <p className="panel-note">No NFT holdings indexed for this address.</p>
          ) : (
            <ul className="mini-list">
              {nfts.map((holding, index) => (
                <li key={`${holding.token ?? "nft"}-${index}`}>
                  {holding.token ? (
                    <Link href={nftCollectionPath(holding.token)} className="mono link" title={holding.token}>
                      {truncateMiddle(holding.token, 8, 6)}
                    </Link>
                  ) : (
                    <span className="muted">{MISSING}</span>
                  )}{" "}
                  {holding.range_start || holding.range_end ? (
                    <span className="muted">
                      range {holding.range_start ?? "?"}–{holding.range_end ?? "?"}
                    </span>
                  ) : holding.token && holding.token_id ? (
                    <Link href={nftTokenPath(holding.token, holding.token_id)} className="mono link">
                      #{holding.token_id}
                    </Link>
                  ) : (
                    <span className="muted">#{holding.token_id ?? "?"}</span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
}
