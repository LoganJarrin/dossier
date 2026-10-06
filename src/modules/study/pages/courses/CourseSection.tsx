import { useState } from "react";
import { Archive, ArchiveRestore } from "lucide-react";
import { Sparkline } from "@/components/dither-kit";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { api, useStudyMutation, useStudyPlan, type Assessment, type Course, type CoursesView, type ResourceLink } from "../../api";
import { LinkList } from "../../components/LinkList";
import { DeleteButton, FormRow, H2, Hint, Num, Tag, Toggle } from "../../components/ui";
import { Empty } from "@/components/dossier/kit";
import { formatShort } from "../../lib/dates";
import { AlbertPanel, PhysicsPanel } from "./Practice";
import { PageCallout, PageHint } from "../../content/pageText";

export function CourseSection({
  course,
  practice,
  links,
  today,
}: {
  course: Course;
  practice: CoursesView["practice"];
  links: ResourceLink[];
  today: string;
}) {
  const setDeadline = useStudyMutation(api.courseSetDeadline);
  const archive = useStudyMutation(api.courseArchive);
  const remove = useStudyMutation(api.courseDelete);
  const add = useStudyMutation(api.assessmentAdd);
  const blank = { standard: "", score: "", day: today };
  const [draft, setDraft] = useState(blank);
  // The config's practice panels and notes for this course's kind.
  const extras = useStudyPlan().data?.courses.find((c) => course.kind !== null && c.kind === course.kind);

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (draft.standard.trim() === "") return;
    add.mutate({ courseId: course.id, ...draft }, { onSuccess: () => setDraft(blank) });
  };
  const deadline =
    course.deadlineInDays === null
      ? "reassess deadline"
      : course.deadlineInDays >= 0
        ? `${course.deadlineInDays}d to reassess deadline`
        : "deadline passed";
  const teacher = links.find((l) => l.section === "channel");

  return (
    <section className={cn(course.archived && "opacity-70")}>
      <H2
        aside={
          <span className="inline-flex flex-wrap items-center gap-2">
            {course.scores.length >= 2 && (
              <span className="inline-block h-5 w-20" title="score trajectory, oldest to newest">
                <Sparkline data={course.scores} color="blue" variant="dotted" />
              </span>
            )}
            {course.trajectory && <Tag tone={course.trajectory === "improving" ? "accent" : "muted"}>{course.trajectory}</Tag>}
            <Input
              type="date"
              className="h-7 w-[140px] text-[12px]"
              title="Reassessment deadline"
              aria-label={`${course.name} reassessment deadline`}
              value={course.reassessDeadline}
              onChange={(e) => setDeadline.mutate({ id: course.id, date: e.target.value })}
            />
            <span className="tabular text-[11.5px]">{deadline}</span>
            <button
              type="button"
              title={course.archived ? "Restore course" : "Archive course (keeps its evidence)"}
              aria-label={course.archived ? "Restore course" : "Archive course"}
              onClick={() => archive.mutate({ id: course.id, archived: !course.archived })}
              className="grid size-6 place-items-center rounded text-faint hover:bg-muted hover:text-foreground"
            >
              {course.archived ? <ArchiveRestore className="size-3.5" /> : <Archive className="size-3.5" />}
            </button>
            <DeleteButton
              title={`Delete ${course.name} and its assessments`}
              onClick={() => {
                if (window.confirm(`Delete ${course.name} and all of its assessments? Archiving keeps them instead.`)) {
                  remove.mutate(course.id);
                }
              }}
            />
          </span>
        }
      >
        {course.name}
        {course.archived && <span className="ml-2 text-[12px] font-normal text-muted-foreground">archived</span>}
      </H2>

      {!course.archived && (
        <FormRow onSubmit={submit}>
          <Input
            className="min-w-[180px] flex-1"
            placeholder="standard covered"
            aria-label="Standard covered"
            value={draft.standard}
            onChange={(e) => setDraft({ ...draft, standard: e.target.value })}
          />
          <Input
            className="w-[90px]"
            placeholder="score"
            aria-label="Score"
            maxLength={24}
            value={draft.score}
            onChange={(e) => setDraft({ ...draft, score: e.target.value })}
          />
          <Input
            type="date"
            className="w-[150px]"
            aria-label="Assessment date"
            value={draft.day}
            onChange={(e) => setDraft({ ...draft, day: e.target.value })}
          />
          <Button type="submit" size="sm">
            Add
          </Button>
        </FormRow>
      )}

      {course.assessments.length > 0 ? (
        course.assessments.map((a) => <AssessmentRow key={a.id} a={a} />)
      ) : (
        <Empty>No assessments yet.</Empty>
      )}
      <Hint>Recent evidence is deliberately brighter. No averaging.</Hint>

      {!course.archived && extras?.albert && <AlbertPanel units={practice.albert} />}
      {!course.archived && extras?.weeklySheet && <PhysicsPanel practice={practice} />}
      {!course.archived && extras?.hint && <PageHint text={extras.hint} />}
      {!course.archived && extras?.callout && <PageCallout text={extras.callout} />}
      {links.length > 0 && (
        <Toggle summary={`Review · ${teacher?.label ?? "links"}`}>
          <LinkList links={links.filter((l) => l.section === "primary" || l.section === "unit")} />
        </Toggle>
      )}
    </section>
  );
}

function AssessmentRow({ a }: { a: Assessment }) {
  const flags = useStudyMutation(api.assessmentFlags);
  const remove = useStudyMutation(api.assessmentDelete);
  return (
    <div className="flex items-center gap-3 border-b border-hairline py-2 text-[13px] last:border-b-0" style={{ opacity: a.opacity }}>
      <div className="min-w-0 flex-1">
        <span className="font-medium">{a.standard}</span>{" "}
        <Num className="text-[11.5px] text-muted-foreground">· {formatShort(a.day)}</Num>
      </div>
      {a.reassessed && <Tag>reassessed</Tag>}
      <Num className="font-medium">{a.score}</Num>
      <Button
        size="xs"
        variant={a.reassessed ? "secondary" : "ghost"}
        title="Mark reassessed"
        onClick={() => flags.mutate({ id: a.id, reassessed: !a.reassessed })}
      >
        re?
      </Button>
      <DeleteButton title="Remove assessment" onClick={() => remove.mutate(a.id)} />
    </div>
  );
}
