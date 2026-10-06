import { useMemo } from "react";
import { Bar, BarChart, Grid, BlockLegend, Line, LineChart, ReferenceLine, Tooltip, XAxis, YAxis, type ChartConfig } from "@/components/dither-kit";
import type { Bluebook, DomainPattern, SatView } from "../../api";
import {  } from "../../components/ui";
import { Empty } from "@/components/dossier/kit";
import { formatShort } from "../../lib/dates";

const VOLUME_CONFIG: ChartConfig = {
  math: { label: "Math", color: "blue" },
  rw: { label: "R&W", color: "purple" },
  toPace: { label: "To pace", color: "grey" },
};

/** Questions per ISO week, stacked by section, against the plan's pace line. */
export function VolumeChart({ weekly, pace }: { weekly: SatView["weekly"]; pace: number }) {
  const rows = useMemo(
    () =>
      weekly.map((w) => ({
        label: formatShort(w.monday),
        math: Math.max(0, w.math),
        rw: Math.max(0, w.rw),
        toPace: Math.max(0, pace - Math.max(0, w.total)),
      })),
    [weekly, pace],
  );
  return (
    <div className="h-44">
      <BarChart data={rows} config={VOLUME_CONFIG} stackType="stacked" bloom="low" margins={{ left: 32 }}>
        <Grid />
        <Bar dataKey="math" />
        <Bar dataKey="rw" />
        <Bar dataKey="toPace" variant="dotted" />
        <ReferenceLine y={pace} label={`pace ${pace}/wk`} />
        <XAxis dataKey="label" maxTicks={6} />
        <YAxis />
        <Tooltip labelKey="label" />
      </BarChart>
    </div>
  );
}

const BLUEBOOK_CONFIG: ChartConfig = {
  rw: { label: "R&W", color: "purple" },
  math: { label: "Math", color: "blue" },
};

/** Section scores across official tests, oldest first. Only complete tests plot. */
export function BluebookChart({ tests }: { tests: Bluebook[] }) {
  const rows = useMemo(
    () =>
      [...tests]
        .reverse()
        .filter((t) => t.rw !== null && t.math !== null)
        .map((t) => ({
          label: formatShort(t.day),
          rw: t.rw as number,
          math: t.math as number,
        })),
    [tests],
  );
  if (rows.length < 2) return <Empty>The score trend appears after two tests with both sections logged.</Empty>;
  return (
    <div>
      <BlockLegend config={BLUEBOOK_CONFIG} align="end" className="mb-2 [&_*]:font-sans" />
      <div className="h-40">
        <LineChart data={rows} config={BLUEBOOK_CONFIG} bloom="low" margins={{ left: 36 }}>
          <Grid />
          <Line dataKey="rw" />
          <Line dataKey="math" />
          <XAxis dataKey="label" />
          <YAxis />
          <Tooltip labelKey="label" />
        </LineChart>
      </div>
    </div>
  );
}

const CAUSE_KEYS = [
  ["misread", "misread"],
  ["concept", "concept gap"],
  ["timing", "timing"],
  ["careless", "careless"],
] as const;

const PATTERN_CONFIG: ChartConfig = {
  misread: { label: "misread", color: "blue" },
  concept: { label: "concept gap", color: "purple" },
  timing: { label: "timing", color: "orange" },
  careless: { label: "careless", color: "grey" },
};

/** Misses per domain, stacked by cause: the shape that says which fix to reach for. */
export function PatternChart({ patterns, causes }: { patterns: DomainPattern[]; causes: string[] }) {
  const rows = useMemo(
    () =>
      patterns.map((p) => {
        const row: Record<string, string | number> = { domain: p.domain };
        for (const [key, cause] of CAUSE_KEYS) row[key] = p.counts[causes.indexOf(cause)] ?? 0;
        return row;
      }),
    [patterns, causes],
  );
  if (rows.length === 0) return null;
  return (
    <div>
      <BlockLegend config={PATTERN_CONFIG} align="end" className="mb-2 [&_*]:font-sans" />
      <div className="h-44">
        <BarChart data={rows} config={PATTERN_CONFIG} stackType="stacked" bloom="low" margins={{ left: 28 }}>
          <Grid />
          {CAUSE_KEYS.map(([key]) => (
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
