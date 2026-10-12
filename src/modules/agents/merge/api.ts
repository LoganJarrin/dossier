import { commands } from "@/lib/bindings";
import type { Check, CiState, MergeMethod, RepoMergeSettings } from "@/lib/bindings";
export type { Check, CiState, MergeMethod, RepoMergeSettings };
import type { MergeInfo_Serialize, PrCreateOutcome_Serialize, MergeOutcome_Serialize, RepoSettingsView_Serialize, Handoff_Serialize } from "@/lib/bindings";
export type MergeInfo = MergeInfo_Serialize;
export type PrCreateOutcome = PrCreateOutcome_Serialize;
export type MergeOutcome = MergeOutcome_Serialize;
export type RepoSettingsView = RepoSettingsView_Serialize;
export type Handoff = Handoff_Serialize;

// Types mirror src-tauri/src/modules/agents/{merge_store,pr,handoff,handoff_format}.rs (camelCase).

export type PrState = "none" | "open" | "merged" | "closed";

export const MERGE_METHODS: { id: MergeMethod; label: string }[] = [
  { id: "squash", label: "Squash and merge" },
  { id: "merge", label: "Merge commit" },
  { id: "rebase", label: "Rebase and merge" },
];

export const mergeApi = {
  list: () => commands.agentsMergeList(),
  get: (threadId: string) => commands.agentsMergeGet(threadId),
  refresh: (threadId: string) => commands.agentsCiRefresh(threadId),
  createPr: (threadId: string) => commands.agentsPrCreate(threadId),
  merge: (threadId: string) => commands.agentsPrMerge(threadId),
  sendFailingChecks: (threadId: string) => commands.agentsSendFailingChecks(threadId),
  handoffs: (repoId: number, limit?: number) => commands.agentsHandoffsList(repoId, limit ?? null),
  settings: (repoId: number) => commands.agentsRepoMergeSettingsGet(repoId),
  saveSettings: (repoId: number, input: Omit<RepoMergeSettings, "repoId">) =>
    commands.agentsRepoMergeSettingsSet(repoId, input),
  setPrWatch: (repoId: number, on: boolean) => commands.agentsRepoPrWatchSet(repoId, on),
  commitDraft: (threadId: string) => commands.agentsCommitDraft(threadId),
  commitApply: (threadId: string, message: string) => commands.agentsCommitApply(threadId, message),
  github: (threadId: string) => commands.agentsThreadGithubGet(threadId),
  setAutoMerge: (threadId: string, on: boolean) => commands.agentsAutoMergeSet(threadId, on),
  /** `git push -u origin <branch>` by Dossier; the open PR picks the commits up. */
  push: (threadId: string) => commands.agentsBranchPush(threadId),
};

// Types read off the commands, so they hold whatever names specta gives them.
export type CommitDraft = Awaited<ReturnType<typeof commands.agentsCommitDraft>>;
export type ThreadGithub = Awaited<ReturnType<typeof commands.agentsThreadGithubGet>>;

/** Follow-up asking the agent to commit what it left uncommitted. */
export function commitPrompt(files: string[]): string {
  const list = files.slice(0, 40).map((f) => `- ${f}`).join("\n");
  const more = files.length > 40 ? `\n- …and ${files.length - 40} more` : "";
  return `Please commit all outstanding changes in this worktree with a conventional commit message. These files are uncommitted:\n\n${list}${more}\n\nDo not push. Finish with a one-line summary.`;
}
