import { useEffect, useMemo, useRef, useState } from "react";
import { cn } from "@/lib/utils";
import type { CalendarEvent } from "../api";
import { addDays, DAY_MS, fmtTime, layoutDay, onDay, startOfDay } from "../lib/time";
import { EventPopover } from "./EventPopover";

const HOUR_PX = 44;
/** All-day events shown per day before the row collapses behind "+N more". */
const ALL_DAY_LIMIT = 3;
const HOURS = Array.from({ length: 24 }, (_, h) => h);

function hourLabel(h: number) {
  return new Date(2000, 0, 1, h).toLocaleTimeString(undefined, { hour: "numeric" });
}

/** Seven columns with an hour grid, an all-day row and a "now" line. */
export function WeekView({ events, weekStart, now }: { events: CalendarEvent[]; weekStart: Date; now: Date }) {
  const scroller = useRef<HTMLDivElement>(null);
  const days = useMemo(() => Array.from({ length: 7 }, (_, i) => addDays(weekStart, i)), [weekStart]);
  const today = startOfDay(now).getTime();

  useEffect(() => {
    scroller.current?.scrollTo({ top: HOUR_PX * 7 });
  }, [weekStart]);

  const [allDayOpen, setAllDayOpen] = useState(false);
  const allDay = days.map((d) => events.filter((e) => e.allDay && onDay(e, d)));
  const hasAllDay = allDay.some((l) => l.length > 0);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="grid grid-cols-[56px_repeat(7,minmax(0,1fr))] border-b">
        <div />
        {days.map((d) => (
          <div
            key={d.getTime()}
            className={cn(
              "border-l px-2 py-1.5 text-[12px] text-muted-foreground",
              d.getTime() === today && "text-foreground",
            )}
          >
            <span className="micro-label">{d.toLocaleDateString(undefined, { weekday: "short" })}</span>{" "}
            <span className={cn("tabular", d.getTime() === today && "rounded bg-primary px-1 text-primary-foreground")}>
              {d.getDate()}
            </span>
          </div>
        ))}
        {hasAllDay && (
          <>
            <div className="py-1 pr-1 text-right text-[10.5px] text-faint">all-day</div>
            {allDay.map((list, i) => (
              <div key={i} className="min-w-0 space-y-0.5 border-l p-0.5">
                {(allDayOpen ? list : list.slice(0, ALL_DAY_LIMIT)).map((e) => (
                  <EventPopover key={`${e.source}:${e.calendarId}:${e.eventId}`} event={e}>
                    <button
                      className="block w-full truncate rounded px-1.5 py-0.5 text-left text-[11.5px] text-white"
                      style={{ background: e.color }}
                    >
                      {e.title}
                    </button>
                  </EventPopover>
                ))}
                {list.length > ALL_DAY_LIMIT && (
                  <button
                    className="block w-full rounded px-1.5 py-0.5 text-left text-[11px] text-muted-foreground hover:bg-muted hover:text-foreground"
                    onClick={() => setAllDayOpen((o) => !o)}
                  >
                    {allDayOpen ? "Show less" : `+${list.length - ALL_DAY_LIMIT} more`}
                  </button>
                )}
              </div>
            ))}
          </>
        )}
      </div>
      <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto">
        <div className="relative grid grid-cols-[56px_repeat(7,minmax(0,1fr))]" style={{ height: HOUR_PX * 24 }}>
          <div className="relative">
            {HOURS.map((h) => (
              <span
                key={h}
                className="absolute right-2 -translate-y-1/2 font-mono text-[10.5px] text-faint tabular"
                style={{ top: h * HOUR_PX }}
              >
                {h > 0 ? hourLabel(h) : ""}
              </span>
            ))}
          </div>
          {days.map((d) => (
            <DayColumn key={d.getTime()} day={d} events={events} now={now} isToday={d.getTime() === today} />
          ))}
        </div>
      </div>
    </div>
  );
}

function DayColumn({ day, events, now, isToday }: { day: Date; events: CalendarEvent[]; now: Date; isToday: boolean }) {
  const placed = useMemo(() => layoutDay(events, day), [events, day]);
  const nowTop = ((now.getTime() - day.getTime()) / DAY_MS) * 24 * HOUR_PX;
  return (
    <div className="relative min-w-0 border-l">
      {HOURS.map((h) => (
        <div key={h} className="absolute inset-x-0 border-t border-hairline" style={{ top: h * HOUR_PX }} />
      ))}
      {placed.map((p) => {
        const e = p.event;
        const short = p.height < 40;
        return (
          <EventPopover key={`${e.source}:${e.calendarId}:${e.eventId}`} event={e}>
            <button
              className="absolute overflow-hidden rounded-[5px] border-l-2 px-1.5 py-0.5 text-left text-[11.5px] leading-tight hover:brightness-110"
              style={{
                top: (p.top / 60) * HOUR_PX,
                height: Math.max((p.height / 60) * HOUR_PX - 1, 14),
                left: `calc(${(p.lane / p.lanes) * 100}% + 2px)`,
                width: `calc(${100 / p.lanes}% - 4px)`,
                borderColor: e.color,
                background: `color-mix(in oklab, ${e.color} 22%, var(--card))`,
              }}
            >
              <span className="block truncate font-medium">
                {e.title}
                {e.source === "calcom" && <span className="ml-1 text-[9.5px] text-muted-foreground">Cal.com</span>}
              </span>
              {!short && <span className="block truncate text-muted-foreground tabular">{fmtTime(e.startAt)}</span>}
            </button>
          </EventPopover>
        );
      })}
      {isToday && (
        <div className="pointer-events-none absolute inset-x-0 z-10 flex items-center" style={{ top: nowTop }}>
          <span className="-ml-1 size-2 rounded-full bg-failed" />
          <span className="h-px flex-1 bg-failed" />
        </div>
      )}
    </div>
  );
}
