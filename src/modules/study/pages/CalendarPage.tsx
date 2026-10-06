import { useState } from "react";
import { Link } from "react-router";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { useStudyCalendar, useToday } from "../api";
import { WeekGrid } from "../components/WeekGrid";
import { Loading, StudyPage } from "../components/ui";
import { formatMonth, formatShort, mondayOf, monthCells, shiftDays, shiftMonth } from "../lib/dates";
import { isGoogle, sourceLine, staleLine } from "../lib/schoolCalendar";
import { DayPanel } from "./calendar/DayPanel";
import { MonthGrid } from "./calendar/MonthGrid";

/** Month and week views over the merged calendar: the school calendar (synced or imported), own events, assessments. */
export function CalendarPage() {
  const today = useToday();
  const [view, setView] = useState<"month" | "week">("month");
  const [month, setMonth] = useState(today.slice(0, 7));
  const [monday, setMonday] = useState(mondayOf(today));
  const [selected, setSelected] = useState(today);

  const cells = monthCells(month);
  const { data } = useStudyCalendar(cells[0], cells[cells.length - 1], today);

  const step = (delta: number) =>
    view === "month" ? setMonth((m) => shiftMonth(m, delta)) : setMonday((d) => shiftDays(d, 7 * delta));
  const goToday = () => {
    setMonth(today.slice(0, 7));
    setMonday(mondayOf(today));
    setSelected(today);
  };
  const select = (day: string) => {
    setSelected(day);
    if (day.slice(0, 7) !== month) setMonth(day.slice(0, 7));
  };

  const description = sourceLine(data?.import);

  return (
    <StudyPage
      title="Calendar"
      description={description}
      actions={
        <>
          <div className="inline-flex rounded-md border p-0.5">
            {(["month", "week"] as const).map((v) => (
              <button
                key={v}
                type="button"
                onClick={() => setView(v)}
                className={cn("rounded px-2.5 py-0.5 text-[12px] capitalize text-muted-foreground", view === v && "bg-accent text-foreground")}
              >
                {v}
              </button>
            ))}
          </div>
          {data && !isGoogle(data.import) && (
            <Button size="sm" variant="ghost" asChild>
              <Link to="/settings">Connect your school calendar</Link>
            </Button>
          )}
          <Button size="icon-sm" variant="ghost" aria-label="Previous" onClick={() => step(-1)}>
            <ChevronLeft />
          </Button>
          <Button size="sm" variant="outline" onClick={goToday}>
            Today
          </Button>
          <Button size="icon-sm" variant="ghost" aria-label="Next" onClick={() => step(1)}>
            <ChevronRight />
          </Button>
        </>
      }
    >
      <h2 className="mb-3 text-[15px] font-medium">
        {view === "month" ? formatMonth(month) : `Week of ${formatShort(monday)}`}
      </h2>
      {view === "month" ? (
        data ? (
          <MonthGrid month={month} today={today} selected={selected} onSelect={select} days={data.days} />
        ) : (
          <Loading />
        )
      ) : (
        <WeekGrid monday={monday} />
      )}
      {data?.import?.stale && (
        <p className="mt-3 text-[12.5px] text-muted-foreground">
          {staleLine(data.import)}{" "}
          {!isGoogle(data.import) && (
            <>
              <Link to="/settings" className="underline underline-offset-2 hover:text-foreground">
                Connect your school calendar
              </Link>{" "}
              so new semesters arrive on their own.
            </>
          )}
        </p>
      )}
      <DayPanel day={selected} items={data?.days.find((d) => d.day === selected)} classTitles={data?.classTitles ?? []} />
    </StudyPage>
  );
}
