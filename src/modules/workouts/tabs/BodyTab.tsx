import { X } from "lucide-react";
import { toast } from "sonner";
import { Input } from "@/components/ui/input";
import { api, useBodySummary, useDay, useWorkoutsMutation } from "../api";
import { BodyweightChart } from "../charts/Charts";
import { Hint, Section, StatRow } from "../components/primitives";
import { parseNum, prettyDate, signed } from "../format";
import { useTraining } from "../store";
import { Pending } from "@/components/dossier/kit";

export function BodyTab() {
  const date = useTraining((s) => s.date);
  const { data: day, error: dayError } = useDay(date);
  const { data: body, error: bodyError } = useBodySummary();
  const set = useWorkoutsMutation(api.setWeight);
  const del = useWorkoutsMutation(api.deleteWeight);
  if (!day || !body) return <Pending className="px-1 py-6" error={dayError ?? bodyError} />;

  const bw = day.bodyweight;
  const commit = (raw: string) => {
    const kg = parseNum(raw);
    if (kg === null) return;
    if (kg === undefined || kg < 20 || kg > 400) {
      toast.error("Bodyweight is a number in kg.");
      return;
    }
    if (bw.explicit && kg === bw.kg) return;
    set.mutate({ date, kg });
  };
  const target = body.targetWeeklyGain;
  const onTrack = body.ratePerWeek != null && body.ratePerWeek <= target + 0.25 && body.ratePerWeek >= target - 0.2;

  return (
    <div className="grid gap-8 md:grid-cols-[1fr_280px]">
      <div>
        <label htmlFor="bw" className="micro-label">Weight on {prettyDate(date)} (kg)</label>
        <div className="mt-1.5 flex items-center gap-2">
          <Input
            id="bw"
            key={`${date}-${bw.explicit ? bw.kg : ""}`}
            defaultValue={bw.explicit && bw.kg != null ? String(bw.kg) : ""}
            placeholder={bw.kg != null ? String(bw.kg) : "e.g. 64.2"}
            inputMode="decimal"
            onBlur={(e) => commit(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            className="h-8 w-32 font-mono tabular"
          />
          {bw.explicit && (
            <button type="button" aria-label="Delete this entry" className="text-faint hover:text-failed" onClick={() => del.mutate(date)}>
              <X className="size-4" />
            </button>
          )}
        </div>
        <Hint className="mt-1.5">
          {bw.explicit
            ? "Logged on this day."
            : bw.kg != null && bw.since
              ? `Carried ${bw.kg}kg from ${prettyDate(bw.since)} — type to change it from here forward.`
              : "No weight logged yet, so set your first one."}
        </Hint>

        <Section title="Trend" className="mt-6">
          <BodyweightChart points={body.points} />
        </Section>
        <Hint>
          {body.feedback} Run the scale as the feedback loop and aim for +0.3–0.4kg a week. Faster than that means
          pulling half a cup of rice, and a stall means adding it back or a banana.
        </Hint>
      </div>
      <aside>
        <Section title="Numbers">
          <StatRow k="current" v={body.current != null ? `${body.current}kg` : "—"} />
          <StatRow
            k={`rate / week (${body.fitWindowDays}-day fit)`}
            v={body.fit ? `${signed(body.fit.ratePerWeek)}kg` : "—"}
            accent={onTrack}
          />
          <StatRow
            k="rate / week (all-time)"
            v={body.legacy.ratePerWeek != null ? `${signed(body.legacy.ratePerWeek)}kg` : "—"}
          />
          <StatRow k="target" v={`+${target}kg`} />
          <StatRow k="total change" v={body.legacy.totalChange != null ? `${signed(body.legacy.totalChange)}kg` : "—"} />
        </Section>
        <Section title="Recent">
          {[...body.points].reverse().slice(0, 14).map((p) => (
            <div key={p.date} className="flex justify-between py-0.5 font-mono text-[12px] tabular">
              <span className="text-muted-foreground">{prettyDate(p.date)}</span>
              <span>{p.kg}kg</span>
            </div>
          ))}
        </Section>
      </aside>
    </div>
  );
}
