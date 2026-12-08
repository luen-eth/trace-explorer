import type { BeaconObservation } from "@/lib/beacon";
import { Field, FieldList } from "./stat-card";

export function BeaconPanel({ observation }: { observation?: BeaconObservation }) {
  return (
    <section className="panel" aria-label="Beacon consensus" data-testid="beacon-consensus">
      <header className="panel-head"><h2 className="panel-title">Beacon consensus</h2></header>
      {observation?.state === "observed" ? (
        <>
          <FieldList>
            <Field label="Slot">{observation.slot}</Field>
            <Field label="Epoch">{observation.epoch}</Field>
            <Field label="Proposer index">{observation.proposer}</Field>
            <Field label="Finality">
              {observation.finalized === true ? "Finalized" : observation.finalized === false ? "Not finalized" : "Not reported"}
            </Field>
            <Field label="Beacon root" wide><span className="mono break">{observation.root}</span></Field>
          </FieldList>
          <p className="panel-note">Matched to this execution block by number, hash and timestamp. Observed {observation.observedAt}.</p>
        </>
      ) : <p className="panel-note">{observation?.reason ?? "Beacon consensus data is not available."}</p>}
    </section>
  );
}
