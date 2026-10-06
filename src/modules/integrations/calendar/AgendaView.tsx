import { useMemo } from "react";
import { Video } from "lucide-react";
import { cn } from "@/lib/utils";
import type { CalendarEvent } from "../api";
import { addDays, fmtDayLabel, fmtRange, onDay, relativeStart, startOfDay } from "../lib/time";
import { EventPopover, SourceMark } from "./EventPopover";

export function AgendaRow({ event, now, highlight }: { event: CalendarEvent; now: Date; highlight?: boolean }) {
  const past = !event.allDay && new Date(event.endAt) <= now;
  return (
    <EventPopover event={event}>
      <button
        className={cn(
          "flex w-full items-center gap-3 rounded-md px-2 py-1.5 text-left text-[13px] hover:bg-accent",
          past && "opacity-50",
          highlight && "bg-accent/70",
        )}
      >
        <span className="h-4 w-1 shrink-0 rounded-full" style={{ background: event.color }} />
        <span className="w-32 shrink-0 font-mono text-[11.5px] text-muted-foreground tabular">{fmtRange(event)}</span>
        <span className="min-w-0 flex-1 truncate">{event.title}</span>
        <SourceMark event={event} />
        {event.meetLink && <Video className="size-3.5 shrink-0 text-muted-foreground" />}
        {highlight && <span className="shrink-0 text-[11.5px] text-running">{relativeStart(event, now)}</span>}
      </button>
    </EventPopover>
  );
}

/** The current or next timed event, for highlighting. */
export function nextEvent(events: CalendarEvent[], now: Date): CalendarEvent | undefined {
  return events.find((e) => !e.allDay && new Date(e.endAt) > now);
}

/** Today plus the next 7 days, grouped by day. */
export function AgendaView({ events, now }: { events: CalendarEvent[]; now: Date }) {
  const days = useMemo(() => {
    const first = startOfDay(now);
    return Array.from({ length: 8 }, (_, i) => addDays(first, i)).map((day) => ({
      day,
      items: events.filter((e) => onDay(e, day)).sort((a, b) => Number(b.allDay) - Number(a.allDay)),
    }));
  }, [events, now]);
  const next = nextEvent(events, now);

  return (
    <div className="mx-auto max-w-[820px] space-y-6 px-6 py-6">
      {days.map(({ day, items }) => (
        <section key={day.toISOString()}>
          <h2 className="micro-label mb-1.5 border-b pb-1.5">{fmtDayLabel(day, now)}</h2>
          {items.length === 0 ? (
            <p className="px-2 py-1.5 text-[12.5px] text-faint">Nothing scheduled.</p>
          ) : (
            items.map((e) => (
              <AgendaRow key={`${e.source}:${e.calendarId}:${e.eventId}:${day.getTime()}`} event={e} now={now} highlight={e === next} />
            ))
          )}
        </section>
      ))}
    </div>
  );
}
