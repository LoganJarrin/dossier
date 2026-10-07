import { commands, events } from "@/lib/bindings";
import type { PayloadOf } from "@/lib/ipc";
import type { AgentBrief, NotchLayout, RepoChoice } from "@/lib/bindings";
export type { AgentBrief, NotchLayout, RepoChoice };
import type { EventBrief_Serialize, Snapshot_Serialize, AmbientSettings_Serialize, Candidate_Serialize, SubmitResult_Serialize, SubmitInput_Deserialize } from "@/lib/bindings";
export type EventBrief = EventBrief_Serialize;
export type Snapshot = Snapshot_Serialize;
export type AmbientSettings = AmbientSettings_Serialize;
export type Candidate = Candidate_Serialize;
export type SubmitResult = SubmitResult_Serialize;
export type SubmitInput = SubmitInput_Deserialize;

export type CaptureMode = "note" | "agent" | "workout";

/** A mail automation sent work to an agent thread (agents::mail_auto). */
export type AutomationFired = PayloadOf<typeof events.agentsAutomation>;

export const ambientApi = {
  snapshot: () => commands.ambientSnapshot(),
  notchLayout: () => commands.ambientNotchLayout(),
  settings: () => commands.ambientSettings(),
  setNotchEnabled: (enabled: boolean) => commands.ambientSetNotchEnabled(enabled),
  setShortcut: (shortcut: string) => commands.ambientSetShortcut(shortcut),
  openThread: (threadId: string) => commands.ambientOpenThread(threadId),
  openMain: () => commands.ambientOpenMain(),
  openEvent: () => commands.ambientOpenEvent(),
  notchRelease: () => commands.ambientNotchRelease(),
  captureHide: () => commands.ambientCaptureHide(),
  captureResize: (height: number) => commands.ambientCaptureResize(height),
  captureRepos: () => commands.ambientCaptureRepos(),
  captureSubmit: (input: SubmitInput) => commands.ambientCaptureSubmit(input),
};

/** The mode a typed line goes to, matching capture.rs `parse_mode`. */
export function typedMode(text: string): CaptureMode {
  const t = text.trimStart();
  if (t.startsWith(">")) return "agent";
  if (t.startsWith("!")) return "workout";
  return "note";
}

/** "now", "in 25 min", "in 1 h 05 min" — matches tray.rs `relative_label`. */
export function relativeLabel(startAt: string, now = Date.now()): string {
  const start = Date.parse(startAt);
  if (Number.isNaN(start)) return "";
  const mins = Math.floor((start - now) / 60_000);
  if (mins < 1) return "now";
  if (mins < 60) return `in ${mins} min`;
  return `in ${Math.floor(mins / 60)} h ${String(mins % 60).padStart(2, "0")} min`;
}

/** Minutes until `startAt`, or null when it has started or cannot be read. */
export function minutesUntil(startAt: string, now = Date.now()): number | null {
  const start = Date.parse(startAt);
  if (Number.isNaN(start)) return null;
  const mins = Math.ceil((start - now) / 60_000);
  return mins > 0 ? mins : null;
}
