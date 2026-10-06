import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { api, useStudyBuild, useStudyMutation, useToday } from "../api";
import { CheckRow, DeleteButton, FormRow, H2, Hint, Num, Props, Row, StudyPage, Table, Toggle } from "../components/ui";
import { Empty } from "@/components/dossier/kit";
import { pageRows, usePageText } from "../content/pageText";
import { PlanSectionView, usePlanTitle } from "../content/plan";
import { formatShort } from "../lib/dates";
import { Pending } from "@/components/dossier/kit";

const STATUS = ["not started", "active", "done"] as const;

/**
 * Project milestones, the weekly public build-log, and flight sessions. The build-log
 * box is the highest-value box in the app: a dated public history cannot be
 * manufactured after the fact.
 */
export function BuildPage() {
  const today = useToday();
  const { data, error } = useStudyBuild(today);
  const cycle = useStudyMutation(api.milestoneCycle);
  const post = useStudyMutation(api.buildPostSet);
  const log = useStudyMutation(api.flightLog);
  const remove = useStudyMutation(api.flightDelete);
  const blank = { day: today, tested: "", broke: "" };
  const [flight, setFlight] = useState(blank);
  const text = usePageText("build");
  const planTitle = usePlanTitle("Build");

  if (!data) return <Pending error={error} />;
  const active = data.milestones.find((m) => m.status === 1);

  return (
    <StudyPage title="Build" description={text.description ?? "Milestones, the weekly build-log, and flight sessions."}>
      <Props
        rows={[
          { label: "Active phase", value: active?.label ?? <span className="text-muted-foreground">none marked</span> },
          ...pageRows(text.rows),
          { label: "Posts", value: <Num>{data.postedWeeks.length} weeks posted</Num> },
        ]}
      />

      <H2 aside="click a status to cycle it">Phases</H2>
      {data.milestones.map((m) => (
        <Row key={m.slug}>
          <div className="min-w-0 flex-1">
            <div className={cn("font-medium", m.status === 2 && "text-muted-foreground line-through")}>{m.label}</div>
            <div className="text-[12px] text-muted-foreground">{m.target}</div>
          </div>
          <button
            type="button"
            onClick={() => cycle.mutate(m.slug)}
            title={m.statusChangedAt ? `changed ${formatShort(m.statusChangedAt.slice(0, 10))}` : undefined}
            className={cn(
              "inline-flex h-5 items-center rounded px-1.5 text-[11.5px]",
              m.status === 1 ? "bg-brand/12 text-brand" : m.status === 2 ? "bg-muted text-muted-foreground" : "border text-muted-foreground",
            )}
          >
            {STATUS[Math.min(2, Math.max(0, m.status))]}
          </button>
        </Row>
      ))}

      <H2 aside={data.week}>Weekly build-log</H2>
      <CheckRow
        checked={data.posted}
        onChange={(posted) => post.mutate({ week: data.week, posted })}
        label="Posted this week"
        detail="what worked · what broke · one number · one photo"
      />
      <Hint>The dated public history is half the artifact. It cannot be written later.</Hint>

      <H2>Flight sessions</H2>
      <FormRow
        onSubmit={(e) => {
          e.preventDefault();
          if (flight.tested.trim() !== "") log.mutate(flight, { onSuccess: () => setFlight(blank) });
        }}
      >
        <Input type="date" className="w-[150px]" aria-label="Flight date" value={flight.day} onChange={(e) => setFlight({ ...flight, day: e.target.value })} />
        <Input className="min-w-[160px] flex-1" placeholder="what was tested" aria-label="What was tested" value={flight.tested} onChange={(e) => setFlight({ ...flight, tested: e.target.value })} />
        <Input className="min-w-[140px] flex-1" placeholder="what broke" aria-label="What broke" value={flight.broke} onChange={(e) => setFlight({ ...flight, broke: e.target.value })} />
        <Button type="submit" size="sm">
          Log
        </Button>
      </FormRow>
      {data.flights.length > 0 ? (
        <Table head={["date", "tested", "broke", ""]}>
          {data.flights.map((f) => (
            <tr key={f.id}>
              <td className="w-[80px]">
                <Num>{formatShort(f.day)}</Num>
              </td>
              <td>{f.tested}</td>
              <td className="text-muted-foreground">{f.broke}</td>
              <td className="w-8 text-right">
                <DeleteButton title="Remove flight" onClick={() => remove.mutate(f.id)} />
              </td>
            </tr>
          ))}
        </Table>
      ) : (
        <Empty>{text.empty ?? "No flight sessions logged yet."}</Empty>
      )}

      <Toggle summary={`From the plan · ${planTitle}`}>
        <PlanSectionView heading="Build" timeline={data.windows} />
      </Toggle>
    </StudyPage>
  );
}
