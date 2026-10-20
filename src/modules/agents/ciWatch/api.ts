import { commands } from "@/lib/bindings";
import { watcherHooks } from "../watcher";
import type { RepoResult_Serialize, CheckSummary_Serialize, CheckView_Serialize, SentFailure_Serialize, CiWatchStatus_Serialize } from "@/lib/bindings";
export type RepoResult = RepoResult_Serialize;
export type CheckSummary = CheckSummary_Serialize;
export type CheckView = CheckView_Serialize;
export type SentFailure = SentFailure_Serialize;
export type CiWatchStatus = CiWatchStatus_Serialize;

const watcher = watcherHooks<CiWatchStatus>("ciWatch", "CI check finished.", {
  status: commands.agentsCiWatchStatus,
  checkNow: commands.agentsCiWatchCheckNow,
});
export const ciWatchKeys = watcher.keys;
export const useCiWatchStatus = watcher.useStatus;
export const useCiWatchCheckNow = watcher.useCheckNow;
