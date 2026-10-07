import { Flame, Moon } from "lucide-react";
import { Textarea } from "@/components/ui/textarea";
import { api, useDay, useWorkoutsMutation } from "../api";
import { ExerciseCard } from "../components/ExerciseCard";
import { Hint, Meter } from "../components/primitives";
import { useTraining } from "../store";
import { Pending } from "@/components/dossier/kit";

export function DayNote({ date, notes, label = "Session note" }: { date: string; notes: string; label?: string }) {
  const save = useWorkoutsMutation(api.setDayFlags);
  return (
    <div className="mt-5">
      <label className="micro-label mb-1.5 block" htmlFor="day-note">{label}</label>
      <Textarea
        id="day-note"
        key={`${date}-${notes}`}
        defaultValue={notes}
        placeholder="How did the day feel?"
        rows={2}
        onBlur={(e) => e.target.value !== notes && save.mutate({ date, notes: e.target.value })}
        className="text-[13px]"
      />
    </div>
  );
}

export function LogTab() {
  const date = useTraining((s) => s.date);
  const { data: day, error: dayError } = useDay(date);
  if (!day) return <Pending className="px-1 py-6" error={dayError} />;

  if (day.rest) {
    return (
      <div className="py-10 text-center">
        <Moon className="mx-auto size-6 text-faint" />
        <p className="mt-3 text-[13.5px]">{day.title} — nothing scheduled.</p>
        <Hint className="mt-1">
          Protect sleep. It's the biggest growth lever and the easiest one to waste.
        </Hint>
        <DayNote date={date} notes={day.notes} label="Day note" />
      </div>
    );
  }

  const p = day.progress;
  return (
    <div>
      <div className="mb-1 flex items-baseline gap-3">
        <h2 className="text-[15px] font-medium">{day.title}</h2>
        <span className="text-[12px] text-muted-foreground">{day.tag}</span>
        <span className="ml-auto font-mono text-[12px] tabular text-muted-foreground">
          {p.done}/{p.total} sets{p.skipped ? ` · ${p.skipped} skipped` : ""} · {day.volume.toLocaleString("en-US")} kg
        </span>
      </div>
      <Meter value={p.total ? (p.done / p.total) * 100 : 0} className="mb-2" />
      {day.vacation && (
        <Hint className="mb-2">This day is marked as vacation, so it won't count as a missed session.</Hint>
      )}
      <div>
        {day.exercises.map((ex, i) => (
          <ExerciseCard
            key={ex.key}
            date={date}
            dayId={day.dayId}
            ex={ex}
            autofill={day.autofill}
            index={i}
            count={day.exercises.length}
          />
        ))}
      </div>
      <p className="mt-3 flex items-center gap-2 text-[12px] text-muted-foreground">
        <Flame className="size-3.5 text-needs" /> {day.cardioNote}
      </p>
      <Hint className="mt-1">
        Enter or Tab moves through the set boxes, and completing a set starts the rest timer. Use [ and ] to change
        the day and t to jump back to today.
      </Hint>
      <DayNote date={date} notes={day.notes} />
    </div>
  );
}
