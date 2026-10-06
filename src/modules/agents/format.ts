import type { RunState, ThreadState } from "./api";

export function formatCost(usd: number | null | undefined): string {
  if (usd === null || usd === undefined) return "—";
  if (usd < 0.01) return "<$0.01";
  return `$${usd.toFixed(2)}`;
}

type Tone = "running" | "needs" | "done" | "failed" | "queued" | "idle";

/** Every run state's label and tone; predicates match the backend's `RunState`. */
const STATES: Record<ThreadState, { label: string; tone: Tone }> = {
  queued: { label: "Queued", tone: "queued" },
  starting: { label: "Starting", tone: "running" },
  working: { label: "Working", tone: "running" },
  needs_you: { label: "Needs you", tone: "needs" },
  done: { label: "Done", tone: "done" },
  failed: { label: "Failed", tone: "failed" },
  cancelled: { label: "Stopped", tone: "idle" },
  paused_limit: { label: "Paused · usage", tone: "needs" },
  idle: { label: "Idle", tone: "idle" },
};

const info = (s: ThreadState | RunState) => STATES[s] ?? STATES.idle;

export const stateLabel = (s: ThreadState | RunState) => info(s).label;
export const stateTone = (s: ThreadState | RunState) => info(s).tone;

const DOT: Record<Tone, string> = { running: "bg-running", needs: "bg-needs", done: "bg-done", failed: "bg-failed", queued: "bg-faint", idle: "bg-faint" };

/** Tailwind colour class for a state dot. */
export const stateColor = (s: ThreadState | RunState) => DOT[stateTone(s)];

/** A process is doing work right now. */
export const isRunning = (s: ThreadState | RunState) => stateTone(s) === "running";
/** Holds a child process or will shortly (`RunState::is_live`). */
export const isLive = (s: ThreadState | RunState) => s === "starting" || s === "working" || s === "needs_you";
/** Finished for good (`RunState::is_terminal`). */
export const isTerminal = (s: ThreadState | RunState) => s === "done" || s === "failed" || s === "cancelled";
/** Holds its thread now or later: queued, live or paused (`RunState::is_active`). */
export const isActive = (s: ThreadState | RunState) => s !== "idle" && !isTerminal(s);

export function shortPath(p: string): string {
  return p.replace(/^\/Users\/[^/]+/, "~");
}

/** "4:10pm" today, "Tue 4:10pm" within a week, otherwise "Oct 14 4:10pm". */
export function resetTime(iso: string | null | undefined, now = new Date()): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }).replace(/\s?([AP])M/i, (_, x: string) => `${x.toLowerCase()}m`);
  const sameDay = d.toDateString() === now.toDateString();
  if (sameDay) return time;
  const days = (d.getTime() - now.getTime()) / 86_400_000;
  if (days > 0 && days < 6) return `${d.toLocaleDateString([], { weekday: "short" })} ${time}`;
  return `${d.toLocaleDateString([], { month: "short", day: "numeric" })} ${time}`;
}
