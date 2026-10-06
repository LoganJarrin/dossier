import { useMemo } from "react";
import { Link } from "react-router";
import { CalendarDays, Mail, Newspaper } from "lucide-react";
import { Empty, Widget } from "@/components/dossier/Widget";
import { today } from "@/lib/ipc";
import { useBriefing, useEvents, useMailDigest } from "./api";
import { AgendaRow, nextEvent } from "./calendar/AgendaView";
import { openMessage } from "./mail/reader/openMessage";
import { targetFromLine } from "./mail/reader/target";
import { addDays, iso, onDay, startOfDay } from "./lib/time";
import { dedupeEvents } from "./lib/dedupe";
import { useNow } from "@/lib/hooks";

function SettingsLink({ children }: { children: string }) {
  return (
    <Link to="/settings" className="text-foreground underline underline-offset-4">
      {children}
    </Link>
  );
}

function More({ to }: { to: string }) {
  return (
    <Link to={to} className="text-[11.5px] text-muted-foreground hover:text-foreground">
      Open
    </Link>
  );
}

export function TodayWidget() {
  const now = useNow(30_000);
  const day = startOfDay(now);
  const dayKey = day.getTime();
  const [from, to] = useMemo(() => {
    const d = new Date(dayKey);
    return [iso(d), iso(addDays(d, 1))];
  }, [dayKey]);
  const events = useEvents(from, to);
  const list = dedupeEvents(events.data ?? []).filter((e) => onDay(e, day));
  const upcoming = list.filter((e) => e.allDay || new Date(e.endAt) > now).slice(0, 6);
  const next = nextEvent(list, now);

  return (
    <Widget title="Today" icon={CalendarDays} count={list.length || undefined} action={<More to="/calendar" />}>
      {events.isSuccess && list.length === 0 ? (
        <Empty>
          Nothing on the calendar today. Connect Google or Cal.com in <SettingsLink>Settings</SettingsLink> if you
          expected events here.
        </Empty>
      ) : upcoming.length === 0 && list.length > 0 ? (
        <Empty>That was the last event today.</Empty>
      ) : (
        <div className="-mx-2">
          {upcoming.map((e) => (
            <AgendaRow key={`${e.source}:${e.calendarId}:${e.eventId}`} event={e} now={now} highlight={e === next} />
          ))}
        </div>
      )}
    </Widget>
  );
}

export function MailDigestWidget() {
  const digest = useMailDigest(today());
  const actions = digest.data?.data.sections.find((s) => s.key === "action")?.items ?? [];

  return (
    <Widget title="Mail digest" icon={Mail} count={actions.length || undefined} action={<More to="/mail" />}>
      {!digest.data ? (
        <Empty>
          No digest yet. Connect a Google account in <SettingsLink>Settings</SettingsLink>, and a digest is written each
          morning at 7:00.
        </Empty>
      ) : actions.length === 0 ? (
        <Empty>Nothing in your unread mail needs action.</Empty>
      ) : (
        <ul className="-mx-2">
          {actions.slice(0, 5).map((l) => (
            <li key={`${l.account}:${l.threadId}`}>
              <button
                onClick={() => openMessage(targetFromLine(l))}
                className="flex w-full items-baseline gap-2 rounded-md px-2 py-1 text-left text-[13px] hover:bg-accent"
              >
                <span className="mt-1 size-1.5 shrink-0 rounded-full bg-needs" />
                <span className="line-clamp-2">{l.text}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </Widget>
  );
}

export function BriefingWidget() {
  const briefing = useBriefing(today());
  const items = briefing.data?.data.items ?? [];

  return (
    <Widget title="AI briefing" icon={Newspaper} count={items.length || undefined} action={<More to="/news" />}>
      {items.length === 0 ? (
        <Empty>
          No briefing yet. It is written each morning at 7:00 from the AI news sources listed in{" "}
          <SettingsLink>Settings</SettingsLink>, or you can generate one from the AI news page.
        </Empty>
      ) : (
        <ol className="grid gap-3 md:grid-cols-3">
          {items.slice(0, 3).map((it, i) => (
            <li key={i} className="rounded-md border bg-background/40 p-3">
              <Link to="/news" className="block text-[13px] font-medium leading-snug hover:underline">
                {it.headline}
              </Link>
              <p className="mt-1 line-clamp-3 text-[12px] text-muted-foreground">{it.summary}</p>
              <p className="mt-1.5 truncate text-[11px] text-faint">{it.sources.map((s) => s.name).join(" · ")}</p>
            </li>
          ))}
        </ol>
      )}
    </Widget>
  );
}
