import { useMemo } from "react";
import { GitCommitHorizontal } from "lucide-react";
import { Bar, BarChart, Tooltip, XAxis, type ChartConfig } from "@/components/dither-kit";
import { Empty, Widget } from "@/components/dossier/Widget";
import { useGitActivity } from "../hooks";

const config: ChartConfig = { commits: { label: "Commits", color: "blue" } };

export function GitActivityWidget() {
  const activity = useGitActivity(14);
  const data = useMemo(() => (activity.data?.days ?? []).map((d) => ({ day: d.day.slice(5), commits: d.total })), [activity.data]);
  const a = activity.data;
  return (
    <Widget
      title="Git activity"
      icon={GitCommitHorizontal}
      action={
        a && (
          <span className="font-mono text-[11px] text-muted-foreground tabular">
            {a.totalCommits} commits · <span className="text-done">+{a.insertions}</span> <span className="text-failed">−{a.deletions}</span> · 14d
          </span>
        )
      }
    >
      {activity.isPending ? (
        <Empty>Reading repositories…</Empty>
      ) : data.length === 0 ? (
        <Empty>No repositories registered.</Empty>
      ) : (
        <div className="h-28">
          <BarChart data={data} config={config} bloom="low" margins={{ top: 4, right: 4, bottom: 18, left: 4 }}>
            <Bar dataKey="commits" variant="gradient" />
            <XAxis dataKey="day" maxTicks={7} />
            <Tooltip labelKey="day" />
          </BarChart>
        </div>
      )}
    </Widget>
  );
}
