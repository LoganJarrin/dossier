import { Link } from "react-router";
import { cn } from "@/lib/utils";
import { type AgentsBrief, type BriefEvent, type CalendarBrief, type MailBrief, type NewsBrief, type Section, type StudyBrief, type TrainingBrief } from "../api";
import { openExternal } from "@/lib/open";
import { openMessage } from "@/modules/integrations/mail/reader/openMessage";
import { targetFromLine } from "@/modules/integrations/mail/reader/target";
import { Bar, Cell, Dot, fmtIn, fmtTime, Hint, Quiet, SectionState, Stat } from "./parts";

type Props<T> = { section: Section<T>; now: Date; className?: string };

function currentAndNext(events: BriefEvent[], now: Date) {
  const t = now.getTime();
  const current = events.find((e) => new Date(e.startAt).getTime() <= t && new Date(e.endAt).getTime() > t);
  const next = events.find((e) => new Date(e.startAt).getTime() > t);
  return { current, next };
}

function EventRow({ e, now, state }: { e: BriefEvent; now: Date; state: "past" | "current" | "next" | "later" }) {
  const start = new Date(e.startAt).getTime();
  const end = new Date(e.endAt).getTime();
  const countdown =
    state === "current" ? `ends in ${fmtIn(end - now.getTime())}` : state === "next" ? `in ${fmtIn(start - now.getTime())}` : null;
  return (
    <button
      type="button"
      onClick={() => openExternal(e.meetLink ?? e.htmlLink)}
      className={cn(
        "grid w-full grid-cols-[86px_1fr_auto] items-center gap-3 rounded-md px-2 py-1.5 text-left text-[12.5px]",
        "hover:bg-muted/50",
        state === "past" && "text-muted-foreground",
        (state === "current" || state === "next") && "bg-muted/40",
      )}
    >
      <span className="font-mono text-[11.5px] text-muted-foreground tabular">
        {fmtTime(e.startAt)}–{fmtTime(e.endAt)}
      </span>
      <span className="flex min-w-0 items-center gap-2">
        <span className="size-1.5 shrink-0 rounded-full" style={{ background: e.color }} aria-hidden />
        <span className="truncate">{e.title}</span>
        {e.location && <span className="hidden truncate text-muted-foreground lg:inline">· {e.location}</span>}
      </span>
      <span className="flex items-center gap-1.5 text-[11px] text-muted-foreground tabular">
        {state === "current" && <Dot tone="running" />}
        {countdown}
      </span>
    </button>
  );
}

export function CalendarCell({ section, now, className }: Props<CalendarBrief>) {
  const d = section.data;
  const { current, next } = d ? currentAndNext(d.events, now) : { current: undefined, next: undefined };
  const t = now.getTime();
  const total = d ? d.events.length + d.allDay.length : 0;
  return (
    <Cell label="Calendar" meta={d ? total : undefined} to="/calendar" className={className}>
      <SectionState section={section} />
      {d && (
        <>
          {d.allDay.length > 0 && (
            <div className="mb-2 flex flex-wrap gap-1.5">
              {d.allDay.map((e) => (
                <span key={e.key} className="flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11.5px]">
                  <span className="size-1.5 rounded-full" style={{ background: e.color }} aria-hidden />
                  {e.title}
                </span>
              ))}
            </div>
          )}
          {d.events.length === 0 ? (
            <Quiet>{d.allDay.length ? "No timed events today." : "Nothing on the calendar today."}</Quiet>
          ) : (
            <div className="-mx-2">
              {d.events.map((e) => (
                <EventRow
                  key={e.key}
                  e={e}
                  now={now}
                  state={
                    e === current
                      ? "current"
                      : e === next
                        ? "next"
                        : new Date(e.endAt).getTime() <= t
                          ? "past"
                          : "later"
                  }
                />
              ))}
            </div>
          )}
          {section.hint && <div className="mt-2"><Hint text={section.hint} /></div>}
        </>
      )}
    </Cell>
  );
}

/** Study follows the no-guilt rule: neutral tones only, never red. */
export function StudyCell({ section, className }: Props<StudyBrief>) {
  const d = section.data;
  return (
    <Cell label="Study" meta={d && d.total > 0 ? `${d.done}/${d.total}` : undefined} to="/study" className={className}>
      <SectionState section={section} />
      {d && (
        <div className="space-y-2.5">
          <div className="flex items-center gap-2 text-[12.5px]">
            <span className="truncate">{d.label}</span>
            {d.missedSchool && (
              <span className="rounded-full border px-2 py-px text-[11px] text-muted-foreground">Missed school</span>
            )}
          </div>
          {d.total > 0 && <Bar done={d.done} total={d.total} />}
          <ul className="space-y-1">
            {d.blocks.map((b) => (
              <li key={b.key} className="flex items-center gap-2 text-[12px]">
                <Dot tone={b.done ? "done" : "muted"} />
                <span className={cn("truncate", b.done && "text-muted-foreground")}>{b.label}</span>
              </li>
            ))}
          </ul>
          {d.nextTest && (
            <p className="text-[12px] text-muted-foreground">
              Next test: <span className="text-foreground">{d.nextTest.title}</span> · {d.nextTest.course} ·{" "}
              <span className="tabular">
                {d.nextTest.inDays === 0 ? "today" : d.nextTest.inDays === 1 ? "tomorrow" : `in ${d.nextTest.inDays} days`}
              </span>
            </p>
          )}
          {section.hint && <Hint text={section.hint} />}
        </div>
      )}
    </Cell>
  );
}

export function TrainingCell({ section, className }: Props<TrainingBrief>) {
  const d = section.data;
  const rest = d ? d.rest || d.vacation : false;
  return (
    <Cell label="Training" meta={d && !rest ? `${d.setsDone}/${d.setsTotal} sets` : undefined} to="/training/today" className={className}>
      <SectionState section={section} />
      {d && (
        <div className="space-y-2.5">
          <div className="flex items-baseline gap-2 text-[12.5px]">
            <span className="truncate">{d.vacation ? "Vacation" : d.rest ? "Rest day" : d.title}</span>
            {d.tag && !rest && <span className="font-mono text-[11px] text-muted-foreground">{d.tag}</span>}
          </div>
          {!rest && <Bar done={d.setsDone} total={d.setsTotal} />}
          <div className="flex items-center justify-between text-[12px]">
            <span className="text-muted-foreground">Protein</span>
            <span className="tabular">
              {Math.round(d.protein)} <span className="text-muted-foreground">/ {Math.round(d.proteinTarget)} g</span>
            </span>
          </div>
          {d.habits.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {d.habits.map((h) => (
                <span key={h.name} className="flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px]">
                  <Dot tone={h.done ? "done" : "muted"} />
                  <span className={cn(h.skipped && "text-muted-foreground line-through")}>{h.name}</span>
                </span>
              ))}
            </div>
          )}
        </div>
      )}
    </Cell>
  );
}

export function AgentsCell({ section, className }: Props<AgentsBrief>) {
  const d = section.data;
  return (
    <Cell label="Agents" to="/agents" className={className}>
      <SectionState section={section} />
      {d && (
        <div className="space-y-3">
          <div className="grid grid-cols-4 gap-3">
            <Stat value={d.needsYouCount} label="needs you" tone={d.needsYouCount ? "needs" : "muted"} />
            <Stat value={d.reviewCount} label="to review" tone={d.reviewCount ? "done" : "muted"} />
            <Stat value={d.running} label="running" tone={d.running ? "running" : "muted"} />
            <Stat value={d.queued} label="queued" />
          </div>
          {(d.needsYou.length > 0 || d.review.length > 0) && (
            <ul className="space-y-0.5 text-[12.5px]">
              {d.needsYou.map((t) => (
                <li key={t.threadId}>
                  <Link to={`/agents/${t.threadId}`} className="-mx-2 flex items-center gap-2 rounded-md px-2 py-1 hover:bg-muted/50">
                    <Dot tone="needs" />
                    <span className="truncate">{t.title}</span>
                    <span className="ml-auto font-mono text-[11px] text-muted-foreground">{t.repo}</span>
                  </Link>
                </li>
              ))}
              {d.review.map((r) => (
                <li key={r.runId}>
                  <Link to={`/review?run=${r.runId}`} className="-mx-2 flex items-center gap-2 rounded-md px-2 py-1 hover:bg-muted/50">
                    <Dot tone={r.state === "done" ? "done" : r.state === "failed" ? "failed" : "muted"} />
                    <span className="truncate">{r.title}</span>
                    <span className="ml-auto text-[11px] text-muted-foreground">review</span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </Cell>
  );
}

export function MailCell({ section, className }: Props<MailBrief>) {
  const d = section.data;
  return (
    <Cell
      label="Mail"
      meta={d ? `${d.actionCount} need action · ${d.unreadCount} unread` : undefined}
      to="/mail"
      className={className}
    >
      <SectionState section={section} />
      {d &&
        (d.actions.length === 0 ? (
          <Quiet>Nothing in today's digest needs action.</Quiet>
        ) : (
          <ul className="-mx-2 text-[12.5px]">
            {d.actions.map((a, i) => (
              <li key={`${i}:${a.link}`}>
                <button
                  type="button"
                  onClick={() => openMessage(targetFromLine(a))}
                  className="flex w-full items-start gap-2 rounded-md px-2 py-1 text-left hover:bg-muted/50"
                >
                  <Dot tone="needs" className="mt-1.5" />
                  <span className="line-clamp-2">{a.text}</span>
                </button>
              </li>
            ))}
          </ul>
        ))}
    </Cell>
  );
}

export function NewsCell({ section, className }: Props<NewsBrief>) {
  const d = section.data;
  return (
    <Cell label="AI news" meta={d ? d.storyCount : undefined} to="/news" className={className}>
      <SectionState section={section} />
      {d && (
        <button type="button" onClick={() => openExternal(d.url)} className="block text-left" disabled={!d.url}>
          <span className="block text-[13px] font-medium leading-snug">{d.headline}</span>
          <span className="mt-1 line-clamp-2 block text-[12px] leading-relaxed text-muted-foreground">{d.summary}</span>
        </button>
      )}
    </Cell>
  );
}
