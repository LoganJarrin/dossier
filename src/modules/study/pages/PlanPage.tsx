import { Fragment } from "react";
import { useStudyContent, useStudyPlan, useToday } from "../api";
import { TimelineTable } from "../components/TimelineTable";
import { WeekGrid } from "../components/WeekGrid";
import { H2, Props, StudyPage, Tag } from "../components/ui";
import { PageCallout, pageRows } from "../content/pageText";
import { PlanBody, placesTimeline, planOutline } from "../content/plan";
import { mondayOf } from "../lib/dates";
import { Pending } from "@/components/dossier/kit";

/**
 * The plan itself: the week, then each `## ` section of the personal config's
 * plan text, numbered, with the Tracker section where the config puts it.
 * Timelines are editable rows; the prose is the plan.
 */
export function PlanPage() {
  const today = useToday();
  const { data, error } = useStudyContent(today);
  const plan = useStudyPlan().data;
  if (!data || !plan) return <Pending error={error} />;
  const page = plan.pages.plan;
  const callouts = new Map(page.sectionCallouts.map(([h, t]) => [h.trim().toLowerCase(), t]));
  const appsPlaced = placesTimeline(plan.markdown, "apps");
  const rows =
    page.rows.length > 0
      ? pageRows(page.rows)
      : plan.satScoreTarget !== null
        ? [{ label: "SAT target", value: <Tag>{plan.satScoreTarget}</Tag> }]
        : [];

  return (
    <StudyPage title="The Plan" description={page.description ?? undefined}>
      {rows.length > 0 && <Props rows={rows} />}

      <H2>I. The week</H2>
      <WeekGrid monday={mondayOf(today)} />

      {planOutline(plan).map((item) =>
        item.kind === "tracker" ? (
          <Fragment key="tracker">
            <H2>{item.title}</H2>
            <p className="text-[13px] leading-relaxed text-muted-foreground">
              The data model behind every other page in this workspace: daily blocks, SAT volume and the error
              log, courses and assessments, build phases and flight sessions, the applications checklist, and the Sunday
              review. It lives in Dossier's local database, and Settings can export all of it as one JSON file.
            </p>
          </Fragment>
        ) : (
          <Fragment key={item.title}>
            <H2>{item.title}</H2>
            <PageCallout text={callouts.get(item.key) ?? null} />
            <PlanBody body={item.body} timeline={data.timeline} />
            {item.key === "applications" && !appsPlaced && (
              <div className="mt-10">
                <TimelineTable rows={data.timeline.filter((r) => r.list === "apps")} list="apps" />
              </div>
            )}
          </Fragment>
        ),
      )}
    </StudyPage>
  );
}
