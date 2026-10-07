import { ArrowRight, Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { today } from "@/lib/ipc";
import { api, usePatternStatuses, useWorkoutsMutation } from "../api";
import { Dot, Hint } from "../components/primitives";
import type { PatternStatus, Reco } from "../types";
import { Pending } from "@/components/dossier/kit";

const BADGE: Record<Reco, { tone: "done" | "needs" | "muted"; label: string }> = {
  add: { tone: "done", label: "load ↑" },
  rotate: { tone: "needs", label: "rotate" },
  exhausted: { tone: "needs", label: "pool end" },
  hold: { tone: "muted", label: "hold" },
  calibrate: { tone: "muted", label: "calibrating" },
};

function PatternCard({ s }: { s: PatternStatus }) {
  const rotate = useWorkoutsMutation(api.rotate, s.next ? `Rotated to ${s.next}.` : undefined);
  const undo = useWorkoutsMutation(api.undoRotate, s.undoTo ? `Back to ${s.undoTo}.` : undefined);
  const busy = rotate.isPending || undo.isPending;
  const b = BADGE[s.reco];
  const wt =
    s.workingWeight != null && s.workingWeight > 0
      ? s.mode === "bw_plus" ? `+${s.workingWeight}kg` : `${s.workingWeight}kg`
      : "—";
  const urgent = s.reco === "rotate" || s.reco === "exhausted";
  return (
    <article className="border-b py-3.5 last:border-b-0">
      <header className="flex flex-wrap items-center gap-2">
        <h3 className="text-[13.5px] font-medium">{s.active}</h3>
        <span className="text-[12px] text-muted-foreground">{s.label}</span>
        {s.pinned && <span className="rounded border px-1 text-[10.5px] text-muted-foreground">pinned</span>}
        <span className="ml-auto inline-flex items-center gap-1.5 text-[12px]">
          <Dot tone={b.tone} /> {b.label}
        </span>
      </header>
      <div className="mt-1.5 flex flex-wrap gap-x-4 font-mono text-[12px] tabular text-muted-foreground">
        <span>working <b className="font-medium text-foreground">{wt}</b></span>
        <span>{s.weeks} wk{s.weeks === 1 ? "" : "s"} logged</span>
        {s.stallWeeks > 0 && <span>stall {s.stallWeeks}</span>}
        {s.next && !s.pinned && <span>next: {s.next}</span>}
        <span>days: {s.dayIds.join(", ")}</span>
      </div>
      <p className="mt-1.5 text-[12.5px]">{s.detail}</p>
      {((!s.pinned && s.next) || s.undoTo) && (
        <div className="mt-2 flex flex-wrap gap-2">
          {!s.pinned && s.next && (
            <Button size="sm" variant={urgent ? "default" : "outline"} disabled={busy} onClick={() => rotate.mutate(s.id)}>
              Rotate <ArrowRight /> {s.next}
            </Button>
          )}
          {s.undoTo && (
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => undo.mutate(s.id)}>
              <Undo2 /> Undo rotate, back to {s.undoTo}
            </Button>
          )}
        </div>
      )}
      {s.pinned && (
        <Hint className="mt-1">Pinned — add +{s.step}kg to the top set once all five reps are clean.</Hint>
      )}
    </article>
  );
}

export function ProgressionTab() {
  const { data, error } = usePatternStatuses(today());
  if (!data) return <Pending className="px-1 py-6" error={error} />;
  return (
    <div>
      <Hint className="mb-4 max-w-[680px]">
        Each lift runs one weight for both weekly sessions. Clear the top of the rep range on every set, on both days,
        and it earns its jump the following week. Two flat weeks with no move in weight or reps count as a stall, and
        the pattern rotates to the next exercise in its pool, starting about ten percent lighter to recalibrate. Pinned
        patterns never rotate and isolations aren't tracked.
      </Hint>
      {data.length === 0 ? (
        <Hint>No tracked patterns in the current split.</Hint>
      ) : (
        data.map((s) => <PatternCard key={s.id} s={s} />)
      )}
    </div>
  );
}
