import type { HelpAction, HelpRequest_Serialize, HelpStatus } from "@/lib/bindings";
export type { HelpAction, HelpStatus };
/**
 * Pure rules for help request cards (type-only imports, so `node --test` can
 * run it).
 */

export type HelpRequest = HelpRequest_Serialize;

/** Actions approved without a click until the owner changes the setting. */
export const DEFAULT_AUTO: HelpAction[] = ["github_read"];

/** The actions the owner may let Dossier approve, in Settings order. */
export const AUTO_APPROVABLE: { action: HelpAction; label: string; hint: string }[] = [
  { action: "github_read", label: "GitHub reads", hint: "CI runs, failed-step logs, pull requests and checks for the thread's own repository, read-only." },
  { action: "push_branch", label: "Pushing the thread's branch", hint: "git push of the dossier/… branch, never forced and never the default branch." },
  { action: "preview_deploy", label: "Vercel previews", hint: "Push the branch, then wait for Vercel's preview and report its link." },
  { action: "local_preview", label: "Local previews", hint: "Run the repository's dev or start script from the worktree, outside the sandbox. The script is code the agent can edit." },
];

const LABELS: Record<HelpAction, string> = {
  push_branch: "Push branch",
  preview_deploy: "Vercel preview",
  local_preview: "Local preview",
  open_pr: "Open draft PR",
  github_read: "GitHub read",
  question: "Question",
  manual: "Manual step",
};

export function actionLabel(a: HelpAction): string {
  return LABELS[a];
}

export function statusLabel(s: HelpStatus): string {
  switch (s) {
    case "pending":
      return "Waiting for you";
    case "approved":
      return "Approved · waits for the agent's turn to end";
    case "running":
      return "Running…";
    case "done":
      return "Done";
    case "failed":
      return "Failed";
    case "declined":
      return "Declined";
    case "answered":
      return "Answered";
  }
}

export type Tone = "needs" | "running" | "done" | "failed" | "muted";

export function statusTone(s: HelpStatus): Tone {
  if (s === "pending") return "needs";
  if (s === "approved" || s === "running") return "running";
  if (s === "done" || s === "answered") return "done";
  if (s === "failed") return "failed";
  return "muted";
}

/** What the card offers while pending. */
export type CardMode = "approve" | "answer" | "manual" | "none";

export function cardMode(r: Pick<HelpRequest, "action" | "status">): CardMode {
  if (r.status !== "pending") return "none";
  if (r.action === "question") return "answer";
  if (r.action === "manual") return "manual";
  return "approve";
}

/** The parameter worth showing (a GitHub path or run id), if any. */
export function paramSummary(r: Pick<HelpRequest, "action" | "paramsJson">): string | null {
  if (r.action !== "github_read") return null;
  try {
    const p = JSON.parse(r.paramsJson) as { api_path?: string; run_id?: number };
    if (p.api_path) return `gh api ${p.api_path}`;
    if (p.run_id) return `gh run view ${p.run_id} --log-failed`;
  } catch {
    /* fall through */
  }
  return null;
}

/** The stored auto-approve list, keeping only actions that may be automatic. */
export function readAutoList(value: unknown): HelpAction[] {
  if (!Array.isArray(value)) return DEFAULT_AUTO;
  const allowed = new Set(AUTO_APPROVABLE.map((a) => a.action));
  return value.filter((v): v is HelpAction => typeof v === "string" && allowed.has(v as HelpAction));
}

export function toggleAuto(list: HelpAction[], action: HelpAction, on: boolean): HelpAction[] {
  const without = list.filter((a) => a !== action);
  return on ? [...without, action] : without;
}

/** Open requests first (oldest first), then finished ones (newest first). */
export function orderForThread(list: HelpRequest[]): HelpRequest[] {
  const open = list.filter((r) => r.status === "pending" || r.status === "approved" || r.status === "running").sort((a, b) => a.id - b.id);
  const rest = list.filter((r) => !open.includes(r)).sort((a, b) => b.id - a.id);
  return [...open, ...rest];
}
