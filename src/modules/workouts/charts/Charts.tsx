import { useMemo } from "react";
import { AreaChart, Area, BarChart, Bar, Grid, LineChart, Line, ReferenceLine, Tooltip, XAxis, YAxis, BlockLegend } from "@/components/dither-kit";
// Read-only use of the chart context for a custom marker layer (dither-kit itself is untouched).
import { useChartPart } from "@/components/dither-kit/chart-context";
import { shortDate, thousands } from "../format";
import type { HistoryPoint, WeekReview, WeightPoint } from "../types";

/**
 * dither-kit's y-scale always includes zero, which flattens a 70 kg bodyweight
 * or a 120 kg e1RM. Plot values relative to a floor and add it back in labels.
 */
function floorOf(values: number[], pad: number): number {
  if (!values.length) return 0;
  return Math.max(0, Math.floor(Math.min(...values) - pad));
}

/** Star markers at personal-record points of the e1RM line. */
function PrMarkers({ indices }: { indices: number[] }) {
  const ctx = useChartPart("PrMarkers", "line");
  const band = ctx.bands.v;
  if (!ctx.ready || !band) return null;
  return (
    <g>
      {indices.map((i) => (
        <g key={i} transform={`translate(${ctx.xCenter(i)},${ctx.y(band[i]?.[1] ?? 0)})`}>
          <circle r={4.5} className="fill-card stroke-[var(--status-needs)]" strokeWidth={1.5} />
          <circle r={1.5} className="fill-[var(--status-needs)]" />
        </g>
      ))}
    </g>
  );
}

export function E1rmChart({ points, repsOnly }: { points: HistoryPoint[]; repsOnly: boolean }) {
  const base = floorOf(points.map((p) => p.score), repsOnly ? 2 : 10);
  const rows = useMemo(() => points.map((p) => ({ date: p.date, v: p.score - base })), [points, base]);
  const config = useMemo(() => ({ v: { label: repsOnly ? "best reps" : "e1RM", color: "blue" as const } }), [repsOnly]);
  const prs = points.flatMap((p, i) => (p.pr ? [i] : []));
  if (points.length < 2) return <p className="py-8 text-center text-[12.5px] text-muted-foreground">Two sessions are needed for a line.</p>;
  return (
    <div className="h-52 w-full">
      <LineChart data={rows} config={config} margins={{ left: 40 }} bloom="low">
        <Grid horizontal />
        <Line dataKey="v" />
        <PrMarkers indices={prs} />
        <XAxis dataKey="date" tickFormatter={(v) => shortDate(String(v))} maxTicks={6} />
        <YAxis tickFormatter={(v) => `${Math.round(v + base)}`} />
        <Tooltip labelKey="date" valueFormatter={(v) => `${Math.round(v + base)}${repsOnly ? " reps" : " kg"}`} />
      </LineChart>
    </div>
  );
}

export function MuscleSetsChart({ muscles }: { muscles: WeekReview["muscles"] }) {
  const config = useMemo(() => ({ sets: { label: "sets", color: "purple" as const } }), []);
  if (!muscles.length) return <p className="py-8 text-center text-[12.5px] text-muted-foreground">No completed sets in the last seven days.</p>;
  return (
    <div className="h-52 w-full">
      <BarChart data={muscles} config={config} margins={{ left: 28, bottom: 28 }}>
        <Grid horizontal />
        <Bar dataKey="sets" variant="hatched" />
        <ReferenceLine y={10} label="10" />
        <ReferenceLine y={20} label="20" />
        <XAxis dataKey="muscle" maxTicks={14} />
        <YAxis />
        <Tooltip labelKey="muscle" />
      </BarChart>
    </div>
  );
}

export function VolumeChart({ weeks }: { weeks: WeekReview["volumeByWeek"] }) {
  const config = useMemo(() => ({ volume: { label: "kg", color: "green" as const } }), []);
  return (
    <div className="h-44 w-full">
      <BarChart data={weeks} config={config} margins={{ left: 44 }}>
        <Grid horizontal />
        <Bar dataKey="volume" variant="gradient" />
        <XAxis dataKey="week" tickFormatter={(v) => shortDate(String(v))} maxTicks={6} />
        <YAxis tickFormatter={(v) => (v >= 1000 ? `${Math.round(v / 1000)}k` : `${v}`)} />
        <Tooltip labelKey="week" valueFormatter={(v) => `${thousands(v)} kg`} />
      </BarChart>
    </div>
  );
}

export function BodyweightChart({ points }: { points: WeightPoint[] }) {
  const base = floorOf(points.flatMap((p) => [p.kg, p.ema]), 1);
  const rows = useMemo(
    () => points.map((p) => ({ date: p.date, kg: +(p.kg - base).toFixed(2), trend: +(p.ema - base).toFixed(2) })),
    [points, base],
  );
  const config = useMemo(
    () => ({ kg: { label: "logged", color: "blue" as const }, trend: { label: "7-day trend", color: "green" as const } }),
    [],
  );
  if (points.length < 2) return <p className="py-8 text-center text-[12.5px] text-muted-foreground">Log two weigh-ins to see a chart.</p>;
  return (
    <div>
      <div className="h-52 w-full">
        <AreaChart data={rows} config={config} margins={{ left: 40 }} bloom="low">
          <Grid horizontal />
          <Area dataKey="kg" variant="dotted" />
          <Area dataKey="trend" variant="gradient" />
          <XAxis dataKey="date" tickFormatter={(v) => shortDate(String(v))} maxTicks={6} />
          <YAxis tickFormatter={(v) => `${Math.round((v + base) * 10) / 10}`} />
          <Tooltip labelKey="date" valueFormatter={(v) => `${(v + base).toFixed(1)} kg`} />
        </AreaChart>
      </div>
      <BlockLegend config={config} className="mt-1" />
    </div>
  );
}
