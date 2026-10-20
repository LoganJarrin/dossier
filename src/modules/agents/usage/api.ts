import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { today } from "@/lib/ipc";
import { commands } from "@/lib/bindings";
import type { ThreadUsage } from "@/lib/bindings";
export type { ThreadUsage };
import type { RepoUsage_Serialize, UsageReport_Serialize } from "@/lib/bindings";
export type RepoUsage = RepoUsage_Serialize;
export type UsageReport = UsageReport_Serialize;

// Types mirror src-tauri/src/modules/agents/usage_report.rs and usage_report_store.rs (camelCase).

export type UsageRange = "week" | "month" | "all";

export const USAGE_RANGES: { id: UsageRange; label: string; previous: string }[] = [
  { id: "week", label: "This week", previous: "last week" },
  { id: "month", label: "30 days", previous: "the 30 days before" },
  { id: "all", label: "All time", previous: "" },
];

export interface UsageTotals {
  runs: number;
  runsStarted: number;
  finished: number;
  failed: number;
  stopped: number;
  runTimeMs: number;
  timedRuns: number;
  turns: number;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheCreationTokens: number;
  /** Input + cache writes + output; cache reads are separate. */
  tokens: number;
  /** API-equivalent estimate from the CLI, not what a subscription is billed. */
  costUsd: number | null;
}

export const usageByRepo = (range: UsageRange, weekStart?: string) =>
  commands.agentsUsageByRepo(range, weekStart ?? null, today());

/** Refetched when a run ends (the agents event bridge invalidates ["agents", "usageByRepo"]) and every 2 minutes. */
export const useUsageByRepo = (range: UsageRange) =>
  useQuery({
    queryKey: ["agents", "usageByRepo", range, today()],
    queryFn: () => usageByRepo(range),
    placeholderData: keepPreviousData,
    refetchInterval: 120_000,
  });
