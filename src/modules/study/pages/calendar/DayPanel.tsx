import { TimeInput12 } from "@/components/dossier/TimeInput12";
import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, useStudyMutation, type DayItems } from "../../api";
import { CheckRow, DeleteButton, FormRow, H2, selectClass } from "../../components/ui";
import { Empty } from "@/components/dossier/kit";
import { formatLong } from "../../lib/dates";
import { ItemRow } from "../TodayPage";

/** One day: every item as it is, the missed-school box, and a line to add something. */
export function DayPanel({ day, items, classTitles }: { day: string; items: DayItems | undefined; classTitles: string[] }) {
  const remove = useStudyMutation(api.calendarRemove);
  const setAbsent = useStudyMutation(api.setAbsent);
  const absent = items?.absent ?? false;

  return (
    <section>
      <H2>{formatLong(day)}</H2>
      {(items?.school || absent) && (
        <CheckRow checked={absent} onChange={(next) => setAbsent.mutate({ day, absent: next })} label="Missed school" />
      )}
      {!items || items.items.length === 0 ? (
        <Empty>Nothing.</Empty>
      ) : (
        items.items.map((item) => (
          <ItemRow
            key={item.key}
            item={item}
            muted={absent && item.source === "google"}
            action={
              item.eventId !== null ? (
                <DeleteButton title={`Remove ${item.title}`} onClick={() => remove.mutate(item.eventId as number)} />
              ) : undefined
            }
          />
        ))
      )}
      <AddForm day={day} classTitles={classTitles} />
    </section>
  );
}

const BLANK = { title: "", kind: "test", className: "", start: "", end: "" };

/** A test for a tracked course becomes that course's assessment, so it shows on Courses too. */
function AddForm({ day, classTitles }: { day: string; classTitles: string[] }) {
  const [draft, setDraft] = useState(BLANK);
  const add = useStudyMutation(api.calendarAdd);
  const set = (patch: Partial<typeof BLANK>) => setDraft((d) => ({ ...d, ...patch }));

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (draft.title.trim() === "") return;
    add.mutate(
      { day, ...draft },
      {
        onSuccess: (r) => {
          if (r.storedAs === "assessment") toast(`Filed under ${r.course} as an assessment.`);
          setDraft(BLANK);
        },
      },
    );
  };

  return (
    <FormRow onSubmit={submit}>
      <Input
        className="min-w-[180px] flex-1"
        placeholder="Add to this day…"
        aria-label="Title"
        value={draft.title}
        onChange={(e) => set({ title: e.target.value })}
      />
      <select className={selectClass} aria-label="Type" value={draft.kind} onChange={(e) => set({ kind: e.target.value })}>
        <option value="test">Test</option>
        <option value="event">Event</option>
      </select>
      <select
        className={selectClass}
        aria-label="Class"
        value={draft.className}
        onChange={(e) => set({ className: e.target.value })}
      >
        <option value="">No class</option>
        {classTitles.map((t) => (
          <option key={t}>{t}</option>
        ))}
      </select>
      <TimeInput12 aria-label="Start" value={draft.start} onChange={(v) => set({ start: v })} />
      <TimeInput12 aria-label="End" value={draft.end} onChange={(v) => set({ end: v })} />
      <Button type="submit" size="sm">
        Add
      </Button>
    </FormRow>
  );
}
