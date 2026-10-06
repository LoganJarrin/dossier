import { useMemo, useState } from "react";
import { Link } from "react-router";
import { ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useAccounts, useEvents, useSyncCalendars } from "../api";
import { addDays, iso, startOfDay, startOfWeek } from "../lib/time";

import { AgendaView } from "./AgendaView";
import { WeekView } from "./WeekView";
import { applyFilter, CalendarFilter, useCalendarFilter } from "./CalendarFilter";
import { dedupeEvents } from "../lib/dedupe";
import { useNow } from "@/lib/hooks";

type View = "agenda" | "week";

export function CalendarPage() {
  const now = useNow();
  const [view, setView] = useState<View>("agenda");
  const [weekStart, setWeekStart] = useState(() => startOfWeek(new Date()));
  const { hiddenAccounts, hideCalcom } = useCalendarFilter();
  const accounts = useAccounts();
  const sync = useSyncCalendars();

  const dayKey = startOfDay(now).getTime();
  const [from, to] = useMemo(() => {
    if (view === "week") return [iso(weekStart), iso(addDays(weekStart, 7))];
    const d = new Date(dayKey);
    return [iso(d), iso(addDays(d, 8))];
  }, [view, weekStart, dayKey]);
  const events = useEvents(from, to);
  const visible = useMemo(
    () => dedupeEvents(applyFilter(events.data ?? [], hiddenAccounts, hideCalcom)),
    [events.data, hiddenAccounts, hideCalcom],
  );

  const weekLabel = `${weekStart.toLocaleDateString(undefined, { month: "short", day: "numeric" })} – ${addDays(
    weekStart,
    6,
  ).toLocaleDateString(undefined, { month: "short", day: "numeric" })}`;
  const noSources = accounts.isSuccess && accounts.data.length === 0 && (events.data ?? []).length === 0;

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Calendar"
        description={view === "week" ? weekLabel : "Today and the next 7 days"}
        actions={
          <>
            {view === "week" && (
              <div className="flex items-center gap-1">
                <Button size="icon-sm" variant="ghost" onClick={() => setWeekStart(addDays(weekStart, -7))} aria-label="Previous week">
                  <ChevronLeft />
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setWeekStart(startOfWeek(new Date()))}>
                  This week
                </Button>
                <Button size="icon-sm" variant="ghost" onClick={() => setWeekStart(addDays(weekStart, 7))} aria-label="Next week">
                  <ChevronRight />
                </Button>
              </div>
            )}
            <Tabs value={view} onValueChange={(v) => setView(v as View)}>
              <TabsList>
                <TabsTrigger value="agenda">Agenda</TabsTrigger>
                <TabsTrigger value="week">Week</TabsTrigger>
              </TabsList>
            </Tabs>
            <CalendarFilter />
            <Button size="sm" variant="outline" disabled={sync.isPending} onClick={() => sync.mutate(undefined)}>
              <RefreshCw className={sync.isPending ? "animate-spin" : undefined} /> Refresh
            </Button>
          </>
        }
      />
      {noSources ? (
        <div className="grid flex-1 place-items-center px-6 text-center text-[13px] text-muted-foreground">
          <p className="max-w-sm">
            No calendars are connected yet. Add a Google account or a Cal.com key in{" "}
            <Link to="/settings" className="text-foreground underline underline-offset-4">
              Settings
            </Link>{" "}
            and your events will appear here within a minute.
          </p>
        </div>
      ) : view === "agenda" ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <AgendaView events={visible} now={now} />
        </div>
      ) : (
        <WeekView events={visible} weekStart={weekStart} now={now} />
      )}
    </div>
  );
}
