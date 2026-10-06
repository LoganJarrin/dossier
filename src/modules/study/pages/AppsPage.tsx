import { api, useStudyApps, useStudyMutation, useToday } from "../api";
import { TimelineTable } from "../components/TimelineTable";
import { CheckRow, H2, StudyPage, Toggle } from "../components/ui";
import { PageCallout, PageRows, usePageText } from "../content/pageText";
import { PlanSectionView, usePlanTitle } from "../content/plan";
import { Pending } from "@/components/dossier/kit";

/** The application calendar and the checklist of things to confirm you have actually done. */
export function AppsPage() {
  const today = useToday();
  const { data, error } = useStudyApps(today);
  const setCheck = useStudyMutation(api.appCheckSet);
  const text = usePageText("apps");
  const validationTitle = usePlanTitle("Validation");
  const appsTitle = usePlanTitle("Applications");
  if (!data) return <Pending error={error} />;

  return (
    <StudyPage title="Applications" description={text.description ?? undefined}>
      <PageRows rows={text.rows} />

      <H2>Timeline</H2>
      <TimelineTable rows={data.timeline} list="apps" />
      <PageCallout text={text.callout ?? null} />

      <H2>Checklist</H2>
      {data.checks.map((c) => (
        <CheckRow key={c.key} checked={c.done} onChange={(on) => setCheck.mutate({ key: c.key, on })} label={c.label} detail={c.detail} />
      ))}

      <Toggle summary={`From the plan · ${validationTitle}`}>
        <PlanSectionView heading="Validation" />
      </Toggle>
      <Toggle summary={`From the plan · ${appsTitle}`}>
        <PlanSectionView heading="Applications" timeline={data.timeline} />
      </Toggle>
    </StudyPage>
  );
}
