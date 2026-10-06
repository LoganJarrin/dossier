import { useEffect, useState } from "react";
import { Link, useSearchParams } from "react-router";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { api, useStudyMutation, useStudyToday, useToday, type CalItem } from "../api";
import { DirectionStrip } from "../components/DirectionStrip";
import { TutorLogDialog } from "../components/TutorLogDialog";
import { TutorSessions } from "../components/TutorSessions";
import { WeekGrid } from "../components/WeekGrid";
import { CheckRow, H3, Row, StudyPage, Tag, Toggle } from "../components/ui";
import { formatLong, formatRange, mondayOf } from "../lib/dates";
import { isGoogle, staleLine } from "../lib/schoolCalendar";
import { Pending } from "@/components/dossier/kit";

const isTyping = (t: EventTarget | null) =>
  t instanceof HTMLElement && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName));

/**
 * The default page: the weekday's blocks and one optional line about what broke.
 * It is meant to look almost empty; it only answers "what am I doing right now".
 */
export function TodayPage() {
  const today = useToday();
  const { data, error } = useStudyToday(today);
  const setBlock = useStudyMutation(api.setBlock);
  const setBroke = useStudyMutation(api.setBroke);
  const setAbsent = useStudyMutation(api.setAbsent);
  const [broke, setBrokeDraft] = useState("");
  const [tutorOpen, setTutorOpen] = useState(false);
  const [params, setParams] = useSearchParams();

  // ⌘K "Log tutor session" arrives with ?tutor=1.
  useEffect(() => {
    if (params.get("tutor") === "1") {
      setTutorOpen(true);
      setParams({}, { replace: true });
    }
  }, [params, setParams]);

  useEffect(() => setBrokeDraft(data?.broke ?? ""), [data?.broke]);

  // 1–5 toggle today's blocks, so logging takes a keystroke.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!data || e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return;
      const n = Number(e.key);
      const block = Number.isInteger(n) && n >= 1 && n <= 5 ? data.blocks[n - 1] : undefined;
      if (!block) return;
      e.preventDefault();
      // A second press before the first lands would read the same stale state
      // and send the same toggle, so it waits.
      if (setBlock.isPending) return;
      setBlock.mutate({ day: today, key: block.key, done: !block.done });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [data, today, setBlock]);

  if (!data) return <Pending error={error} />;

  const commitBroke = () => {
    if (broke.trim() !== data.broke) setBroke.mutate({ day: today, broke });
  };

  return (
    <StudyPage
      title={formatLong(today)}
      description={data.label}
      actions={
        <Button size="sm" variant="outline" onClick={() => setTutorOpen(true)}>
          Log tutor session
        </Button>
      }
    >
      <TutorLogDialog day={today} open={tutorOpen} onOpenChange={setTutorOpen} />
      <DirectionStrip strip={data.strip} />

      {data.import?.stale && (
        <p className="mt-4 text-[12.5px] text-muted-foreground">
          {staleLine(data.import)}{" "}
          {!isGoogle(data.import) && (
            <>
              <Link to="/settings" className="underline underline-offset-2 hover:text-foreground">
                Connect your school calendar
              </Link>{" "}
              to see classes again.
            </>
          )}
        </p>
      )}
      {!data.import && (
        <p className="mt-4 text-[12.5px] text-muted-foreground">
          <Link to="/settings" className="underline underline-offset-2 hover:text-foreground">
            Connect your school calendar
          </Link>{" "}
          to see today's classes here.
        </p>
      )}

      {(data.schoolDay || data.items.length > 0) && (
        <>
          <H3>School</H3>
          {data.schoolDay && (
            <CheckRow
              checked={data.absent}
              onChange={(absent) => setAbsent.mutate({ day: today, absent })}
              label="Missed school"
            />
          )}
          {data.items.map((item) => (
            <ItemRow key={item.key} item={item} muted={data.absent && item.source === "google"} />
          ))}
        </>
      )}
      {data.noSchool && <p className="mt-4 text-[13px] text-muted-foreground">No school today.</p>}

      <H3>Blocks</H3>
      {data.blocks.map((b, i) => (
        <CheckRow
          key={b.key}
          checked={b.done}
          onChange={(done) => setBlock.mutate({ day: today, key: b.key, done })}
          label={b.label}
          detail={b.detail}
          hotkey={i < 5 ? String(i + 1) : undefined}
        />
      ))}

      <TutorSessions day={today} />

      <H3>What broke today</H3>
      <Input
        value={broke}
        placeholder="optional, one line"
        aria-label="What broke today"
        maxLength={280}
        onChange={(e) => setBrokeDraft(e.target.value)}
        onBlur={commitBroke}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />

      <Toggle summary="This week">
        <WeekGrid monday={mondayOf(today)} />
      </Toggle>
    </StudyPage>
  );
}

export function ItemRow({ item, muted, action }: { item: CalItem; muted?: boolean; action?: React.ReactNode }) {
  return (
    <Row className={cn(muted && "opacity-50")}>
      <span className="w-[92px] shrink-0 tabular text-[12px] text-muted-foreground">{formatRange(item.start, item.end)}</span>
      <span className="min-w-0 flex-1">
        {item.title}
        {item.test && (
          <span className="ml-2">
            <Tag tone="accent">test</Tag>
          </span>
        )}
      </span>
      {item.detail !== "" && <span className="truncate text-[12px] text-muted-foreground">{item.detail}</span>}
      {action}
    </Row>
  );
}
