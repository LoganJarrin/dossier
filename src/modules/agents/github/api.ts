import { commands } from "@/lib/bindings";

// Types mirror src-tauri/src/modules/agents/{issues,work_on_pr}.rs, read off
// the commands so they hold whatever names specta gives them.
export type Issue = Awaited<ReturnType<typeof commands.agentsIssuesList>>[number];
export type IssueStartInput = Parameters<typeof commands.agentsThreadStartFromIssue>[0];
export type PrStartInput = Parameters<typeof commands.agentsThreadStartOnPr>[0];

export const githubApi = {
  issues: (repoId: number) => commands.agentsIssuesList(repoId),
  startFromIssue: (input: IssueStartInput) => commands.agentsThreadStartFromIssue(input),
  startOnPr: (input: PrStartInput) => commands.agentsThreadStartOnPr(input),
};
