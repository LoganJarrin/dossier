import { useMemo } from "react";
import { Bar, BarChart, Grid, BlockLegend, Sparkline, Tooltip, XAxis, YAxis, type ChartConfig } from "@/components/dither-kit";
import type { DayState } from "@/lib/bindings";
import type { BlockGroup, DomainPattern, TrainingWeek } from "./api";
import { shortDay } from "./dates";

// ---- training: the week's consistency as one tile per day ----

type Bucket = "trained" | "missed" | "rest" | "ahead";

const BUCKET: Record<DayState, Bucket> = {
  trained: "trained",
  missed: "missed",
  rest: "rest",
  vacation: "rest",
  before: "rest",
  future: "ahead",
};

const LEGEND: { id: Bucket; label: string }[] = [
  { id: "trained", label: "Trained" },
  { id: "missed", label: "Missed" },
  { id: "rest", label: "Rest" },
  { id: "ahead", label: "Ahead" },
];

/** Solid for what happened, a dotted (dithered) fill for what is still ahead. */
const TILE: Record<Bucket, string> = {
  trained: "bg-done/80",
  missed: "bg-failed/70",
  rest: "bg-muted",
  ahead:
    "bg-running/10 [background-image:radial-gradient(var(--status-running)_1px,transparent_1.2px)] [background-size:5px_5px] opacity-70",
};

export function TrainingGrid({ cells }: { cells: TrainingWeek["cells"] }) {
  return (
    <div>
      <div className="mb-2 flex flex-wrap justify-end gap-x-3 gap-y-1">
        {LEGEND.map((l) => (
          <span key={l.id} className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
            <span className={`size-2 rounded-[2px] ${TILE[l.id]}`} />
            {l.label}
          </span>
        ))}
      </div>
      <div className="grid grid-cols-7 gap-1.5">
        {cells.map((c) => (
          <div key={c.date} className="min-w-0">
            <div className={`h-12 rounded-md ${TILE[BUCKET[c.state]]}`} title={c.state} />
            <div className="mt-1.5 truncate text-center text-[11px] text-muted-foreground tabular">
              {shortDay(c.date)}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

/** A lift's recent top-set scores. */
export function LiftSpark({ points }: { points: number[] }) {
  if (points.length < 2) return <div className="h-6 w-24" />;
  return (
    <div className="h-6 w-24">
      <Sparkline data={points} color="purple" variant="gradient" />
    </div>
  );
}

// ---- study: blocks done against the plan per course ----

const STUDY_CONFIG: ChartConfig = {
  done: { label: "Done", color: "blue" },
  left: { label: "Not done", color: "grey" },
};

export function StudyBars({ groups }: { groups: BlockGroup[] }) {
  const rows = useMemo(
    () =>
      groups.map((g) => ({
        label: g.short,
        done: g.done,
        left: Math.max(0, g.planned - g.done),
      })),
    [groups],
  );
  return (
    <div className="h-40">
      <BarChart data={rows} config={STUDY_CONFIG} stackType="stacked" bloom="low" margins={{ left: 24 }}>
        <Grid />
        <Bar dataKey="done" />
        <Bar dataKey="left" variant="hatched" />
        <XAxis dataKey="label" maxTicks={8} />
        <YAxis tickCount={3} />
        <Tooltip labelKey="label" />
      </BarChart>
    </div>
  );
}

// ---- SAT misses by domain, stacked by cause ----

const CAUSE_KEYS = ["misread", "concept", "timing", "careless"] as const;
const MISS_CONFIG: ChartConfig = {
  misread: { label: "misread", color: "blue" },
  concept: { label: "concept gap", color: "purple" },
  timing: { label: "timing", color: "orange" },
  careless: { label: "careless", color: "grey" },
};

/** `causes` is the backend's order for `counts`. */
export function MissBars({ misses, causes }: { misses: DomainPattern[]; causes: string[] }) {
  const rows = useMemo(
    () =>
      misses.map((m) => {
        const row: Record<string, string | number> = { domain: m.domain };
        for (const key of CAUSE_KEYS) {
          const label = MISS_CONFIG[key].label ?? key;
          row[key] = m.counts[causes.indexOf(label)] ?? 0;
        }
        return row;
      }),
    [misses, causes],
  );
  if (rows.length === 0) return null;
  return (
    <div>
      <BlockLegend config={MISS_CONFIG} align="end" className="mb-2 [&_*]:font-sans" />
      <div className="h-36">
        <BarChart data={rows} config={MISS_CONFIG} stackType="stacked" bloom="low" margins={{ left: 24 }}>
          <Grid />
          {CAUSE_KEYS.map((key) => (
            <Bar key={key} dataKey={key} />
          ))}
          <XAxis dataKey="domain" />
          <YAxis tickCount={3} />
          <Tooltip labelKey="domain" />
        </BarChart>
      </div>
    </div>
  );
}
