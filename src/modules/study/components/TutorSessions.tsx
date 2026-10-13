import { api, useStudyMutation, useTutorSessions } from "../api";
import { DeleteButton, H3, Hint, Row, Tag } from "./ui";

const timeOf = (iso: string) => new Date(iso).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

/** Today's logged tutor sessions. Removing one deletes only the history entry. */
export function TutorSessions({ day }: { day: string }) {
  const { data } = useTutorSessions(day);
  const remove = useStudyMutation(api.tutorSessionDelete);
  if (!data || data.length === 0) return null;

  return (
    <>
      <H3>Tutor sessions</H3>
      {data.map((s) => (
        <Row key={s.id} className="items-start">
          <span className="w-[52px] shrink-0 pt-px tabular text-[12px] text-muted-foreground">{timeOf(s.createdAt)}</span>
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-2">
              {s.subject}
              {s.retryCount > 0 && <Tag>{s.retryCount === 1 ? "1 retry" : `${s.retryCount} retries`}</Tag>}
            </span>
            {s.summary.length > 0 && (
              <span className="mt-0.5 block text-[12px] leading-relaxed text-muted-foreground">{s.summary.join(" ")}</span>
            )}
          </span>
          <DeleteButton title="Remove from history" onClick={() => remove.mutate(s.id)} />
        </Row>
      ))}
      <Hint>
        Removing a session only deletes it from this list. The SAT counts, misses, physics sheet and notes it wrote stay
        where they are.
      </Hint>
    </>
  );
}
