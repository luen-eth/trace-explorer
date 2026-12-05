import { AddressLink } from "@/components/address-link";
import { JsonView } from "@/components/json-view";
import { MISSING } from "@/lib/format";
import { truncateMiddle } from "@/lib/units";
import type { StateDiffAccount, StateDiffResponse } from "@/lib/types";

/** One hex value rendered as it came from the node; never rounded, never float. */
function HexText({ value }: { value: string | undefined }) {
  if (value === undefined) return <span className="muted">{MISSING}</span>;
  return <span className="mono break" title={value}>{value}</span>;
}

function FieldChange({
  before,
  after,
  state,
}: {
  before?: string | null;
  after?: string | null;
  state?: string;
}) {
  if (state !== undefined) return <HexText value={state} />;
  const hasBefore = before !== undefined && before !== null;
  const hasAfter = after !== undefined && after !== null;
  if (!hasBefore && !hasAfter) return <span className="muted">{MISSING}</span>;
  return (
    <span className="mono break">
      {hasBefore ? <>{before}</> : <span className="muted">{MISSING}</span>}
      {hasBefore && hasAfter ? " → " : ""}
      {hasAfter ? <>{after}</> : <span className="muted">{MISSING}</span>}
    </span>
  );
}

function AccountRow({ account }: { account: StateDiffAccount }) {
  const storage = account.storage ?? [];
  return (
    <tr>
      <td>
        <AddressLink address={account.address} />
      </td>
      <td>
        <FieldChange {...account.balance} />
      </td>
      <td>
        <FieldChange {...account.nonce} />
      </td>
      <td>
        {account.code ? (
          account.code.state !== undefined ? (
            <span className="mono break" title={account.code.state}>
              {truncateMiddle(account.code.state, 12, 8)}
            </span>
          ) : (
            <FieldChange before={account.code.before} after={account.code.after} />
          )
        ) : (
          <span className="muted">{MISSING}</span>
        )}
      </td>
      <td className="col-right">
        <span className="mono">{storage.length > 0 ? storage.length : 0}</span>
      </td>
    </tr>
  );
}

/**
 * The state diff, exactly as the node's prestate tracer returned it. When the
 * node cannot serve one the panel is not rendered at all (the tab is hidden),
 * and this component only ever sees `supported: true`.
 */
export function StateDiffTable({ data }: { data: StateDiffResponse }) {
  const accounts = data.accounts ?? [];
  if (accounts.length === 0) {
    return (
      <p className="panel-note">
        The node traced the transaction but returned no account changes.
      </p>
    );
  }
  return (
    <>
      <p className="panel-note">
        Source: <span className="mono">{data.tracer ?? "prestateTracer"}</span>
        {data.diffMode === false
          ? " — the node ignored diffMode and returned plain prestate values"
          : " — before → after pairs from the node"}
        . Values are the node&apos;s own hex; nothing is recomputed.
      </p>
      <table className="data-table" aria-label="State diff accounts">
        <caption className="sr-only">
          Accounts whose state changed in this transaction
        </caption>
        <thead>
          <tr>
            <th scope="col">Account</th>
            <th scope="col">Balance</th>
            <th scope="col">Nonce</th>
            <th scope="col">Code</th>
            <th scope="col" className="col-right">
              Storage keys
            </th>
          </tr>
        </thead>
        <tbody>
          {accounts.map((account) => (
            <AccountRow key={account.address} account={account} />
          ))}
        </tbody>
      </table>
      <details className="panel-more">
        <summary>Storage changes per account</summary>
        <JsonView
          value={accounts.reduce<Record<string, unknown>>((acc, account) => {
            if (account.storage && account.storage.length > 0) {
              acc[account.address] = account.storage;
            }
            return acc;
          }, {})}
          label="Storage slots"
        />
      </details>
    </>
  );
}

/** Honest fallback when the node cannot serve a state diff. */
export function StateDiffUnavailable({ reason }: { reason: string }) {
  return (
    <p className="panel-note" data-testid="state-diff-unavailable">
      State diff is not available for this node: {reason} The explorer does not
      invent a diff.
    </p>
  );
}