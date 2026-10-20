import { useMemo } from "react";
import { Bar, BarChart, BlockLegend, Grid, Tooltip, XAxis, YAxis, type ChartConfig } from "@/components/dither-kit";
import type { RepoUsage } from "./api";
import { formatDuration, toHours } from "./format";

/** At most this many repos get a bar; the table lists the rest. */
const MAX_BARS = 8;

/** Agent hours per repo, with the previous window hatched beside it when there is one. */
export function UsageBars({ repos, previousLabel }: { repos: RepoUsage[]; previousLabel: string | null }) {
  const config: ChartConfig = useMemo(
    () => ({
      now: { label: "Agent time", color: "blue" },
      ...(previousLabel ? { before: { label: previousLabel, color: "grey" } } : {}),
    }),
    [previousLabel],
  );
  const rows = useMemo(
    () =>
      repos.slice(0, MAX_BARS).map((r) => ({
        repo: r.repo,
        now: toHours(r.usage.runTimeMs),
        ...(previousLabel ? { before: toHours(r.prevRunTimeMs ?? 0) } : {}),
      })),
    [repos, previousLabel],
  );
  if (rows.length === 0) return null;
  return (
    <div>
      {previousLabel && <BlockLegend config={config} align="end" className="mb-2 [&_*]:font-sans" />}
      <div className="h-44">
        <BarChart data={rows} config={config} bloom="low" margins={{ left: 28 }}>
          <Grid />
          <Bar dataKey="now" variant="gradient" />
          {previousLabel && <Bar dataKey="before" variant="hatched" />}
          <XAxis dataKey="repo" maxTicks={MAX_BARS} />
          <YAxis tickCount={3} tickFormatter={(v) => `${v} h`} />
          <Tooltip labelKey="repo" valueFormatter={(v) => formatDuration(v * 3_600_000)} />
        </BarChart>
      </div>
    </div>
  );
}
