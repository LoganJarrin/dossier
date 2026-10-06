import { Link } from "react-router";
import { GraduationCap, PencilLine } from "lucide-react";
import { Checkbox } from "@/components/ui/checkbox";
import { Empty, Widget } from "@/components/dossier/Widget";
import { cn } from "@/lib/utils";
import { api, useStudyMutation, useStudySatSummary, useStudyToday, useToday } from "./api";
import { Meter } from "./components/ui";
import { formatShort, relDays } from "./lib/dates";

const open = (to: string) => (
  <Link to={to} className="text-[12px] text-muted-foreground hover:text-foreground">
    Open
  </Link>
);

/** Home: today's blocks as checkboxes, plus the next tracked test within a week. */
export function StudyTodayWidget() {
  const today = useToday();
  const { data } = useStudyToday(today);
  const setBlock = useStudyMutation(api.setBlock);
  const done = data?.blocks.filter((b) => b.done).length ?? 0;

  return (
    <Widget title="Study today" icon={GraduationCap} count={data ? `${done}/${data.blocks.length}` : undefined} action={open("/study")}>
      {!data ? (
        <Empty>Loading…</Empty>
      ) : (
        <>
          <ul className="space-y-1.5">
            {data.blocks.map((b) => (
              <li key={b.key}>
                <label className="flex cursor-pointer items-center gap-2.5 text-[12.5px]">
                  <Checkbox checked={b.done} onCheckedChange={(v) => setBlock.mutate({ day: today, key: b.key, done: v === true })} />
                  <span className={cn(b.done && "text-muted-foreground")}>{b.label}</span>
                </label>
              </li>
            ))}
          </ul>
          {data.nextTest && (
            <p className="mt-3 border-t border-hairline pt-2.5 text-[12px] text-muted-foreground">
              Next test: <span className="text-foreground">{data.nextTest.title}</span> · {data.nextTest.course} ·{" "}
              {formatShort(data.nextTest.day)} ({relDays(data.nextTest.inDays)})
              {data.nextTest.practiced && " · practiced"}
            </p>
          )}
        </>
      )}
    </Widget>
  );
}

/** Home: question volume against the plan's target and the latest Bluebook score. */
export function SatWidget() {
  const { data } = useStudySatSummary();
  return (
    <Widget title="SAT" icon={PencilLine} action={open("/study/sat")}>
      {!data ? (
        <Empty>Loading…</Empty>
      ) : (
        <>
          <div className="flex items-baseline gap-1.5">
            <span className="tabular text-[24px] font-light tracking-tight text-brand">{data.total.toLocaleString()}</span>
            <span className="tabular text-[12px] text-muted-foreground">/ {data.target.toLocaleString()} questions</span>
          </div>
          <Meter fraction={data.progress} className="mt-2" />
          <p className="mt-3 text-[12px] text-muted-foreground">
            {data.latestBluebook ? (
              <>
                Latest Bluebook {formatShort(data.latestBluebook.day)}:{" "}
                <span className="tabular text-foreground">{data.latestBluebook.total ?? "—"}</span>
                {data.latestBluebook.rw !== null && ` · R&W ${data.latestBluebook.rw}`}
                {data.latestBluebook.math !== null && ` · Math ${data.latestBluebook.math}`}
              </>
            ) : (
              "No Bluebook test logged yet."
            )}
          </p>
        </>
      )}
    </Widget>
  );
}
