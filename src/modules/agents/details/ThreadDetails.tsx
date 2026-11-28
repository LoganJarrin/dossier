import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Info } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/utils";
import { api, type Run, type Thread } from "../api";
import { formatCost, resetTime, shortPath } from "../format";
import { keys, useUsage } from "../hooks";
import { CiBadge } from "../merge/CiBadge";
import type { MergeInfo } from "../merge/api";
import { formatTokens } from "../usage/format";
import { contextUse, totalTurns } from "./context";

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[84px_1fr] items-baseline gap-2 text-[12px]">
      <span className="text-muted-foreground">{label}</span>
      <div className="min-w-0">{children}</div>
    </div>
  );
}

function Meter({ percent }: { percent: number }) {
  const tone = percent >= 90 ? "bg-failed" : percent >= 70 ? "bg-needs" : "bg-done";
  return (
    <div className="mt-1 h-1.5 w-full overflow-hidden rounded-full bg-muted">
      <div className={cn("h-full rounded-full", tone)} style={{ width: `${Math.min(100, Math.max(0, percent))}%` }} />
    </div>
  );
}

function ContextField({ threadId, runs }: { threadId: string; runs: readonly Run[] }) {
  // Keyed under the thread view, so a refresh of the view refreshes it too.
  const q = useQuery({ queryKey: [...keys.thread(threadId), "context"], queryFn: () => api.threadContext(threadId) });
  const lastModel = runs.length ? runs[runs.length - 1].model : null;
  const use = contextUse(q.data ?? null, lastModel);
  if (!use) return <Field label="Context">{q.isLoading ? "…" : "Not known yet"}</Field>;
  return (
    <Field label="Context">
      <span className="tabular">{formatTokens(use.used)} of {formatTokens(use.window)} · {use.percent}%</span>
      <Meter percent={use.percent} />
    </Field>
  );
}

function UsageField() {
  const u = useUsage().data;
  if (!u?.known) return <Field label="Usage limit">Not reported yet</Field>;
  const parts = [u.percent !== null ? `${Math.round(u.percent)}% used` : u.status ?? "known", u.limitType, u.resetsAt ? `resets ${resetTime(u.resetsAt)}` : null];
  return (
    <Field label="Usage limit">
      <span className={cn(u.level === "limited" ? "text-failed" : u.level === "warning" ? "text-needs" : undefined)}>{parts.filter(Boolean).join(" · ")}</span>
      {u.percent !== null && <Meter percent={u.percent} />}
    </Field>
  );
}

function PrField({ merge }: { merge: MergeInfo | null | undefined }) {
  if (!merge) return <Field label="Pull request">None yet</Field>;
  const url = merge.prUrl;
  return (
    <Field label="Pull request">
      <div className="flex flex-wrap items-center gap-2">
        {merge.prNumber !== null && url ? (
          <button className="underline-offset-2 hover:underline" onClick={() => openUrl(url)}>#{merge.prNumber} · {merge.prState}</button>
        ) : (
          <span>{merge.prNumber !== null ? `#${merge.prNumber} · ${merge.prState}` : "No PR, branch CI only"}</span>
        )}
        <CiBadge merge={merge} compact />
      </div>
    </Field>
  );
}

/** The thread header's details popover: context window, cost and turns, usage limit, PR and CI, worktree. Read-only. */
export function ThreadDetails({ thread: t, runs, merge }: { thread: Thread; runs: readonly Run[]; merge: MergeInfo | null | undefined }) {
  const cost = runs.reduce((s, r) => s + (r.costUsd ?? 0), 0);
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button size="sm" variant="ghost" aria-label="Thread details" title="Thread details"><Info /></Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-80 gap-2">
        <p className="micro-label">Thread details</p>
        <ContextField threadId={t.id} runs={runs} />
        <Field label="Spent">
          <span className="tabular">{formatCost(cost)} · {totalTurns(runs)} turns · {runs.length} {runs.length === 1 ? "run" : "runs"}</span>
        </Field>
        <UsageField />
        <PrField merge={merge} />
        <Field label="Worktree">
          <button className="block max-w-full truncate text-left font-mono text-[11px] hover:underline" title={t.worktreePath} onClick={() => api.openInEditor(t.worktreePath)}>
            {shortPath(t.worktreePath)}
          </button>
          <span className="block truncate font-mono text-[11px] text-muted-foreground">{t.branch} ← {t.baseRef}</span>
        </Field>
      </PopoverContent>
    </Popover>
  );
}
