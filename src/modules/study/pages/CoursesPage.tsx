import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api, useStudyContent, useStudyCourses, useStudyMutation, useToday, type CoursesView } from "../api";
import { FormRow, H2, Row, StudyPage, Tag, Toggle } from "../components/ui";
import { Empty } from "@/components/dossier/kit";
import { PageCallout, PageRows, usePageText } from "../content/pageText";
import { PlanSectionView, usePlanTitle } from "../content/plan";
import { formatShort, relDays } from "../lib/dates";
import { CourseSection } from "./courses/CourseSection";
import { Pending } from "@/components/dossier/kit";

/**
 * Standards-based courses. Nothing here averages anything: a low score from two
 * months ago is a fact about the past, not a number dragging an average down.
 */
export function CoursesPage() {
  const today = useToday();
  const { data, error } = useStudyCourses(today);
  const content = useStudyContent(today).data;
  const addCourse = useStudyMutation(api.courseAdd);
  const [name, setName] = useState("");
  const text = usePageText("courses");
  const planTitle = usePlanTitle("Courses");

  if (!data) return <Pending error={error} />;
  const links = (kind: string | null) => (content?.resources ?? []).filter((l) => l.grp === kind);

  return (
    <StudyPage title="Courses" description={text.description ?? "Assessments, scores and what to practise next."}>
      <PageRows rows={text.rows} />

      <H2 aside="practice before the assessment, not as review">Next {data.windowDays} days</H2>
      <Upcoming data={data} />

      {data.courses.map((c) => (
        <CourseSection key={c.id} course={c} practice={data.practice} links={links(c.kind)} today={today} />
      ))}

      <PageCallout text={text.callout ?? null} fallback="A bad assessment means: log the cause, get help, reassess. Procedure, not verdict." />
      <FormRow
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim() !== "") addCourse.mutate(name, { onSuccess: () => setName("") });
        }}
      >
        <Input className="flex-1" placeholder="add a course…" aria-label="New course name" value={name} onChange={(e) => setName(e.target.value)} />
        <Button type="submit" size="sm" variant="outline">
          Add course
        </Button>
      </FormRow>

      <Toggle summary={`From the plan · ${planTitle}`}>
        <PlanSectionView heading="Courses" />
      </Toggle>
    </StudyPage>
  );
}

function Upcoming({ data }: { data: CoursesView }) {
  const track = useStudyMutation(api.assessmentAdd);
  const flags = useStudyMutation(api.assessmentFlags);
  if (data.untracked.length === 0 && data.upcoming.length === 0) {
    return <Empty>Nothing summative inside two weeks.</Empty>;
  }
  return (
    <div>
      {data.untracked.map((s) => (
        <Row key={s.day + s.title}>
          <div className="min-w-0 flex-1">
            <span className="font-medium">{s.title}</span> <Tag tone="outline">school calendar</Tag>
            <div className="tabular text-[12px] text-muted-foreground">
              {formatShort(s.day)} · {relDays(s.inDays)}
            </div>
          </div>
          {s.courseId !== null && (
            <Button
              size="sm"
              variant="outline"
              onClick={() => track.mutate({ courseId: s.courseId as number, day: s.day, standard: s.title, score: "" })}
            >
              Track in {s.courseName}
            </Button>
          )}
        </Row>
      ))}
      {data.upcoming.map((a) => (
        <Row key={a.id}>
          <div className="min-w-0 flex-1">
            <span className="font-medium">{a.standard}</span> <span className="text-muted-foreground">· {a.courseName}</span>
            <div className="tabular text-[12px] text-muted-foreground">
              {formatShort(a.day)} · {relDays(a.inDays)}
            </div>
          </div>
          <Button
            size="sm"
            variant={a.practiced ? "secondary" : "outline"}
            onClick={() => flags.mutate({ id: a.id, practiced: !a.practiced })}
          >
            {a.practiced ? "practiced" : "read only"}
          </Button>
        </Row>
      ))}
    </div>
  );
}
