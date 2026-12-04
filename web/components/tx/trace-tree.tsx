import { AddressLink } from "@/components/address-link";

import { Badge, type BadgeTone } from "@/components/badge";
import { MISSING, formatNative } from "@/lib/format";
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

  return (
    <li className="trace-row" style={{ paddingLeft: `${(depth - 1) * 1.1}rem` }}>
      <div className="trace-line">
        <Badge tone={frameTone(frame)}>{frame.call_type ?? `call ${index}`}</Badge>
        <span className="mono trace-path" title={frame.path ?? undefined}>
          {frame.path ?? MISSING}
        </span>
        <span className="trace-addresses">
          {frame.from ? <AddressLink address={frame.from} /> : <span className="muted">{MISSING}</span>}
          <span className="arrow" aria-hidden="true">
            →
          </span>
          {frame.to ? <AddressLink address={frame.to} /> : <span className="muted">{MISSING}</span>}
        </span>
        <span className="mono trace-value">value {formatNative(frame.value)}</span>
        <span className="trace-badges">
          {failed ? (
            <Badge tone="bad" title={frame.error ?? "The frame did not complete"}>
              {frame.error ? `reverted: ${frame.error}` : "reverted"}
            </Badge>
          ) : null}
          {frame.frame_success === true ? <Badge tone="ok">success</Badge> : null}
          {frame.committed_effect === true ? <Badge tone="accent">committed effect</Badge> : null}
          {frame.precompile === true ? <Badge tone="muted">precompile</Badge> : null}
          {frame.top_level === true ? <Badge tone="neutral">top level</Badge> : null}
        </span>
      </div>
      <div className="trace-meta">
        {frame.created_address ? (
          <span>
            created <AddressLink address={frame.created_address} />
          </span>
        ) : null}
        <span className="mono">
          gas {frame.gas ?? MISSING} · used {frame.gas_used ?? MISSING}
        </span>
        {frame.input && frame.input !== "0x" ? (
          <span className="mono muted" title={frame.input}>
            input {truncateMiddle(frame.input, 18, 8)}
          </span>
        ) : null}
      </div>
    </li>
  );
}

/**
 * Internal call tree. Indentation follows the backend `depth`, the call type is
 * a badge, and reverted/committed-effect frames are marked explicitly so a
 * failed child is never mistaken for a successful transfer of value.
 */
export function TraceTree({ trace }: { trace: TraceInfo | null | undefined }) {
  if (!trace || (!trace.frames && !trace.supported)) {
    return (
      <p className="panel-note">
        The backend returned no trace for this transaction. Internal calls may not be
        indexed for it.
      </p>
    );
  }

  if (trace.supported === false) {
    return (
      <div className="state-box state-empty">
        <p className="state-title">Internal calls unavailable</p>
        <p className="state-body">
          The node does not support transaction tracing, so internal calls cannot be
          indexed. This is a node limitation, not missing frontend data.
        </p>
        {trace.note ? <p className="state-detail">{trace.note}</p> : null}
      </div>
    );
  }

  const frames = trace.frames ?? [];

  if (frames.length === 0) {
    return <p className="panel-note">The trace has no frames: this call did not enter another contract.</p>;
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
