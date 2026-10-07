import { useState } from "react";
import { ArrowRight, Star } from "lucide-react";
import { Sparkline } from "@/components/dither-kit";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { api, useWorkoutsMutation } from "../api";
import { describeSet, prettyDate } from "../format";
import type { ExerciseView, PatternStatus, Verdict } from "../types";
import { Chip, Dot } from "./primitives";
import { SetGrid } from "./SetGrid";
import { ExerciseMenu, ExercisePanel, type Panel } from "./ExerciseMenu";
import { useQuickEdit } from "./useQuickEdit";

const verdictTone = (k: Verdict["kind"]) => (k === "advance" ? "done" : k === "reduce" ? "needs" : "muted");
const recoTone = (r: PatternStatus["reco"]) =>
  r === "add" ? "done" : r === "rotate" || r === "exhausted" ? "needs" : "muted";

function PatternStrip({ s }: { s: PatternStatus }) {
  const rotate = useWorkoutsMutation(api.rotate, `Rotated to ${s.next}.`);
  const urgent = s.reco === "rotate" || s.reco === "exhausted";
  return (
    <div className="mt-2 flex flex-wrap items-center gap-2 rounded-md bg-muted/40 px-2 py-1.5 text-[12px]">
      <Dot tone={recoTone(s.reco)} />
      <span className="text-muted-foreground">
        <span className="font-medium text-foreground">{s.label}</span> · {s.detail}
      </span>
      {!s.pinned && s.next && urgent && (
        <Chip on onClick={() => rotate.mutate(s.id)} disabled={rotate.isPending}>
          rotate <ArrowRight className="size-3" /> {s.next}
        </Chip>
      )}
    </div>
  );
}

function Strength({ ex }: { ex: ExerciseView }) {
  const [open, setOpen] = useState(false);
  const repsOnly = ex.mode === "bw";
  if (!ex.best && !ex.last) return null;
  return (
    <>
      <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[12px] text-muted-foreground">
        {ex.last && (
          <span>
            last <b className="font-mono font-medium text-foreground">{describeSet(ex.mode, ex.last.weight, ex.last.reps)}</b>
          </span>
        )}
        {ex.best && (
          <span>
            best <b className="font-mono font-medium text-foreground">{describeSet(ex.mode, ex.best.weight, ex.best.reps)}</b>
            {!repsOnly && <span className="font-mono"> · e1RM {ex.best.score}</span>}
          </span>
        )}
        {ex.history.length >= 2 && (
          <Sparkline data={ex.history.map((h) => h.score)} color="blue" className="h-5 w-24" />
        )}
        <button type="button" className="underline-offset-2 hover:underline" onClick={() => setOpen((o) => !o)}>
          {open ? "hide" : "history"}
        </button>
      </div>
      {open && (
        <div className="mt-1.5 grid grid-cols-[auto_1fr] gap-x-4 font-mono text-[11.5px] tabular">
          {[...ex.history].reverse().slice(0, 10).map((h) => (
            <div key={h.date} className="contents">
              <span className="text-muted-foreground">{prettyDate(h.date)}</span>
              <span>
                {describeSet(ex.mode, h.weight, h.reps)}
                {!repsOnly && ` · e1RM ${h.score}`}
                {h.pr && <Star className="ml-1 inline size-3 text-needs" />}
              </span>
            </div>
          ))}
        </div>
      )}
    </>
  );
}

export function ExerciseCard({ date, dayId, ex, autofill, index, count }: {
  date: string;
  dayId: string;
  ex: ExerciseView;
  autofill: boolean;
  /** position among the day's exercises, for move up/down */
  index: number;
  count: number;
}) {
  const [panel, setPanel] = useState<Panel>(null);
  const q = useQuickEdit(date, dayId, ex);
  const skip = useWorkoutsMutation(api.setSkip);
  const note = useWorkoutsMutation(api.setNote);
  const variant = useWorkoutsMutation(api.setVariant);
  const fill = useWorkoutsMutation(api.fillFromLast);
  const v = ex.verdict;

  const noteInput = (placeholder: string) => (
    <Input
      key={`note-${ex.exNote}`}
      defaultValue={ex.exNote}
      placeholder={placeholder}
      onBlur={(e) => e.target.value !== ex.exNote && note.mutate({ date, exerciseKey: ex.key, note: e.target.value })}
      className="mt-2 h-7 border-transparent bg-transparent px-0 text-[12.5px] shadow-none focus-visible:border-input focus-visible:px-2"
    />
  );

  return (
    <article className={cn("border-b py-3.5 last:border-b-0", ex.skipped && "opacity-60")}>
      <header className="mb-2 flex flex-wrap items-center gap-2">
        <h3 className={cn("text-[13.5px] font-medium", ex.skipped && "line-through")}>{ex.displayName}</h3>
        {ex.swapKind && (
          <span className="rounded border px-1 text-[10.5px] text-muted-foreground">
            {ex.swapKind === "day" ? "swapped" : "swapped · ongoing"}
          </span>
        )}
        <span className="font-mono text-[11.5px] text-muted-foreground tabular">{ex.scheme}</span>
        {ex.pr && (
          <span className="inline-flex items-center gap-1 rounded bg-needs/15 px-1.5 text-[11px] text-needs">
            <Star className="size-3" /> PR
          </span>
        )}
        {!ex.skipped && v.label && (
          <span className="inline-flex items-center gap-1 text-[11.5px]">
            <Dot tone={verdictTone(v.kind)} /> {v.label}
          </span>
        )}
        <span className="ml-auto flex gap-1">
          <Chip on={ex.skipped} onClick={() => skip.mutate({ date, exerciseKey: ex.key, skipped: !ex.skipped })}>
            {ex.skipped ? "skipped" : "skip"}
          </Chip>
          <ExerciseMenu ex={ex} q={q} index={index} count={count} onOpen={setPanel} />
        </span>
      </header>

      {panel && <ExercisePanel panel={panel} dayId={dayId} ex={ex} q={q} onClose={() => setPanel(null)} />}
      {ex.skipped ? (
        noteInput("Why skipped? (e.g. machine taken)")
      ) : (
        <>
          {ex.variants.length > 0 && !ex.swap && (
            <div className="mb-2 flex flex-wrap gap-1">
              {ex.variants.map((opt) => (
                <Chip
                  key={opt}
                  on={ex.variant === opt}
                  onClick={() => variant.mutate({ date, exerciseKey: ex.key, variant: ex.variant === opt ? "" : opt })}
                >
                  {opt}
                </Chip>
              ))}
            </div>
          )}
          <SetGrid date={date} ex={ex} autofill={autofill} />
          {ex.lastSession && (
            <Chip
              className="mt-2"
              onClick={() => fill.mutate({ date, exerciseKey: ex.key, setCount: ex.sets })}
            >
              fill from {prettyDate(ex.lastSession.date)}
            </Chip>
          )}
          {v.reason && (
            <p className="mt-2 flex items-center gap-1.5 text-[12px] text-muted-foreground">
              <Dot tone={verdictTone(v.kind)} /> {v.reason}
            </p>
          )}
          {ex.patternStatus && !ex.swap && <PatternStrip s={ex.patternStatus} />}
          {!ex.swap && <Strength ex={ex} />}
          {ex.note && !ex.swap && <p className="mt-1.5 text-[12px] italic text-muted-foreground">{ex.note}</p>}
          {noteInput("Note — form cue, how it felt…")}
        </>
      )}
    </article>
  );
}
