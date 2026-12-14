import { AddressLink } from "@/components/address-link";
import { Field, FieldList } from "@/components/stat-card";
import { Icon } from "@/components/icon";
import { Badge, type BadgeTone } from "@/components/badge";
import { MISSING, formatNative, formatIntegerString } from "@/lib/format";
import type { TraceFrame, TraceInfo } from "@/lib/types";
import { truncateMiddle } from "@/lib/units";

const CALL_TONES: Record<string, BadgeTone> = {
  CALL: "accent",
  STATICCALL: "neutral",
  DELEGATECALL: "warn",
  CALLCODE: "warn",
  CREATE: "ok",
  CREATE2: "ok",
  SELFDESTRUCT: "bad",
};

function frameTone(frame: TraceFrame): BadgeTone {
  const type = frame.call_type ?? "";
  return CALL_TONES[type] ?? "neutral";
}

function FrameRow({ frame, index }: { frame: TraceFrame; index: number }) {
  const depth = typeof frame.depth === "number" ? Math.max(1, Math.min(frame.depth, 16)) : 1;
  const failed = Boolean(frame.error) || frame.frame_success === false;

  const destination = frame.to || frame.created_address;
  return (
    <li className="trace-row" style={{ marginInlineStart: `min(${(depth - 1) * 1.05}rem, 12%)` }}>
      <details open={index === 0}>
        <summary>
          <Icon name="down" size={15} />
          <Badge tone={frameTone(frame)}>{frame.call_type ?? `Call ${index}`}</Badge>
          <span className="mono trace-path">{frame.path ?? MISSING}</span>
          <span className="mono trace-endpoint">
            {frame.from ? truncateMiddle(frame.from, 6, 4) : MISSING}
            {" → "}{destination ? truncateMiddle(destination, 6, 4) : MISSING}
          </span>
          <span className="trace-badges">
            {failed ? <Badge tone="bad" title={frame.error ?? undefined}>reverted</Badge> : null}
            {!failed && frame.frame_success === true ? <Badge tone="ok">success</Badge> : null}
            {frame.frame_success === true && frame.committed_effect === false ? (
              <Badge tone="warn" title="The call succeeded, but a surrounding call reverted.">
                effects rolled back
              </Badge>
            ) : null}
            {frame.committed_effect === true ? <Badge tone="accent">committed effect</Badge> : null}
            {frame.precompile === true ? <Badge tone="muted">precompile</Badge> : null}
            {frame.top_level === true ? <Badge tone="neutral">top level</Badge> : null}
          </span>
        </summary>
        <FieldList>
          <Field label="From"><AddressLink address={frame.from} full /></Field>
          <Field label="To"><AddressLink address={frame.to} full /></Field>
          {frame.created_address && <Field label="Created contract" wide><AddressLink address={frame.created_address} full /></Field>}
          <Field label="Value"><span className="mono">{formatNative(frame.value)}</span></Field>
          <Field label="Gas used / supplied">
            <span className="mono">{formatIntegerString(frame.gas_used) ?? MISSING} / {formatIntegerString(frame.gas) ?? MISSING}</span>
          </Field>
          {frame.error && <Field label="Error" wide><span className="error-text">{frame.error}</span></Field>}
          <Field label="Input" wide><pre className="raw-block raw-wrap">{frame.input ?? MISSING}</pre></Field>
          <Field label="Output" wide><pre className="raw-block raw-wrap">{frame.output ?? MISSING}</pre></Field>
        </FieldList>
      </details>
    </li>
  );
}

/**
 * Internal call tree. Indentation follows the backend `depth`, the call type is
 * a badge, and reverted/committed-effect frames are marked explicitly so a
 * failed child is never mistaken for a successful transfer of value.
 */
export function TraceTree({ trace }: { trace: TraceInfo | null | undefined }) {
  const frames = trace?.frames ?? [];
  if (!trace || frames.length === 0) {
    const state = trace?.state ?? (trace?.supported === false ? "unsupported" : "unknown");
    const title = {
      pending: "Trace pending",
      failed: "Trace collection failed",
      unsupported: "Tracing unavailable",
      unknown: "Trace unavailable",
      collected: "No trace frames available",
    }[state];
    return (
      <div className="state-box state-empty" data-testid="trace-state">
        <p className="state-title">{title ?? "Trace unavailable"}</p>
        <p className="state-body">{trace?.note ?? "The indexer returned no frames for this transaction."}</p>
        {state === "pending" ? <p className="state-detail">Refresh the page in a moment.</p> : null}
      </div>
    );
  }

  return (
    <>
      {trace.complete === false ? (
        <div className="state-box state-indexed">
          <p className="state-title">Incomplete trace</p>
          <p className="state-body">
            Trace coverage for this transaction is partial, so the call tree below may be
            missing frames.
          </p>
          {trace.note ? <p className="state-detail">{trace.note}</p> : null}
        </div>
      ) : null}
      <ol className="trace-tree">
        {frames.map((frame, index) => (
          <FrameRow frame={frame} index={index} key={`${frame.path ?? "frame"}-${index}`} />
        ))}
      </ol>
    </>
  );
}
