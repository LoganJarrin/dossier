import { Check, Circle, Dumbbell, Soup } from "lucide-react";
import { Link } from "react-router";
import { cn } from "@/lib/utils";
import { api, useBodySummary, useDay, useWorkoutsMutation } from "../api";
import { Chip, Hint, Meter, Section, StatRow } from "../components/primitives";
import { longDate, signed } from "../format";
import { useTraining } from "../store";
import type { HabitView } from "../types";
import { DayNote } from "./LogTab";
import { Pending } from "@/components/dossier/kit";

export function HabitRow({ date, h }: { date: string; h: HabitView }) {
  const set = useWorkoutsMutation(api.setHabit);
  const done = h.status === "done";
  const skipped = h.status === "skipped";
  return (
    <div className={cn("flex items-center gap-2.5 border-b border-hairline py-2 last:border-b-0", !h.applies && "opacity-60")}>
      <button
        type="button"
        aria-label={`Mark ${h.name} done`}
        onClick={() => set.mutate({ date, habitId: h.id, status: done ? null : "done" })}
        className={cn(
          "flex size-4 items-center justify-center rounded border",
          done && "border-done bg-done text-background",
        )}
      >
        {done && <Check className="size-3" />}
      </button>
      <div className="min-w-0 flex-1">
        <p className="text-[13px]">{h.name}</p>
        {h.detail && <p className="truncate text-[11.5px] text-muted-foreground">{h.detail}</p>}
      </div>
      <span className="font-mono text-[11px] text-muted-foreground tabular">{h.streak}d streak</span>
      <Chip on={skipped} onClick={() => set.mutate({ date, habitId: h.id, status: skipped ? null : "skipped" })}>
        {skipped ? "skipped" : "skip"}
      </Chip>
    </div>
  );
}

export function TodayTab() {
  const date = useTraining((s) => s.date);
  const { data: day, error: dayError } = useDay(date);
  const body = useBodySummary();
  const flags = useWorkoutsMutation(api.setDayFlags);
  if (!day) return <Pending className="px-1 py-6" error={dayError} />;

  const p = day.progress;
  const protPct = (day.totals.protein / Math.max(1, day.targets.protein)) * 100;
  const rate = body.data?.ratePerWeek;

  return (
    <div className="grid gap-8 md:grid-cols-[1fr_280px]">
      <div>
        <div className="mb-4 flex items-center gap-3">
          <span className="text-[12.5px] text-muted-foreground">Training since {longDate(day.training.since)}</span>
          <Chip className="ml-auto" on={day.vacation} onClick={() => flags.mutate({ date, vacation: !day.vacation })}>
            {day.vacation ? "on vacation" : "vacation"}
          </Chip>
        </div>
        {day.vacation && (
          <Hint className="mb-3">On vacation — this day is excused and won't count as a missed session.</Hint>
        )}

        <Link to="/training/log" className="block rounded-md py-2 hover:bg-muted/40">
          <div className="mb-1.5 flex items-center gap-2 text-[13px]">
            <Dumbbell className="size-3.5 text-muted-foreground" />
            <span className="font-medium">{day.title}</span>
            <span className="ml-auto font-mono text-[12px] tabular text-muted-foreground">
              {day.rest ? "recover" : `${p.done}/${p.total} sets`}
            </span>
          </div>
          {!day.rest && <Meter value={p.total ? (p.done / p.total) * 100 : 0} />}
        </Link>

        <Link to="/training/diet" className="mt-2 block rounded-md py-2 hover:bg-muted/40">
          <div className="mb-1.5 flex items-center gap-2 text-[13px]">
            <Soup className="size-3.5 text-muted-foreground" />
            <span className="font-medium">Protein</span>
            <span className="ml-auto font-mono text-[12px] tabular">
              <span className="text-done">{Math.round(day.totals.protein)}g</span>
              <span className="text-muted-foreground"> / {day.targets.protein} · {Math.round(day.totals.calories)} cal</span>
            </span>
          </div>
          <Meter value={protPct} />
        </Link>

        <Section title="Habits" className="mt-6">
          {day.habits.map((h) => (
            <HabitRow key={h.id} date={date} h={h} />
          ))}
        </Section>

        <Hint>
          Log weight × reps every set. Double progression means hitting the top of the range across all working sets
          before adding weight. Keep one to three reps in reserve and take the last isolation set to failure.
        </Hint>
        <DayNote date={date} notes={day.notes} label="Day note" />
      </div>

      <aside>
        <Section title="Checklist">
          {day.checklist.map((c) => (
            <div key={c.label} className="flex items-center gap-2 py-1 text-[12.5px]">
              {c.done ? <Check className="size-3.5 text-done" /> : <Circle className="size-3.5 text-faint" />}
              <span className={cn(c.done && "text-muted-foreground")}>{c.label}</span>
            </div>
          ))}
        </Section>
        <Section title="Body">
          <StatRow k="bodyweight" v={day.bodyweight.kg != null ? `${day.bodyweight.kg}kg` : "—"} />
          <StatRow k="rate / week" v={rate != null ? `${signed(rate)}kg` : "—"} sub={`target +${day.training.targetWeeklyGain}`} />
          <StatRow k="volume" v={`${day.volume.toLocaleString("en-US")} kg`} />
        </Section>
      </aside>
    </div>
  );
}
