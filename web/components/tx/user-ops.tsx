import { AddressLink } from "@/components/address-link";
import { Field, FieldList } from "@/components/stat-card";
import { MISSING } from "@/lib/format";
import type { LogEntry, UserOpEventInfo } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

/**
 * The UserOperations a transaction's logs actually carried. Only a registered
 * entry point produces them — the backend decodes the event solely for those,
 * so every entry listed here ran inside this very bundle transaction.
 */
export function UserOperationList({ logs }: { logs: LogEntry[] }) {
  const ops: UserOpEventInfo[] = [];
  for (const log of logs) {
    for (const op of log.user_ops ?? []) {
      ops.push(op);
    }
  }
  if (ops.length === 0) return null;

  return (
    <section className="panel" aria-label="User operations">
      <header className="panel-head">
        <h2 className="panel-title">
          ERC-4337 UserOperations <span className="count">{ops.length}</span>
        </h2>
      </header>
      <p className="panel-note">
        Executed inside this bundle transaction through the registered entry
        point. The operation hash ties the event to the signed user operation.
      </p>
      {ops.map((op, index) => (
        <div key={op.user_op_hash ?? index} className="user-op-card">
          <header className="panel-head">
            <h3 className="panel-subtitle mono" title={op.user_op_hash ?? undefined}>
              {op.user_op_hash ? truncateMiddle(op.user_op_hash, 18, 12) : MISSING}
            </h3>
            {op.success === true ? (
              <span className="badge badge-ok">success</span>
            ) : op.success === false ? (
              <span className="badge badge-warn">reverted</span>
            ) : null}
          </header>
          <FieldList>
            <Field label="Sender" wide>
              <AddressLink address={op.sender} full />
            </Field>
            <Field label="Entry point" wide>
              <AddressLink address={op.entry_point} full />
            </Field>
            {op.paymaster ? (
              <Field label="Paymaster" wide>
                <AddressLink address={op.paymaster} full />
              </Field>
            ) : null}
            <Field label="Nonce">
              <span className="mono">{op.nonce ?? MISSING}</span>
            </Field>
            <Field label="Actual gas cost">
              <span className="mono">{op.actual_gas_cost ?? MISSING}</span>
            </Field>
            <Field label="Actual gas used">
              <span className="mono">{op.actual_gas_used ?? MISSING}</span>
            </Field>
          </FieldList>
        </div>
      ))}
    </section>
  );
}