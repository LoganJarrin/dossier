import { useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { commands } from "@/lib/bindings";
import { errorMessage, today } from "@/lib/ipc";
import { api } from "../api";
import { describeScheme, fullPatch, reinsertPlan, requireAddedKey, type SchemePatch } from "../quickEdit";
import type { Exercise, ExercisePatch, ExerciseView, ProgramView } from "../types";

const K = "workouts";

type Step = () => Promise<unknown>;

const programToday = (): Promise<ProgramView> => commands.workoutsProgramGet(today());

/** Adds a filled-in exercise after `afterKey` (null = at the end) in one write and returns its key. */
async function addFilled(dayId: string, afterKey: string | null, patch: ExercisePatch): Promise<string> {
  return requireAddedKey(await api.programEdit({ op: "add", dayId, afterKey, patch }));
}

/**
 * Routine changes from a workout card. Each runs its steps, refreshes Training
 * and shows a toast whose Undo runs the reverse steps. Plain async functions,
 * so a card that unmounts mid-change (remove) still gets its toast.
 */
export function useQuickEdit(date: string, dayId: string, ex: ExerciseView) {
  const qc = useQueryClient();
  const m = useMutation({ mutationKey: [K], mutationFn: (s: Step) => s() });
  const isToday = date === today();

  const run = async (step: Step, message: string, undo?: Step): Promise<boolean> => {
    try {
      await m.mutateAsync(step);
      toast(message, undo ? { action: { label: "Undo", onClick: () => void run(undo, "Undone.") } } : undefined);
      return true;
    } catch (e) {
      toast.error(errorMessage(e));
      return false;
    } finally {
      await qc.invalidateQueries({ queryKey: [K] });
    }
  };

  const edit = (exKey: string, patch: ExercisePatch) => api.programEdit({ op: "edit", dayId, exKey, patch });
  const name = ex.displayName;
  const prevDaySwap = ex.swapKind === "day" ? ex.swap : "";
  const swapDay = (n: string) => api.swap({ date, dayId, exerciseKey: ex.key, scope: "day", name: n });

  return {
    isToday,
    busy: m.isPending,

    /** The routine from today on: today's card changes too; past days keep theirs. */
    scheme: (patch: SchemePatch, undo: SchemePatch) => {
      const next = { sets: ex.sets, repLow: ex.repLow, repHigh: ex.repHigh, ...patch };
      const numbers = patch.sets !== undefined || patch.repLow !== undefined || patch.repHigh !== undefined;
      const message = numbers ? `${name} is ${describeScheme(next)} from today on.` : `Updated the routine note for ${name}.`;
      return run(() => edit(ex.key, patch), message, () => edit(ex.key, undo));
    },

    /** Only this date's card; the routine keeps its exercise. */
    swapToday: (n: string) =>
      run(
        () => swapDay(n),
        `Doing ${n} instead of ${ex.name} ${isToday ? "today only" : "on this day only"}.`,
        () => swapDay(prevDaySwap),
      ),

    /** Renames the exercise in the routine from today on and drops the swaps that stood in for it. */
    swapFromToday: (n: string) =>
      run(
        () => api.swap({ date, dayId, exerciseKey: ex.key, scope: "future", name: n }),
        ex.swapKind === "ongoing"
          ? `${ex.name} is ${n} from today on. Undo won't bring back the old ongoing swap.`
          : `${ex.name} is ${n} from today on.`,
        async () => {
          await edit(ex.key, { name: ex.name });
          if (prevDaySwap) await swapDay(prevDaySwap);
        },
      ),

    resetSwap: () =>
      run(
        () => api.swap({ date, dayId, exerciseKey: ex.key, scope: "reset", name: "" }),
        `Back to ${ex.name}.`,
        prevDaySwap ? () => swapDay(prevDaySwap) : undefined,
      ),

    move: (dir: -1 | 1) => {
      const mv = (d: number) => () => api.programEdit({ op: "move", dayId, exKey: ex.key, dir: d });
      return run(mv(dir), `Moved ${name} ${dir < 0 ? "up" : "down"} in the routine from today on.`, mv(-dir));
    },

    /**
     * Removes it from the routine from today on. Undo adds an exercise with the
     * same settings back in the same slot, under a new key (the editor has no
     * op that restores a key), so its rotation pattern tag is not restored.
     * Add only goes after an exercise, so a removed first one takes a move up.
     */
    remove: async () => {
      let removed: Exercise | undefined;
      let keys: string[] = [];
      return run(
        async () => {
          const day = (await programToday()).days.find((d) => d.id === dayId);
          removed = day?.exercises.find((e) => e.id === ex.key);
          keys = day?.exercises.map((e) => e.id) ?? [];
          await api.programEdit({ op: "remove", dayId, exKey: ex.key });
        },
        `Removed ${ex.name} from the routine from today on.`,
        async () => {
          if (!removed) throw new Error("Nothing to put back.");
          const plan = reinsertPlan(keys, ex.key);
          const key = await addFilled(dayId, plan.afterKey, fullPatch(removed));
          if (plan.moveUp) await api.programEdit({ op: "move", dayId, exKey: key, dir: -1 });
        },
      );
    },

    /** Adds a new exercise right after this one, in the routine from today on. */
    addAfter: async (patch: { name: string; sets: number; repLow: number; repHigh: number }) => {
      let added: string | null = null;
      return run(
        async () => {
          added = await addFilled(dayId, ex.key, patch);
        },
        `Added ${patch.name} after ${name}, from today on.`,
        async () => {
          if (added) await api.programEdit({ op: "remove", dayId, exKey: added });
        },
      );
    },
  };
}

export type QuickEdit = ReturnType<typeof useQuickEdit>;
