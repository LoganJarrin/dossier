import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { today } from "@/lib/ipc";
import { commands } from "@/lib/bindings";
import type { PrHit, DomainPattern, UpcomingTest, ReflectionInput } from "@/lib/bindings";
export type { PrHit, DomainPattern, UpcomingTest, ReflectionInput };
import type { RepoWeek_Serialize, AgentsWeek_Serialize, LiftTrend_Serialize, TrainingWeek_Serialize, NoteRef_Serialize, NotesWeek_Serialize, WeekEvent_Serialize, NextWeek_Serialize, Reflection_Serialize, WeekReview_Serialize } from "@/lib/bindings";
export type RepoWeek = RepoWeek_Serialize;
export type AgentsWeek = AgentsWeek_Serialize;
export type LiftTrend = LiftTrend_Serialize;
export type TrainingWeek = TrainingWeek_Serialize;
export type NoteRef = NoteRef_Serialize;
export type NotesWeek = NotesWeek_Serialize;
export type WeekEvent = WeekEvent_Serialize;
export type NextWeek = NextWeek_Serialize;
export type Reflection = Reflection_Serialize;
export type WeekReview = WeekReview_Serialize;

export type BlockGroup = { group: string; name: string; short: string; done: number; planned: number };
export type StudyWeek = {
  groups: BlockGroup[];
  done: number;
  planned: number;
  sat: { math: number; rw: number };
  misses: DomainPattern[];
  missCount: number;
  causes: string[];
  bluebook: { day: string; rw: number | null; math: number | null }[];
  nextTests: UpcomingTest[];
  isoWeek: string;
  review: { worked: string; didnt: string; numberMoved: string; priority: string } | null;
};

// ---- queries ----

export const weekKeys = {
  all: ["home", "week"] as const,
  week: (start: string) => ["home", "week", start] as const,
};

export const useWeek = (weekStart: string) =>
  useQuery({
    queryKey: weekKeys.week(weekStart),
    queryFn: () => commands.homeWeek(weekStart, today()),
    placeholderData: keepPreviousData,
  });

/** Write the reflection into the cached week so the page never refetches everything. */
function useReflectionCache(weekStart: string) {
  const qc = useQueryClient();
  return (reflection: Reflection) =>
    qc.setQueryData<WeekReview>(weekKeys.week(weekStart), (old) => (old ? { ...old, reflection } : old));
}

export function useSaveReflection(weekStart: string) {
  const put = useReflectionCache(weekStart);
  return useMutation({
    mutationFn: (input: ReflectionInput) => commands.homeWeekReflectionSet(weekStart, input),
    onSuccess: put,
  });
}

export function useSummarize(weekStart: string) {
  const put = useReflectionCache(weekStart);
  return useMutation({
    mutationFn: (refresh: boolean) => commands.homeWeekSummarize(weekStart, today(), refresh),
    onSuccess: put,
  });
}
