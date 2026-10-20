/**
 * Pure rules for the Review "Preview" row (no imports, so `node --test` can
 * run it). Types mirror src-tauri/src/modules/agents/preview.rs (camelCase).
 */

export type PreviewState = "none" | "not_pushed" | "building" | "ready" | "failed";

export interface PreviewStatus {
  threadId: string;
  available: boolean;
  state: PreviewState;
  url: string | null;
  logUrl: string | null;
  sha: string | null;
  headSha: string | null;
  atHead: boolean;
  pushed: boolean;
  ahead: number;
  environment: string | null;
  builtAt: string | null;
  checkedAt: string;
  reason: string | null;
}

export const POLL_MS = 15_000;
/** After a push, keep polling this long for Vercel to report a deployment. */
export const AFTER_PUSH_MS = 5 * 60_000;

/** Poll interval for the status query, or false to stop. */
export function pollInterval(s: PreviewStatus | undefined, pushedAt: number | null, now: number): number | false {
  if (!s || !s.available) return false;
  if (s.state === "building") return POLL_MS;
  const justPushed = pushedAt !== null && now - pushedAt < AFTER_PUSH_MS;
  if (justPushed && (s.state === "none" || s.state === "not_pushed" || !s.atHead)) return POLL_MS;
  return false;
}

/** A ready preview built from an older commit than the branch's HEAD. */
export function isStale(s: PreviewStatus): boolean {
  return s.state === "ready" && s.sha !== null && s.headSha !== null && !s.atHead;
}

/** Offer the owner a push: the branch is not on GitHub, or has unpushed commits. */
export function canPush(s: PreviewStatus): boolean {
  return s.available && (!s.pushed || s.ahead > 0);
}

/** "4:30 PM" today, "Oct 18, 4:30 PM" otherwise (US 12-hour, local time). */
export function builtLabel(iso: string | null, now: Date): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  // Newer ICU puts a narrow no-break space before AM/PM; keep a plain space.
  const plain = (t: string) => t.replace(/[  ]/g, " ");
  const time = plain(d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit", hour12: true }));
  const sameDay = d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
  if (sameDay) return time;
  const day = plain(d.toLocaleDateString("en-US", { month: "short", day: "numeric" }));
  return `${day}, ${time}`;
}

export function shortSha(sha: string | null): string {
  return sha ? sha.slice(0, 7) : "";
}
