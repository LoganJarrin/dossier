import { useSearchParams } from "react-router";
import { ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { errorMessage, today } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { Quiet } from "../brief/parts";
import { useWeek, weekKeys, type WeekReview } from "./api";
import { AgentsCard, TrainingCard } from "./AgentsTraining";
import { isDay, mondayOf, weekLabel } from "./dates";
import { NextWeekCard, NotesCard } from "./NotesNext";
import { ReflectionBox } from "./Reflection";
import { StudyCard } from "./StudyCard";

/** The Monday shown: `?start=` when valid (any day maps to its Monday), else this week. */
function useWeekStart(): [string, (start: string | null) => void] {
  const [params, setParams] = useSearchParams();
  const raw = params.get("start");
  const start = mondayOf(isDay(raw) ? raw : today());
  const go = (next: string | null) => setParams(next ? { start: next } : {}, { replace: false });
  return [start, go];
}

type NavProps = {
  week: WeekReview | undefined;
  go: (start: string | null) => void;
  fetching: boolean;
  refresh: () => void;
};

function Nav({ week, go, fetching, refresh }: NavProps) {
  return (
    <>
      <Button size="icon-sm" variant="ghost" aria-label="Previous week" disabled={!week} onClick={() => week && go(week.prevStart)}>
        <ChevronLeft />
      </Button>
      <Button size="sm" variant="outline" disabled={!week || week.isCurrent} onClick={() => go(null)}>
        This week
      </Button>
      <Button size="icon-sm" variant="ghost" aria-label="Next week" disabled={!week} onClick={() => week && go(week.nextStart)}>
        <ChevronRight />
      </Button>
      <Button size="icon-sm" variant="ghost" aria-label="Refresh" onClick={refresh}>
        <RefreshCw className={cn(fetching && "animate-spin")} />
      </Button>
    </>
  );
}

function Body({ w }: { w: WeekReview }) {
  return (
    <div className="space-y-4">
      {w.isFuture && <Quiet>This week has not started yet, so only plans and the calendar show.</Quiet>}
      <div className="grid grid-cols-1 gap-px overflow-hidden rounded-lg border bg-hairline md:grid-cols-2">
        <TrainingCard section={w.training} className="md:col-span-2" />
        <AgentsCard section={w.agents} />
        <NotesCard section={w.notes} />
        <StudyCard section={w.study} className="md:col-span-2" />
        <NextWeekCard section={w.nextWeek} className="md:col-span-2" />
      </div>
      <div className="overflow-hidden rounded-lg border">
        <ReflectionBox key={w.weekStart} reflection={w.reflection} />
      </div>
    </div>
  );
}

/** `/week`: the Weekly Review across agents, training, study and notes. */
export function WeekPage() {
  const [start, go] = useWeekStart();
  const week = useWeek(start);
  const qc = useQueryClient();
  const w = week.data;
  const label = w ? `${weekLabel(w.weekStart, w.weekEnd)} · ${w.isoWeek}` : undefined;
  return (
    <div className="pb-16">
      <PageHeader
        title="Weekly review"
        description={label}
        actions={
          <Nav
            week={w}
            go={go}
            fetching={week.isFetching}
            refresh={() => qc.invalidateQueries({ queryKey: weekKeys.all })}
          />
        }
      />
      <div className="mx-auto w-full max-w-[1040px] px-6 pt-5">
        {w ? (
          <Body w={w} />
        ) : week.isError ? (
          <Quiet>The weekly review could not be assembled: {errorMessage(week.error)}</Quiet>
        ) : (
          <div className="h-64 animate-pulse rounded-lg bg-muted" />
        )}
      </div>
    </div>
  );
}
