import { Link } from "react-router";
import { Cell, Hint, Quiet, SectionState, Stat, fmtTime } from "../brief/parts";
import type { Section } from "../api";
import type { NextWeek, NoteRef, NotesWeek, WeekEvent } from "./api";
import { eventDay, shortDay } from "./dates";
import { TestList } from "./StudyCard";

function PageLinks({ label, pages }: { label: string; pages: NoteRef[] }) {
  if (pages.length === 0) return null;
  return (
    <div className="space-y-1">
      <p className="micro-label">{label}</p>
      {pages.map((p) => (
        <Link key={p.id} to={`/notes/${p.id}`} className="flex items-center gap-2 text-[12.5px] hover:text-foreground">
          <span aria-hidden className="w-4 text-center">
            {p.icon ?? "·"}
          </span>
          <span className="truncate">{p.title}</span>
        </Link>
      ))}
    </div>
  );
}

export function NotesCard({ section, className }: { section: Section<NotesWeek>; className?: string }) {
  const n = section.data;
  return (
    <Cell label="Notes" to="/notes" className={className}>
      <SectionState section={section} />
      {n && (
        <div className="space-y-3">
          <div className="grid grid-cols-2 gap-3">
            <Stat value={n.created} label="pages created" />
            <Stat value={n.edited} label="pages edited" />
          </div>
          {n.created + n.edited === 0 && <Quiet>No pages were written or edited this week.</Quiet>}
          <PageLinks label="Created" pages={n.createdPages} />
          <PageLinks label="Edited" pages={n.editedPages} />
        </div>
      )}
    </Cell>
  );
}

/** Events grouped by local day, in order. */
function byDay(events: WeekEvent[]): [string, WeekEvent[]][] {
  const out = new Map<string, WeekEvent[]>();
  for (const e of events) {
    const day = eventDay(e.startAt, e.allDay ? e.startDay : null);
    out.set(day, [...(out.get(day) ?? []), e]);
  }
  return [...out.entries()].sort(([a], [b]) => a.localeCompare(b));
}

function EventList({ events, total }: { events: WeekEvent[]; total: number }) {
  if (events.length === 0) return <Quiet>No calendar events next week.</Quiet>;
  return (
    <div className="space-y-2">
      {byDay(events).map(([day, list]) => (
        <div key={day}>
          <p className="text-[11px] text-muted-foreground">{shortDay(day)}</p>
          {list.map((e) => (
            <p key={e.key} className="flex items-center gap-2 text-[12.5px]">
              <span aria-hidden className="size-1.5 shrink-0 rounded-full" style={{ backgroundColor: e.color }} />
              <span className="truncate">{e.title}</span>
              <span className="ml-auto text-[11px] text-muted-foreground tabular">
                {e.allDay ? "all day" : fmtTime(e.startAt)}
              </span>
            </p>
          ))}
        </div>
      ))}
      {total > events.length && (
        <Link to="/calendar" className="block text-[11.5px] text-muted-foreground hover:text-foreground">
          {total - events.length} more in Calendar
        </Link>
      )}
    </div>
  );
}

export function NextWeekCard({ section, className }: { section: Section<NextWeek>; className?: string }) {
  const n = section.data;
  return (
    <Cell
      label="Next week"
      meta={n ? `${n.eventCount} events · ${n.tests.length} tests` : undefined}
      to="/calendar"
      className={className}
    >
      <SectionState section={section} />
      {n && (
        <div className="space-y-3">
          <p className="micro-label">Tests</p>
          <TestList tests={n.tests} empty="No tests next week." />
          <p className="micro-label">Calendar</p>
          <EventList events={n.events} total={n.eventCount} />
          {section.hint && <Hint text={section.hint} />}
        </div>
      )}
    </Cell>
  );
}
