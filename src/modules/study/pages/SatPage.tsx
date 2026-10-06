import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import { Undo2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { api, useStudyMutation, useStudyPlan, useStudySat, useToday, type SatSection } from "../api";
import { TimelineTable } from "../components/TimelineTable";
import { H2, Meter, Num, Props, StudyPage, Tag, Toggle } from "../components/ui";
import { PageHint, pageRows, usePageText } from "../content/pageText";
import { PlanSectionView, usePlanTitle } from "../content/plan";
import { BluebookLog } from "./sat/BluebookLog";
import { ErrorLog, PatternView } from "./sat/ErrorLog";
import { VolumeChart } from "./sat/SatCharts";
import { Pending } from "@/components/dossier/kit";

const BUMP_STEPS = [1, 10, 40] as const;
const SECTION_LABEL: Record<SatSection, string> = { math: "Math", rw: "R&W" };

const isTyping = (t: EventTarget | null) =>
  t instanceof HTMLElement && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName));

/** Volume, the SAT calendar, Bluebook calibration, and the error log. */
export function SatPage() {
  const today = useToday();
  const [weeks, setWeeks] = useState<number | null>(null);
  const { data, error } = useStudySat(today, weeks);
  const scoreTarget = useStudyPlan().data?.satScoreTarget ?? null;
  const text = usePageText("sat");
  const planTitle = usePlanTitle("SAT");
  const bump = useStudyMutation(api.satBump);
  const undo = useStudyMutation(() => api.satUndo());
  const domainRef = useRef<HTMLSelectElement>(null);
  const [params, setParams] = useSearchParams();

  // `e` jumps to the error log's domain select; ⌘K "Log SAT miss" arrives with ?log=1.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "e" || e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return;
      e.preventDefault();
      domainRef.current?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  useEffect(() => {
    if (data && params.get("log") === "1") {
      domainRef.current?.focus();
      domainRef.current?.scrollIntoView({ block: "center" });
      setParams({}, { replace: true });
    }
  }, [data, params, setParams]);

  if (!data) return <Pending error={error} />;

  const last = data.lastBump;
  return (
    <StudyPage title="SAT" description={text.description ?? `${data.target.toLocaleString()} questions, every miss logged.`}>
      <Props
        rows={
          text.rows.length > 0
            ? pageRows(text.rows)
            : [
                ...(scoreTarget !== null ? [{ label: "Target", value: <Tag tone="accent">{scoreTarget}</Tag> }] : []),
                { label: "Volume", value: `${data.target.toLocaleString()} questions` },
                { label: "Sources", value: "Khan Academy · College Board Question Bank · Bluebook" },
              ]
        }
      />

      <H2 aside={data.mathShare !== null ? `math share ${data.mathShare}%` : undefined}>Question volume</H2>
      <div className="flex items-baseline gap-2">
        <span className="tabular text-[32px] font-light tracking-tight text-brand">{data.counts.total.toLocaleString()}</span>
        <span className="tabular text-[13px] text-muted-foreground">/ {data.target.toLocaleString()}</span>
      </div>
      <Meter fraction={data.progress} className="mt-2 mb-4 max-w-[320px]" />
      {(["math", "rw"] as const).map((section) => (
        <div key={section} className="flex items-center gap-2 py-1">
          <span className="w-12 text-[12.5px] text-muted-foreground">{SECTION_LABEL[section]}</span>
          <Num className="w-14 text-[13px] font-medium">{data.counts[section]}</Num>
          {BUMP_STEPS.map((step) => (
            <Button key={step} size="sm" variant="outline" onClick={() => bump.mutate({ day: today, section, delta: step })}>
              +{step}
            </Button>
          ))}
        </div>
      ))}
      <div className="mt-2 flex items-center gap-3">
        <Button size="sm" variant="ghost" disabled={!last || undo.isPending} onClick={() => undo.mutate(undefined)}>
          <Undo2 /> Undo
        </Button>
        {last && (
          <span className="text-[12px] text-muted-foreground">
            last: {last.delta > 0 ? "+" : ""}
            {last.delta} {SECTION_LABEL[last.section]} · undo steps back through every bump
          </span>
        )}
      </div>
      <div className="mt-5">
        <VolumeChart weekly={data.weekly} pace={data.pacePerWeek} />
      </div>
      <PageHint
        text={text.hint ?? null}
        fallback={`The plan's pace is ${data.pacePerWeek.toLocaleString()} questions a week. Fewer questions with a log beat more without one.`}
      />

      <H2>Calendar</H2>
      <TimelineTable rows={data.calendar} list="sat" />

      <BluebookLog data={data} today={today} />
      <ErrorLog data={data} today={today} domainRef={domainRef} />
      <PatternView data={data} weeks={weeks} onWeeks={setWeeks} />

      <Toggle summary={`From the plan · ${planTitle}`}>
        <PlanSectionView heading="SAT" timeline={data.calendar} />
      </Toggle>
    </StudyPage>
  );
}
