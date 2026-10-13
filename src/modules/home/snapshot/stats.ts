import type { Thread } from "@/modules/agents/api";
import { isActive } from "@/modules/agents/format";
import type { Brief } from "../api";
import type { AssignmentsWeek } from "./assignments";

export type AreaId = "study" | "training" | "assignments" | "agents";

/** One segment of the progress bar and its stat card. */
export type AreaStat = {
  id: AreaId;
  label: string;
  /** CSS colour (a Dossier chart token). */
  color: string;
  done: number;
  total: number;
  /** Small chip text; null shows the percentage. */
  chip: string | null;
  /** False when the source is off, not set up, or has nothing today. */
  available: boolean;
  to: string;
};

export const AREA_COLORS: Record<AreaId, string> = {
  study: "var(--chart-2)",
  training: "var(--chart-1)",
  assignments: "var(--chart-3)",
  agents: "var(--chart-4)",
};

const sameDay = (iso: string, day: string) => {
  const d = new Date(iso);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}` === day;
};

function studyStat(b: Brief | undefined): AreaStat {
  const s = b?.study?.status === "ready" ? b.study.data : null;
  return {
    id: "study",
    label: "Study blocks",
    color: AREA_COLORS.study,
    done: s?.done ?? 0,
    total: s?.total ?? 0,
    chip: s && s.total === 0 ? (s.noSchool ? "Day off" : "None") : null,
    available: !!s,
    to: "/study",
  };
}

function trainingStat(b: Brief | undefined): AreaStat {
  const t = b?.training?.status === "ready" ? b.training.data : null;
  const off = !!t && (t.rest || t.vacation);
  return {
    id: "training",
    label: t && !off ? t.title || "Training" : "Training",
    color: AREA_COLORS.training,
    done: t?.setsDone ?? 0,
    total: t?.setsTotal ?? 0,
    chip: off ? (t?.vacation ? "Vacation" : "Rest") : null,
    available: !!t,
    to: "/training/today",
  };
}

function assignmentsStat(a: AssignmentsWeek): AreaStat {
  return {
    id: "assignments",
    label: "Assignments this week",
    color: AREA_COLORS.assignments,
    done: a.weekDone,
    total: a.weekTotal,
    chip: a.dueToday > a.doneToday ? `${a.dueToday - a.doneToday} due today` : null,
    available: a.available,
    to: "/calendar",
  };
}

/** Threads touched today: finished ones against finished + still going. */
function agentsStat(threads: Thread[] | undefined, day: string): AreaStat {
  const todays = (threads ?? []).filter((t) => !t.archived && sameDay(t.updatedAt, day));
  const done = todays.filter((t) => t.state === "done").length;
  const live = (threads ?? []).filter((t) => !t.archived && isActive(t.state)).length;
  return {
    id: "agents",
    label: "Agent threads",
    color: AREA_COLORS.agents,
    done,
    total: done + live,
    chip: live > 0 ? `${live} running` : null,
    available: threads !== undefined,
    to: "/agents",
  };
}

export function areaStats(
  brief: Brief | undefined,
  assignments: AssignmentsWeek,
  threads: Thread[] | undefined,
  day: string,
): AreaStat[] {
  return [studyStat(brief), trainingStat(brief), assignmentsStat(assignments), agentsStat(threads, day)];
}

export const ratio = (s: AreaStat) => (s.total > 0 ? Math.min(1, s.done / s.total) : 0);

const list = (parts: string[]) => {
  try {
    return new Intl.ListFormat(undefined, { style: "long", type: "conjunction" }).format(parts);
  } catch {
    return parts.join(", ");
  }
};
const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** "Here's your day: 3 study blocks, Legs A and 2 assignments due." */
export function daySentence(b: Brief | undefined, a: AssignmentsWeek): string {
  const parts: string[] = [];
  const s = b?.study?.status === "ready" ? b.study.data : null;
  if (s && s.total > 0) {
    const left = s.total - s.done;
    if (left === s.total) parts.push(count(s.total, "study block"));
    else if (left > 0) parts.push(`${left} of ${s.total} study blocks left`);
    else parts.push("study blocks done");
  }
  const t = b?.training?.status === "ready" ? b.training.data : null;
  if (t) parts.push(t.vacation ? "no training on vacation" : t.rest ? "a rest day" : t.title);
  const open = a.dueToday - a.doneToday;
  if (open > 0) parts.push(`${count(open, "assignment")} due`);
  else if (a.weekTotal > a.weekDone) parts.push(`${count(a.weekTotal - a.weekDone, "assignment")} due this week`);
  const needs = b?.agents?.status === "ready" ? (b.agents.data?.needsYouCount ?? 0) : 0;
  if (needs > 0) parts.push(`${count(needs, "agent")} waiting on you`);
  return parts.length > 0 ? `Here's your day: ${list(parts)}.` : "Here's your day: nothing scheduled yet.";
}
