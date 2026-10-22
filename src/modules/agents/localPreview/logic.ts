/**
 * Pure rules for Review's "Run locally" row (no imports, so `node --test`
 * can run it). Types mirror src-tauri/src/modules/agents/local_preview/runner.rs.
 */

export type LocalPhase = "idle" | "installing" | "starting" | "running" | "failed" | "stopped";

export interface LocalPreviewStatus {
  threadId: string | null;
  threadTitle: string | null;
  phase: LocalPhase;
  url: string | null;
  port: number | null;
  command: string | null;
  startedAt: string | null;
  error: string | null;
  log: string[];
}

export function isActive(phase: LocalPhase): boolean {
  return phase === "installing" || phase === "starting" || phase === "running";
}

/** What this thread's row shows, given the single global preview. */
export type RowView =
  | { kind: "idle" }
  | { kind: "busy"; label: string }
  | { kind: "running"; url: string }
  | { kind: "ended"; message: string; failed: boolean }
  /** Another thread's preview is running; starting this one stops it. */
  | { kind: "other"; title: string };

export function rowView(s: LocalPreviewStatus | undefined, threadId: string): RowView {
  if (!s || s.phase === "idle" || !s.threadId) return { kind: "idle" };
  if (s.threadId !== threadId) {
    return isActive(s.phase) ? { kind: "other", title: s.threadTitle ?? "another thread" } : { kind: "idle" };
  }
  switch (s.phase) {
    case "installing":
      return { kind: "busy", label: "Installing dependencies…" };
    case "starting":
      return { kind: "busy", label: s.port ? `Starting on port ${s.port}…` : "Starting…" };
    case "running":
      return s.url ? { kind: "running", url: s.url } : { kind: "busy", label: "Starting…" };
    case "failed":
      return { kind: "ended", message: s.error ?? "The local preview failed.", failed: true };
    default:
      return { kind: "ended", message: s.error ?? "Stopped.", failed: false };
  }
}

/** Only plain localhost URLs are opened. */
export function isLocalUrl(url: string): boolean {
  return /^http:\/\/localhost:\d{2,5}$/.test(url);
}
