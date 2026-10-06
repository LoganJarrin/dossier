import { useEffect, useState } from "react";
import { Input } from "@/components/ui/input";
import { api, useStudyMutation, useStudyReviews, useToday, type Review } from "../api";
import { H2, H3, Hint, Row, StudyPage, Tag } from "../components/ui";
import { PlanSectionView } from "../content/plan";
import { Pending } from "@/components/dossier/kit";

type Field = "worked" | "didnt" | "numberMoved" | "priority";

const FIELDS: { key: Field; label: string; short: string }[] = [
  { key: "worked", label: "One thing that worked", short: "worked" },
  { key: "didnt", label: "One thing that didn't", short: "didn't" },
  { key: "numberMoved", label: "One number that moved", short: "number" },
  { key: "priority", label: "Next week's single priority", short: "priority" },
];

/** The Sunday review. Four lines, nothing more; the last six weeks stack underneath. */
export function ReviewPage() {
  const today = useToday();
  const { data, error } = useStudyReviews(today);
  const save = useStudyMutation(api.reviewSet);
  const [draft, setDraft] = useState<Review | null>(null);

  // Re-sync only when the stored text changes, so a background refetch never
  // overwrites what is being typed.
  const c = data?.current;
  useEffect(() => {
    if (c) setDraft(c);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [c?.week, c?.worked, c?.didnt, c?.numberMoved, c?.priority]);

  if (!data || !draft) return <Pending error={error} />;

  const commit = () => {
    const changed = FIELDS.some((f) => draft[f.key].trim() !== data.current[f.key]);
    if (changed) save.mutate({ ...draft, week: data.week });
  };

  return (
    <StudyPage title="Weekly Review" description="Sunday. Four lines, nothing more.">
      <H2 aside={data.week}>This week</H2>
      {FIELDS.map((f, i) => (
        <div key={f.key} className="mb-3">
          <label className="micro-label mb-1 block" htmlFor={`review-${f.key}`}>
            {f.label}
          </label>
          <Input
            id={`review-${f.key}`}
            autoFocus={i === 0}
            maxLength={200}
            value={draft[f.key]}
            onChange={(e) => setDraft({ ...draft, [f.key]: e.target.value })}
            onBlur={commit}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        </div>
      ))}
      <Hint>Direction of movement beats distance from perfect.</Hint>

      {data.past.length > 0 && (
        <>
          <H2>Last {data.past.length} weeks</H2>
          {data.past.map((r) => (
            <Row key={r.week} className="flex-col items-start gap-1">
              <Tag tone="outline">{r.week}</Tag>
              {FIELDS.map((f) =>
                r[f.key] === "" ? null : (
                  <div key={f.key} className="text-[13px]">
                    <span className="mr-2 text-muted-foreground">{f.short}</span>
                    {r[f.key]}
                  </div>
                ),
              )}
            </Row>
          ))}
        </>
      )}

      <H3>Thresholds</H3>
      <PlanSectionView heading="Thresholds" />
    </StudyPage>
  );
}
