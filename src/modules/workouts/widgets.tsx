import { Link } from "react-router";
import { CalendarRange, Check, Dumbbell } from "lucide-react";
import { Empty, Widget } from "@/components/dossier/Widget";
import { cn } from "@/lib/utils";
import { useOverview } from "./api";
import { MiniGrid } from "./components/ConsistencyCalendar";
import { Meter } from "./components/primitives";

export function TodayTrainingWidget() {
  const { data: o, isError } = useOverview();
  return (
    <Widget title="Today's training" icon={Dumbbell} action={<Link to="/training/log" className="text-[12px] text-muted-foreground hover:text-foreground">Log</Link>}>
      {isError ? (
        <Empty>Training data is unavailable.</Empty>
      ) : !o ? (
        <Empty>Loading…</Empty>
      ) : (
        <div className="space-y-2.5 text-[12.5px]">
          <div>
            <div className="mb-1 flex justify-between">
              <span className="font-medium">{o.vacation ? "Vacation" : o.title}</span>
              <span className="font-mono tabular text-muted-foreground">
                {o.rest ? "rest" : `${o.progress.done}/${o.progress.total} sets`}
              </span>
            </div>
            {!o.rest && <Meter value={o.progress.total ? (o.progress.done / o.progress.total) * 100 : 0} />}
          </div>
          <div>
            <div className="mb-1 flex justify-between">
              <span className="text-muted-foreground">Protein</span>
              <span className="font-mono tabular">{Math.round(o.totals.protein)} / {o.targets.protein}g</span>
            </div>
            <Meter value={(o.totals.protein / Math.max(1, o.targets.protein)) * 100} />
          </div>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground">
            {o.habits.filter((h) => h.applies).map((h) => (
              <span key={h.id} className={cn("inline-flex items-center gap-1", h.status === "done" && "text-done")}>
                {h.status === "done" ? <Check className="size-3" /> : <span className="size-1.5 rounded-full bg-faint" />}
                {h.name}
                {h.status === "skipped" && " · skipped"}
              </span>
            ))}
            <span className="ml-auto font-mono tabular">{o.bodyweight != null ? `${o.bodyweight}kg` : "— kg"}</span>
          </div>
        </div>
      )}
    </Widget>
  );
}

export function ConsistencyWidget() {
  const { data: o } = useOverview();
  return (
    <Widget
      title="Consistency"
      icon={CalendarRange}
      count={o ? `${o.week.done}/${o.week.scheduled} this week` : undefined}
      action={<Link to="/training/progress" className="text-[12px] text-muted-foreground hover:text-foreground">Progress</Link>}
    >
      {!o ? (
        <Empty>Loading…</Empty>
      ) : (
        <div className="space-y-2.5 text-[12.5px]">
          <MiniGrid cells={o.strip} />
          <div className="flex items-baseline justify-between">
            <span className="text-muted-foreground">Est. muscle, last 8 weeks</span>
            <span className="font-mono tabular">
              <span className="text-[18px] font-light">≈ {o.gain.lo}–{o.gain.hi}</span> kg
            </span>
          </div>
          <div className="flex items-baseline justify-between text-muted-foreground">
            <span>Quality</span>
            <span className="font-mono tabular">{Math.round(o.gain.quality * 100)}%</span>
          </div>
        </div>
      )}
    </Widget>
  );
}
