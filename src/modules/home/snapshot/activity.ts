import type { RunState, Thread, ThreadState } from "@/modules/agents/api";
import type { MailRule } from "@/modules/agents/mailAuto/api";
import type { TutorSession } from "@/modules/study/api-types";
import type { Assignment } from "./assignments";
import type { Tone } from "./parts";

export type ActivityArea = "Agents" | "Study" | "Assignments" | "Mail";

export type ActivityRow = {
  key: string;
  description: string;
  detail: string | null;
  area: ActivityArea;
  /** Agent rows show the agents StateChip; the rest a tone chip. */
  status: { kind: "agent"; state: ThreadState | RunState } | { kind: "tone"; tone: Tone; label: string };
  at: Date;
  to: string | null;
};

const MAX_ROWS = 10;
const THREAD_ROWS = 5;
const MAIL_WINDOW_MS = 7 * 86_400_000;

function threadRows(threads: Thread[]): ActivityRow[] {
  return threads
    .filter((t) => !t.archived)
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
    .slice(0, THREAD_ROWS)
    .map((t): ActivityRow => ({
      key: `thread:${t.id}`,
      description: t.title,
      detail: t.repoName,
      area: "Agents",
      status: { kind: "agent", state: t.state },
      at: new Date(t.updatedAt),
      to: `/agents/${t.id}`,
    }));
}

function tutorRows(sessions: TutorSession[]): ActivityRow[] {
  return sessions.map((s): ActivityRow => ({
    key: `tutor:${s.id}`,
    description: `Tutor session · ${s.subject}`,
    detail: s.summary[0] ?? null,
    area: "Study",
    status: { kind: "tone", tone: "done", label: "Logged" },
    at: new Date(s.createdAt),
    to: "/study",
  }));
}

function assignmentRows(items: Assignment[], now: Date): ActivityRow[] {
  return items
    .filter((a) => a.done || a.at.getTime() >= now.getTime() - 86_400_000)
    .map((a): ActivityRow => ({
      key: `assignment:${a.key}`,
      description: a.title,
      detail: null,
      area: "Assignments",
      status: a.done
        ? { kind: "tone", tone: "done", label: "Turned in" }
        : a.at < now
          ? { kind: "tone", tone: "failed", label: "Overdue" }
          : { kind: "tone", tone: "needs", label: "Due" },
      at: a.at,
      to: "/calendar",
    }));
}

function mailRows(rules: MailRule[], now: Date): ActivityRow[] {
  return rules
    .filter((r) => r.lastTriggered && now.getTime() - new Date(r.lastTriggered).getTime() < MAIL_WINDOW_MS)
    .map((r): ActivityRow => {
      const thread = r.threads.find((t) => !t.archived) ?? r.threads[0];
      return {
        key: `mail:${r.id}`,
        description: `Mail sent to ${thread?.title ?? r.threadTitle}`,
        detail: r.name,
        area: "Mail",
        status: r.lastError
          ? { kind: "tone", tone: "failed", label: "Error" }
          : { kind: "tone", tone: "done", label: "Sent" },
        at: new Date(r.lastTriggered as string),
        to: thread ? `/agents/${thread.threadId}` : "/settings",
      };
    });
}

/** Everything merged, nearest to now first (past runs and upcoming due dates alike). */
export function buildActivity(
  src: { threads?: Thread[]; tutor?: TutorSession[]; assignments: Assignment[]; rules?: MailRule[] },
  now: Date,
): ActivityRow[] {
  const rows = [
    ...threadRows(src.threads ?? []),
    ...tutorRows(src.tutor ?? []),
    ...assignmentRows(src.assignments, now),
    ...mailRows(src.rules ?? [], now),
  ].filter((r) => !Number.isNaN(r.at.getTime()));
  const distance = (r: ActivityRow) => Math.abs(r.at.getTime() - now.getTime());
  return rows.sort((a, b) => distance(a) - distance(b)).slice(0, MAX_ROWS);
}

/** "5m ago", "yesterday", "in 3h", "Thu". */
export function when(at: Date, now: Date): string {
  const diff = at.getTime() - now.getTime();
  const abs = Math.abs(diff);
  const m = Math.round(abs / 60_000);
  const h = Math.round(abs / 3_600_000);
  const d = Math.round(abs / 86_400_000);
  if (m < 1) return "just now";
  const unit = m < 60 ? `${m}m` : h < 24 ? `${h}h` : d === 1 ? null : `${d}d`;
  if (diff < 0) return unit ? `${unit} ago` : "yesterday";
  if (d >= 2) return at.toLocaleDateString(undefined, { weekday: "short" });
  return unit ? `in ${unit}` : "tomorrow";
}
