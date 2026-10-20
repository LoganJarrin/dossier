import { commands } from "@/lib/bindings";
import { watcherHooks } from "../watcher";
import type { DepPr } from "@/lib/bindings";
export type { DepPr };
import type { DepAlert_Serialize, RepoReport_Serialize, RunSummary_Serialize, RunView_Serialize, DependabotStatus_Serialize } from "@/lib/bindings";
export type DepAlert = DepAlert_Serialize;
export type RepoReport = RepoReport_Serialize;
export type RunSummary = RunSummary_Serialize;
export type RunView = RunView_Serialize;
export type DependabotStatus = DependabotStatus_Serialize;

const watcher = watcherHooks<DependabotStatus>("dependabot", "Dependabot check finished.", {
  status: commands.agentsDependabotStatus,
  checkNow: commands.agentsDependabotCheckNow,
});
export const useDependabotStatus = watcher.useStatus;
export const useDependabotCheckNow = watcher.useCheckNow;

