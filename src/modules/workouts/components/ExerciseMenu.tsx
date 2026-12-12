import { useState, type ChangeEvent, type KeyboardEvent, type ReactNode } from "react";
import { useQueries } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, ArrowLeftRight, MoreHorizontal, Plus, SlidersHorizontal, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { commands } from "@/lib/bindings";
import { useProgramVersions } from "../api";
import { hasLoggedSets, minSetsKeepingLogged, pastNamesFor, planScheme, swapSuggestions } from "../quickEdit";
import type { ExerciseView } from "../types";
import { Chip } from "./primitives";
import type { QuickEdit } from "./useQuickEdit";

export type Panel = "scheme" | "swap" | "add" | "remove" | null;

/** How many recent program versions to read for an exercise's past names. */
const PAST_VERSIONS = 12;

export function ExerciseMenu({ ex, q, index, count, onOpen }: {
  ex: ExerciseView;
  q: QuickEdit;
  index: number;
  count: number;
  onOpen: (p: Panel) => void;
}) {
  const logged = hasLoggedSets(ex.entries);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon-xs" aria-label={`Change ${ex.displayName}`} disabled={q.busy}>
          <MoreHorizontal />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-60" onCloseAutoFocus={(e) => e.preventDefault()}>
        <DropdownMenuItem onSelect={() => onOpen("swap")}>
          <ArrowLeftRight /> Swap exercise…
        </DropdownMenuItem>
        {q.isToday ? (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuLabel className="text-[11px] font-normal text-muted-foreground">Routine, from today on</DropdownMenuLabel>
            <DropdownMenuItem onSelect={() => onOpen("scheme")}>
              <SlidersHorizontal /> Sets, rep range & note…
            </DropdownMenuItem>
            <DropdownMenuItem disabled={index <= 0} onSelect={() => void q.move(-1)}>
              <ArrowUp /> Move up
            </DropdownMenuItem>
            <DropdownMenuItem disabled={index >= count - 1} onSelect={() => void q.move(1)}>
              <ArrowDown /> Move down
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => onOpen("add")}>
              <Plus /> Add exercise after…
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" disabled={logged} onSelect={() => onOpen("remove")}>
              <Trash2 /> {logged ? "Remove (sets logged today)" : "Remove from routine…"}
            </DropdownMenuItem>
          </>
        ) : (
          <DropdownMenuLabel className="text-[11px] font-normal text-muted-foreground">
            Change the routine from today's workout.
          </DropdownMenuLabel>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function PanelBox({ title, children, onClose }: { title: string; children: ReactNode; onClose: () => void }) {
  return (
    <div
      className="mb-2 rounded-md border bg-muted/30 p-2.5"
      onKeyDown={(e) => e.key === "Escape" && onClose()}
    >
      <p className="mb-2 text-[12px] text-muted-foreground">{title}</p>
      {children}
    </div>
  );
}

const num = "h-7 w-14 text-center font-mono text-[12.5px] tabular";

function SchemePanel({ ex, q, onClose }: { ex: ExerciseView; q: QuickEdit; onClose: () => void }) {
  const [form, setForm] = useState({
    sets: String(ex.sets),
    repLow: String(ex.repLow),
    repHigh: String(ex.repHigh),
    note: ex.note ?? "",
  });
  const minSets = minSetsKeepingLogged(ex.entries);
  const plan = planScheme({ sets: ex.sets, repLow: ex.repLow, repHigh: ex.repHigh, note: ex.note ?? "" }, form, minSets);
  const changed = plan.ok && Object.keys(plan.patch).length > 0;
  const save = async () => {
    if (!plan.ok || !changed) return;
    if (await q.scheme(plan.patch, plan.undo)) onClose();
  };
  const field = (k: keyof typeof form) => ({
    value: form[k],
    onChange: (e: ChangeEvent<HTMLInputElement>) => setForm((f) => ({ ...f, [k]: e.target.value })),
    onKeyDown: (e: KeyboardEvent) => e.key === "Enter" && void save(),
  });
  return (
    <PanelBox title="Changes the routine from today on, today's card included. Earlier days keep their numbers." onClose={onClose}>
      <div className="flex flex-wrap items-center gap-1.5 text-[12.5px]">
        <Input autoFocus inputMode="numeric" aria-label="Sets" className={num} {...field("sets")} />
        <span className="text-muted-foreground">sets ×</span>
        <Input inputMode="numeric" aria-label="Low end of rep range" className={num} {...field("repLow")} />
        <span className="text-muted-foreground">–</span>
        <Input inputMode="numeric" aria-label="High end of rep range" className={num} {...field("repHigh")} />
        <span className="text-muted-foreground">reps</span>
      </div>
      <Input
        placeholder="Routine note, shown every time (form cue, setup)…"
        aria-label="Routine note"
        className="mt-1.5 h-7 text-[12.5px]"
        {...field("note")}
      />
      {!plan.ok && <p className="mt-1.5 text-[12px] text-needs">{plan.error}</p>}
      <div className="mt-2 flex gap-1.5">
        <Button size="sm" disabled={!changed || q.busy} onClick={() => void save()}>Save to routine</Button>
        <Button size="sm" variant="ghost" onClick={onClose}>Cancel</Button>
      </div>
    </PanelBox>
  );
}

/** Names this exercise had in the most recent program versions. */
function usePastNames(dayId: string, exKey: string): string[] {
  const versions = useProgramVersions();
  const froms = (versions.data ?? []).slice(-PAST_VERSIONS).map((v) => v.from);
  const programs = useQueries({
    queries: froms.map((from) => ({
      queryKey: ["workouts", "program", from],
      queryFn: () => commands.workoutsProgramGet(from),
    })),
  });
  return pastNamesFor(programs.map((p) => p.data), dayId, exKey);
}

function SwapPanel({ dayId, ex, q, onClose }: { dayId: string; ex: ExerciseView; q: QuickEdit; onClose: () => void }) {
  const [name, setName] = useState(ex.swap);
  const pastNames = usePastNames(dayId, ex.key);
  const suggestions = swapSuggestions({
    shown: ex.displayName,
    variants: ex.variants,
    pastNames: [ex.name, ...pastNames],
    extra: [ex.patternStatus?.active, ex.patternStatus?.next],
  });
  const n = name.trim();
  const done = (ok: boolean) => ok && onClose();
  return (
    <PanelBox
      title={
        q.isToday
          ? "Today only keeps the routine as it is. From today on renames it in the routine; earlier days keep the old name."
          : "Swaps only this day's exercise. The routine is changed from today's workout."
      }
      onClose={onClose}
    >
      <Input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && n && void q.swapToday(n).then(done)}
        placeholder={`Did something else instead of ${ex.name}…`}
        className="h-7 max-w-[320px] text-[12.5px]"
      />
      {suggestions.length > 0 && (
        <div className="mt-1.5 flex flex-wrap gap-1">
          {suggestions.map((s) => (
            <Chip key={s} on={s === n} onClick={() => setName(s)}>{s}</Chip>
          ))}
        </div>
      )}
      <div className="mt-2 flex flex-wrap gap-1.5">
        <Button size="sm" disabled={!n || q.busy} onClick={() => void q.swapToday(n).then(done)}>
          {q.isToday ? "Today only" : "This day"}
        </Button>
        {q.isToday && (
          <Button size="sm" variant="outline" disabled={!n || q.busy} onClick={() => void q.swapFromToday(n).then(done)}>
            From today on
          </Button>
        )}
        {ex.swap && (
          <Button size="sm" variant="ghost" disabled={q.busy} onClick={() => void q.resetSwap().then(done)}>Reset</Button>
        )}
        <Button size="sm" variant="ghost" onClick={onClose}>Cancel</Button>
      </div>
    </PanelBox>
  );
}

function AddPanel({ ex, q, onClose }: { ex: ExerciseView; q: QuickEdit; onClose: () => void }) {
  const [form, setForm] = useState({ name: "", sets: "3", repLow: "8", repHigh: "12" });
  const plan = planScheme({ sets: 0, repLow: 0, repHigh: 0, note: "" }, { ...form, note: "" }, 1);
  const name = form.name.trim();
  const ok = plan.ok && name.length > 0 && name.length <= 120;
  const save = async () => {
    if (!ok) return;
    const added = await q.addAfter({ name, sets: Number(form.sets), repLow: Number(form.repLow), repHigh: Number(form.repHigh) });
    if (added) onClose();
  };
  const field = (k: keyof typeof form) => ({
    value: form[k],
    onChange: (e: ChangeEvent<HTMLInputElement>) => setForm((f) => ({ ...f, [k]: e.target.value })),
    onKeyDown: (e: KeyboardEvent) => e.key === "Enter" && void save(),
  });
  return (
    <PanelBox title={`Adds an exercise after ${ex.displayName} in the routine from today on, today's card included.`} onClose={onClose}>
      <div className="flex flex-wrap items-center gap-1.5 text-[12.5px]">
        <Input autoFocus placeholder="Exercise name" aria-label="Exercise name" className="h-7 max-w-[220px] text-[12.5px]" {...field("name")} />
        <Input inputMode="numeric" aria-label="Sets" className={num} {...field("sets")} />
        <span className="text-muted-foreground">×</span>
        <Input inputMode="numeric" aria-label="Low end of rep range" className={num} {...field("repLow")} />
        <span className="text-muted-foreground">–</span>
        <Input inputMode="numeric" aria-label="High end of rep range" className={num} {...field("repHigh")} />
      </div>
      {!plan.ok && <p className="mt-1.5 text-[12px] text-needs">{plan.error}</p>}
      <div className="mt-2 flex gap-1.5">
        <Button size="sm" disabled={!ok || q.busy} onClick={() => void save()}>Add to routine</Button>
        <Button size="sm" variant="ghost" onClick={onClose}>Cancel</Button>
      </div>
    </PanelBox>
  );
}

function RemovePanel({ ex, q, onClose }: { ex: ExerciseView; q: QuickEdit; onClose: () => void }) {
  return (
    <PanelBox
      title={`Remove ${ex.name} from the routine from today on? It leaves today's workout too; earlier days and their history stay.`}
      onClose={onClose}
    >
      <div className="flex gap-1.5">
        <Button size="sm" variant="destructive" autoFocus disabled={q.busy} onClick={() => void q.remove().then((ok) => ok && onClose())}>
          Remove
        </Button>
        <Button size="sm" variant="ghost" onClick={onClose}>Keep it</Button>
      </div>
    </PanelBox>
  );
}

export function ExercisePanel({ panel, dayId, ex, q, onClose }: {
  panel: Panel;
  dayId: string;
  ex: ExerciseView;
  q: QuickEdit;
  onClose: () => void;
}) {
  switch (panel) {
    case "scheme":
      return <SchemePanel ex={ex} q={q} onClose={onClose} />;
    case "swap":
      return <SwapPanel dayId={dayId} ex={ex} q={q} onClose={onClose} />;
    case "add":
      return <AddPanel ex={ex} q={q} onClose={onClose} />;
    case "remove":
      return <RemovePanel ex={ex} q={q} onClose={onClose} />;
    default:
      return null;
  }
}
