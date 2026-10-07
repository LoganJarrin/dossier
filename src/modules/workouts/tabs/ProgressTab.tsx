import { useState } from "react";
import { today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useExerciseHistory, useGain, useStrength, useWeekReview } from "../api";
import { E1rmChart, MuscleSetsChart, VolumeChart } from "../charts/Charts";
import { ConsistencyCalendar } from "../components/ConsistencyCalendar";
import { Chip, Hint, Meter, Section, StatRow } from "../components/primitives";
import { describeSet, pct, thousands } from "../format";
import { Pending } from "@/components/dossier/kit";

function ReviewCell({ k, v, good }: { k: string; v: string; good?: boolean }) {
  return (
    <div className="border-r border-hairline px-3 py-2 last:border-r-0">
      <div className={cn("font-mono text-[20px] font-light tabular", good && "text-done")}>{v}</div>
      <div className="micro-label mt-0.5">{k}</div>
    </div>
  );
}

function WeeklyReview() {
  const { data } = useWeekReview(today());
  if (!data) return null;
  const w = data.summary;
  return (
    <>
      <Section title="Last 7 days">
        <div className="grid grid-cols-2 rounded-md border sm:grid-cols-4">
          <ReviewCell k="sessions" v={`${w.sessions}${w.scheduled ? `/${w.scheduled}` : ""}`} good={w.scheduled > 0 && w.sessions >= w.scheduled} />
          <ReviewCell k="volume" v={w.volume ? `${thousands(w.volume)} kg` : "—"} />
          <ReviewCell k="avg protein" v={w.avgProtein ? `${w.avgProtein}g` : "—"} good={w.avgProtein >= data.proteinTarget} />
          <ReviewCell k="weight" v={w.weightChange != null ? `${w.weightChange >= 0 ? "+" : ""}${w.weightChange}kg` : "—"} good={(w.weightChange ?? 0) > 0} />
        </div>
      </Section>
      <div className="grid gap-6 md:grid-cols-2">
        <Section title="Sets per muscle" aside="target 10–20">
          <MuscleSetsChart muscles={data.muscles} />
        </Section>
        <Section title="Volume per week">
          <VolumeChart weeks={data.volumeByWeek} />
        </Section>
      </div>
    </>
  );
}

function StrengthPanel() {
  const t = today();
  const { data: rows } = useStrength(t);
  const [key, setKey] = useState<string | null>(null);
  const active = key ?? rows?.find((r) => r.sessions >= 2)?.key ?? rows?.[0]?.key ?? null;
  const { data: hist } = useExerciseHistory(active, t);
  if (!rows) return null;
  const row = rows.find((r) => r.key === active);
  return (
    <Section title="Strength" aside={row?.best ? `best ${describeSet(row.mode, row.best.weight, row.best.reps)}` : undefined}>
      <div className="mb-3 flex flex-wrap gap-1">
        {rows.map((r) => (
          <button key={r.key} type="button" onClick={() => setKey(r.key)}
            className={cn("rounded-md border px-2 py-0.5 text-[11.5px] text-muted-foreground hover:text-foreground",
              r.key === active && "border-brand/50 bg-brand/10 text-foreground")}>
            {r.name} <span className="font-mono text-faint">{r.sessions}</span>
          </button>
        ))}
      </div>
      {hist && <E1rmChart points={hist.points} repsOnly={hist.mode === "bw"} />}
      <Hint className="mt-1">
        Estimated 1RM is the average of the Epley and Brzycki formulas over each session's best set; stars mark new
        personal records. Above about fifteen reps treat it as a trend rather than a number.
      </Hint>
    </Section>
  );
}

function Driver({ k, value }: { k: string; value: number }) {
  return (
    <div className="py-1.5">
      <div className="flex justify-between text-[12.5px]">
        <span className="text-muted-foreground">{k}</span>
        <span className="font-mono tabular">{pct(value)}%</span>
      </div>
      <Meter value={pct(value)} className="mt-1" />
    </div>
  );
}

const surplusLabel = (s: number) => (s >= 1 ? "gaining — on track" : s >= 0.7 ? "flat — eat a bit more" : "losing — not a growth surplus");
const overloadLabel = (o: number) => (o > 1.02 ? "lifts climbing ↑" : o >= 0.95 ? "holding →" : "stalling ↓");

const GAIN_WINDOWS = [4, 8, 12] as const;

function GainPanel() {
  const [weeks, setWeeks] = useState<number>(8);
  const { data, error } = useGain(weeks);
  if (!data) return <Pending className="px-1 py-6" error={error} />;
  const g = data.gain;
  return (
    <>
      <ConsistencyCalendar since={data.training.since} />
      <Section title="Muscle gain" aside={`last ${weeks} weeks`}>
        <div className="mb-2 flex flex-wrap gap-1">
          {GAIN_WINDOWS.map((w) => (
            <Chip key={w} on={weeks === w} onClick={() => setWeeks(w)}>{w} weeks</Chip>
          ))}
        </div>
        <StatRow k="est. muscle gained" v={`≈ ${g.lo}–${g.hi}`} sub={`kg over the last ${weeks} weeks`} accent />
        <StatRow k="sessions logged" v={data.sessionsLogged} sub="all time" />
        <StatRow k="scale change" v={data.scaleChange != null ? `${data.scaleChange >= 0 ? "+" : ""}${data.scaleChange.toFixed(1)}kg` : "—"} />
        {g.days < weeks * 7 && (
          <Hint className="mt-1">Training started {g.days} days ago, so the window only covers those days.</Hint>
        )}
      </Section>
      <Section title="What's driving it" aside={`quality ${Math.round(g.quality * 100)}%`}>
        <Driver k="session adherence" value={g.factors.adherence} />
        <Driver k="set completion" value={g.factors.completion} />
        <Driver k="protein" value={g.factors.protein} />
        <StatRow k="weight trend" v={surplusLabel(g.factors.surplus)} />
        <StatRow k="lift progression" v={overloadLabel(g.factors.overload)} />
        <Hint className="mt-2">
          This estimate is a live feedback loop over the selected window. Skipping sets, exercises or sessions, or
          under-eating protein, pulls it down, while training hard, progressing lifts and gaining on the scale moves it
          toward the top of what a well-run stretch of that length can build.
        </Hint>
      </Section>
    </>
  );
}

export function ProgressTab() {
  return (
    <div>
      <WeeklyReview />
      <StrengthPanel />
      <GainPanel />
    </div>
  );
}
