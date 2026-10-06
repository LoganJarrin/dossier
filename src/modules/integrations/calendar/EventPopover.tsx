import type { ReactNode } from "react";
import { ExternalLink, Video } from "lucide-react";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Button } from "@/components/ui/button";
import { type CalendarEvent } from "../api";
import { openExternal } from "@/lib/open";
import { Linkified } from "../lib/Linkified";
import { fmtRange } from "../lib/time";

export function SourceMark({ event }: { event: CalendarEvent }) {
  if (event.source !== "calcom") return null;
  return (
    <span className="shrink-0 rounded border px-1 font-mono text-[9.5px] uppercase tracking-wide text-muted-foreground">
      Cal.com
    </span>
  );
}

/** Where the event came from, or null when the calendar name already says it. */
export function sourceLine(event: CalendarEvent): string | null {
  switch (event.source) {
    case "google":
      return event.calendarName.toLowerCase() === event.account.toLowerCase() ? null : `Google · ${event.account}`;
    case "ics":
      return "iCal subscription";
    case "calcom":
      return event.calendarName.toLowerCase().includes("cal.com") ? null : "Cal.com booking";
  }
}

const EVENT_TYPES: Record<string, string> = {
  outOfOffice: "Out of office",
  focusTime: "Focus time",
  workingLocation: "Working location",
  birthday: "Birthday",
  fromGmail: "From Gmail",
};

/** A key/value row: fixed label column, value wraps instead of truncating. */
function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="micro-label pt-px leading-[18px]">{label}</dt>
      <dd className="min-w-0 leading-[18px] text-foreground/90 [overflow-wrap:anywhere]">{children}</dd>
    </>
  );
}

/** Click an event to see details, join the call or open it at the source. */
export function EventPopover({ event, children }: { event: CalendarEvent; children: ReactNode }) {
  const date = new Date(event.startAt).toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
  });
  const source = sourceLine(event);
  const type = event.eventType ? EVENT_TYPES[event.eventType] : undefined;
  const description = event.description?.trim();
  return (
    <Popover>
      <PopoverTrigger asChild>{children}</PopoverTrigger>
      <PopoverContent align="start" className="w-[340px] gap-0 p-0">
        <header className="flex items-start gap-2.5 border-b px-4 pt-3.5 pb-3">
          <div className="min-w-0 flex-1">
            <p className="text-[13.5px] font-medium leading-snug selectable [overflow-wrap:anywhere]">{event.title}</p>
            <p className="mt-0.5 text-[12px] text-muted-foreground tabular">
              {date} · {fmtRange(event)}
            </p>
          </div>
          <SourceMark event={event} />
        </header>
        <dl className="grid grid-cols-[76px_minmax(0,1fr)] gap-x-3 gap-y-2.5 px-4 py-3 text-[12.5px]">
          <Row label="Calendar">
            <span className="flex items-start gap-2">
              <span className="mt-[5px] size-2 shrink-0 rounded-full" style={{ background: event.color }} />
              <span className="min-w-0">
                <span className="block">{event.calendarName}</span>
                {source && <span className="block text-[12px] text-muted-foreground">{source}</span>}
                {event.alsoIn && (
                  <span className="block text-[12px] text-muted-foreground">Also in {event.alsoIn.join(", ")}</span>
                )}
              </span>
            </span>
          </Row>
          {type && <Row label="Type">{type}</Row>}
          {event.location && (
            <Row label="Where">
              <span className="selectable">
                <Linkified text={event.location} />
              </span>
            </Row>
          )}
          {event.attendees > 0 && (
            <Row label="Guests">
              <span className="tabular">{event.attendees}</span>
            </Row>
          )}
          {description && (
            <Row label="Notes">
              <div className="max-h-40 overflow-y-auto pr-1 whitespace-pre-wrap text-muted-foreground selectable">
                <Linkified text={description} />
              </div>
            </Row>
          )}
        </dl>
        {(event.meetLink || event.htmlLink) && (
          <footer className="flex flex-wrap gap-2 border-t px-4 py-3">
            {event.meetLink && (
              <Button size="sm" onClick={() => openExternal(event.meetLink)}>
                <Video /> Join
              </Button>
            )}
            {event.htmlLink && (
              <Button size="sm" variant="outline" onClick={() => openExternal(event.htmlLink)}>
                <ExternalLink /> {event.source === "calcom" ? "Open in Cal.com" : "Open in Google"}
              </Button>
            )}
          </footer>
        )}
      </PopoverContent>
    </Popover>
  );
}
