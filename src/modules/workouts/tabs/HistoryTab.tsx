import { useState } from "react";
import { Check, Clock, Dumbbell } from "lucide-react";
import { cn } from "@/lib/utils";
import { useDay, useHistoryDates } from "../api";
import { Hint, Section, StatRow } from "../components/primitives";
import { describeSet } from "../format";
import { Pending } from "@/components/dossier/kit";

function HistoryDetail({ date }: { date: string }) {
  const { data: day, error: dayError } = useDay(date);
  if (!day) return <Pending className="px-1 py-6" error={dayError} />;
  const habit = (id: string) => day.habits.find((h) => h.id === id)?.status;
  const eaten = day.meals.filter((m) => m.status === "eaten" || m.status === "alt");
  const skipped = day.meals.filter((m) => m.status === "skipped");
  return (
    <div>
      {day.vacation && <StatRow k="status" v="on vacation" accent />}
      <StatRow k={day.rest ? "rest day" : day.title} v={day.rest ? "—" : `${day.progress.done}/${day.progress.total}`} sub="sets" />
      <StatRow k="protein" v={`${Math.round(day.totals.protein)}g`} accent />
      <StatRow k="calories" v={Math.round(day.totals.calories)} />
      {day.habits.map((h) => (
        <StatRow key={h.id} k={h.name.toLowerCase()} v={habit(h.id) === "done" ? "✓" : habit(h.id) === "skipped" ? "skipped" : "—"} />
      ))}
      {!day.rest && (
        <div className="mt-3">
          {day.exercises.map((e) => {
            const top = e.history.find((h) => h.date === date);
            const meta = e.skipped ? "skipped" : top ? describeSet(e.mode, top.weight, top.reps) : `${e.done}/${e.sets}`;
            const Icon = e.skipped ? Clock : e.done > 0 ? Check : Dumbbell;
            return (
              <div key={e.key}>
                <div className="flex items-center gap-2 py-1 text-[12.5px]">
                  <Icon className={cn("size-3.5", e.done > 0 && !e.skipped ? "text-done" : "text-faint")} />
                  <span className={cn(e.skipped && "text-muted-foreground line-through")}>{e.displayName}</span>
                  <span className="ml-auto font-mono tabular text-muted-foreground">{meta}</span>
                </div>
                {e.exNote && <p className="pl-6 text-[12px] italic text-muted-foreground">“{e.exNote}”</p>}
              </div>
            );
          })}
        </div>
      )}
      {eaten.length > 0 && <Hint className="mt-3">Meals: {eaten.map((m) => m.alt?.name ?? m.name).join(", ")}</Hint>}
      {skipped.length > 0 && <Hint>Skipped: {skipped.map((m) => m.name).join(", ")}</Hint>}
      {day.notes && <Hint className="mt-2">“{day.notes}”</Hint>}
    </div>
  );
}

export function HistoryTab() {
  const { data, error } = useHistoryDates();
  const [sel, setSel] = useState<string | null>(null);
  if (!data) return <Pending className="px-1 py-6" error={error} />;
  if (data.length === 0) return <Hint>No history yet.</Hint>;
  const active = sel ?? data[0].date;
  return (
    <div className="grid gap-6 md:grid-cols-[260px_1fr]">
      <div className="max-h-[70vh] overflow-y-auto pr-1">
        {data.map((r) => (
          <button key={r.date} type="button" onClick={() => setSel(r.date)}
            className={cn("flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[12.5px] hover:bg-muted",
              r.date === active && "bg-muted")}>
            <span className="font-mono tabular">{r.pretty}</span>
            <span className="truncate text-muted-foreground">{r.vacation ? "vacation" : r.rest ? "rest" : r.title}</span>
            <span className="ml-auto font-mono text-[11px] tabular text-faint">
              {r.rest ? `${Math.round(r.protein)}g` : `${r.progress.done}/${r.progress.total}`}
            </span>
          </button>
        ))}
      </div>
      <Section title={active}>
        <HistoryDetail date={active} />
      </Section>
    </div>
  );
}
