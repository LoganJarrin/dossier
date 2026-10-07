import { useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { coalescingQueue } from "@/lib/coalescingQueue";
import { errorMessage } from "@/lib/ipc";
import { RotateCcw, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { api, useTrainingSettings } from "../api";
import { parseNum } from "../format";
import { setWriteTouches } from "../setWriteKeys";
import { useTraining } from "../store";
import type { ExerciseView, SetView } from "../types";

/** Focus the next set input on the page (Enter behaves like Tab, but commits). */
function focusNext(from: HTMLInputElement) {
  const all = Array.from(document.querySelectorAll<HTMLInputElement>("input[data-set-cell]"));
  const i = all.indexOf(from);
  const next = all[i + 1];
  if (next) {
    next.focus();
    next.select();
  } else {
    from.blur();
  }
}

type LogSetArgs = Parameters<typeof api.logSet>[0];
/** One write at a time per set, in order; writes queued meanwhile merge. */
const writeSet = coalescingQueue((_key: string, a: LogSetArgs) => api.logSet(a));

const isComplete = (ex: ExerciseView, w: number | null, r: number | null) =>
  r !== null && (ex.mode !== "weighted" || w !== null);

interface Props {
  date: string;
  ex: ExerciseView;
  /** show last session's numbers as placeholders */
  autofill: boolean;
}

export function SetGrid({ date, ex, autofill }: Props) {
  const startRest = useTraining((s) => s.startRest);
  const settings = useTrainingSettings();
  const qc = useQueryClient();
  const pending = useRef(false);
  // What was typed into each set but may not be in the refreshed day yet, so
  // the second field of a set builds on the first instead of on stale props.
  const drafts = useRef(new Map<number, { weight: number | null; reps: number | null }>());
  const repsOnly = ex.mode === "bw";

  const current = (cell: SetView) => drafts.current.get(cell.idx) ?? { weight: cell.weight, reps: cell.reps };

  const write = (cell: SetView, weight: number | null, reps: number | null, skipped = false) => {
    const before = current(cell);
    if (!skipped && weight === before.weight && reps === before.reps && !cell.skipped) return;
    const wasComplete = cell.complete || isComplete(ex, before.weight, before.reps);
    const draft = { weight, reps };
    if (skipped) drafts.current.delete(cell.idx);
    else drafts.current.set(cell.idx, draft);
    writeSet(`${date}:${ex.key}:${cell.idx}`, { date, exerciseKey: ex.key, index: cell.idx, weight, reps, skipped })
      .then(async () => {
        if (!skipped && !wasComplete && isComplete(ex, weight, reps)) {
          startRest(ex.displayName, settings.data?.restSeconds ?? 120);
        }
        void qc.invalidateQueries({ queryKey: ["home", "brief"] });
        await qc.invalidateQueries({ predicate: (q) => setWriteTouches(q.queryKey) });
      })
      .catch((e: unknown) => toast.error(errorMessage(e)))
      .finally(() => {
        if (drafts.current.get(cell.idx) === draft) drafts.current.delete(cell.idx);
      });
  };

  const commit = (cell: SetView, field: "weight" | "reps", el: HTMLInputElement) => {
    const parsed = parseNum(el.value);
    if (parsed === undefined || (field === "reps" && parsed !== null && !Number.isInteger(parsed))) {
      toast.error(field === "reps" ? "Reps are a whole number." : "Weight is a number in kg.");
      el.value = String(cell[field] ?? "");
      return;
    }
    const base = current(cell);
    const weight = field === "weight" ? parsed : base.weight;
    const reps = field === "reps" ? parsed : base.reps;
    write(cell, weight, reps);
  };

  const onKey = (cell: SetView, field: "weight" | "reps") => (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter") {
      e.preventDefault();
      pending.current = true;
      commit(cell, field, e.currentTarget);
      focusNext(e.currentTarget);
      pending.current = false;
    } else if (e.key === "Escape") {
      e.currentTarget.value = String(cell[field] ?? "");
      e.currentTarget.blur();
    }
  };

  const input = (cell: SetView, field: "weight" | "reps") => {
    const ph = autofill ? cell.placeholder : null;
    const fallback = field === "reps" ? "reps" : ex.mode === "bw_plus" ? "+kg" : "kg";
    const placeholder = ph?.[field] != null ? String(ph[field]) : fallback;
    return (
      <input
        key={`${field}-${cell[field] ?? ""}`}
        data-set-cell
        defaultValue={cell[field] ?? ""}
        placeholder={placeholder}
        inputMode={field === "reps" ? "numeric" : "decimal"}
        aria-label={`Set ${cell.idx + 1} ${field}`}
        onBlur={(e) => !pending.current && commit(cell, field, e.currentTarget)}
        onKeyDown={onKey(cell, field)}
        onFocus={(e) => e.currentTarget.select()}
        className="w-11 bg-transparent text-center font-mono text-[13px] tabular outline-none placeholder:text-faint"
      />
    );
  };

  return (
    <div className="flex flex-wrap gap-1.5">
      {ex.entries.map((cell) =>
        cell.skipped ? (
          <button
            key={cell.idx}
            type="button"
            onClick={() => write(cell, null, null, false)}
            className="flex h-8 items-center gap-1.5 rounded-md border border-dashed px-2 text-[11.5px] text-muted-foreground hover:text-foreground"
            title="Restore this set"
          >
            <span className="font-mono text-faint">{cell.idx + 1}</span> skipped <RotateCcw className="size-3" />
          </button>
        ) : (
          <div
            key={cell.idx}
            className={cn(
              "flex h-8 items-center gap-0.5 rounded-md border bg-card px-1.5 focus-within:border-ring",
              cell.complete && "border-done/50 bg-done/5",
            )}
          >
            <span className="w-3 font-mono text-[10.5px] text-faint">{cell.idx + 1}</span>
            {!repsOnly && (
              <>
                {input(cell, "weight")}
                <span className="text-[11px] text-faint">×</span>
              </>
            )}
            {input(cell, "reps")}
            <button
              type="button"
              tabIndex={-1}
              onClick={() => write(cell, null, null, true)}
              className="ml-0.5 text-faint hover:text-failed"
              title="Skip this set"
            >
              <X className="size-3" />
            </button>
          </div>
        ),
      )}
    </div>
  );
}
