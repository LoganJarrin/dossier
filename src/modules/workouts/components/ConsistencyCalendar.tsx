import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { api, useConsistency, useDay, useWorkoutsMutation } from "../api";
import { addDays, describeSet, longDate, prettyDate, thousands, weekStart } from "../format";
import type { DayCell, DayState } from "../types";
import { Chip, Section } from "./primitives";

export const CELL: Record<DayState, string> = {
  trained: "bg-done",
  missed: "bg-failed/70",
  rest: "bg-muted",
  vacation: "bg-running/50",
  future: "border border-dashed border-border bg-transparent",
  before: "bg-transparent",
};

const cellTitle = (c: DayCell) =>
  `${prettyDate(c.date)} · ${c.state === "before" ? "before training started" : c.state}`;

/** Compact Monday-first week columns (Home widget). Cells must start on a Monday. */
export function MiniGrid({ cells }: { cells: DayCell[] }) {
  return (
    <div className="grid grid-flow-col grid-rows-7 justify-start gap-[2px]">
      {cells.map((c) => (
        <span key={c.date} title={cellTitle(c)} className={cn("size-2.5 rounded-[2px]", CELL[c.state])} />
      ))}
    </div>
  );
}

function DayCard({ date, onClose }: { date: string; onClose: () => void }) {
  const { data: day } = useDay(date);
  const flags = useWorkoutsMutation(api.setDayFlags);
  if (!day) return null;
  return (
    <div className="mt-3 rounded-md border bg-card p-3 text-[12.5px]">
      <div className="mb-2 flex items-center gap-2">
        <span className="font-medium">{day.pretty}</span>
        <span className="text-muted-foreground">{day.rest ? "rest day" : day.title}</span>
        <Chip className="ml-auto" on={day.vacation} onClick={() => flags.mutate({ date, vacation: !day.vacation })}>
          {day.vacation ? "on vacation" : "vacation"}
        </Chip>
        <Chip onClick={onClose}>close</Chip>
      </div>
      {day.vacation ? (
        <p className="text-muted-foreground">On vacation — excused, not counted as missed.</p>
      ) : (
        <>
          <div className="mb-1.5 flex flex-wrap gap-x-4 font-mono tabular text-muted-foreground">
            {!day.rest && <span>vol <b className="text-foreground">{thousands(day.volume)} kg</b></span>}
            {!day.rest && <span>sets <b className="text-foreground">{day.progress.done}/{day.progress.total}</b></span>}
            <span>protein <b className="text-foreground">{Math.round(day.totals.protein)}g</b></span>
            {day.bodyweight.kg != null && <span>weight <b className="text-foreground">{day.bodyweight.kg}kg</b></span>}
          </div>
          {day.exercises.filter((e) => e.done > 0).map((e) => {
            const top = e.history.find((h) => h.date === date);
            return (
              <div key={e.key} className="flex justify-between py-0.5">
                <span>{e.displayName}</span>
                <span className="font-mono tabular text-muted-foreground">
                  {top ? describeSet(e.mode, top.weight, top.reps) : `${e.done}/${e.sets}`}
                </span>
              </div>
            );
          })}
          {!day.rest && day.progress.done === 0 && <p className="text-muted-foreground">No sets logged.</p>}
        </>
      )}
    </div>
  );
}

function VacationRange() {
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const run = useWorkoutsMutation(api.setVacationRange);
  const ok = from !== "" && to !== "";
  return (
    <div className="mt-3 flex flex-wrap items-center gap-1.5 text-[12px] text-muted-foreground">
      Vacation range
      <Input type="date" value={from} onChange={(e) => setFrom(e.target.value)} className="h-7 w-36 text-[12px]" aria-label="From" />
      <Input type="date" value={to} onChange={(e) => setTo(e.target.value)} className="h-7 w-36 text-[12px]" aria-label="To" />
      <Button size="sm" disabled={!ok} onClick={() => run.mutate({ from, to, value: true })}>Mark</Button>
      <Button size="sm" variant="outline" disabled={!ok} onClick={() => run.mutate({ from, to, value: false })}>Clear</Button>
    </div>
  );
}

const RANGES = [13, 26, 52] as const;
type Range = (typeof RANGES)[number];

/**
 * Rolling GitHub-style grid: Monday-first week columns ending with this week.
 * Counts cover the visible window; days before "training since" stay blank.
 */
export function ConsistencyCalendar({ since }: { since?: string }) {
  const [weeks, setWeeks] = useState<Range>(26);
  const t = today();
  const monday = weekStart(t);
  const from = addDays(monday, -7 * (weeks - 1));
  const { data: cells } = useConsistency(from, addDays(monday, 6));
  const [sel, setSel] = useState<string | null>(null);
  const count = (s: DayState) => cells?.filter((c) => c.state === s).length ?? 0;
  const vac = count("vacation");
  return (
    <Section
      title="Consistency"
      aside={cells ? `${count("trained")} trained · ${count("missed")} missed${vac ? ` · ${vac} vacation` : ""}` : undefined}
    >
      <div className="mb-2 flex flex-wrap items-center gap-1">
        {RANGES.map((w) => (
          <Chip key={w} on={weeks === w} onClick={() => setWeeks(w)}>{w} weeks</Chip>
        ))}
        {since && <span className="ml-auto text-[11.5px] text-muted-foreground">Training since {longDate(since)}</span>}
      </div>
      {cells && (
        <div className="overflow-x-auto pb-1">
          <div className="grid grid-flow-col grid-rows-7 justify-start gap-[3px]">
            {cells.map((c) =>
              c.state === "before" ? (
                <span key={c.date} title={cellTitle(c)} className="size-3.5" />
              ) : (
                <button
                  key={c.date}
                  type="button"
                  title={cellTitle(c)}
                  onClick={() => setSel((s) => (s === c.date ? null : c.date))}
                  className={cn("size-3.5 rounded-[3px]", CELL[c.state], sel === c.date && "ring-2 ring-ring ring-offset-1 ring-offset-background")}
                />
              ),
            )}
          </div>
        </div>
      )}
      <div className="mt-2 flex flex-wrap gap-3 text-[11px] text-muted-foreground">
        {(["trained", "missed", "rest", "vacation", "future"] as DayState[]).map((s) => (
          <span key={s} className="inline-flex items-center gap-1"><span className={cn("size-2.5 rounded-[2px]", CELL[s])} />{s}</span>
        ))}
      </div>
      {sel && <DayCard date={sel} onClose={() => setSel(null)} />}
      <VacationRange />
    </Section>
  );
}
