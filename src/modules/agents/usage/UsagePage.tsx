import { useState, type ReactNode } from "react";
import { Link } from "react-router";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { RepoAvatar } from "../components/StatusDot";
import { USAGE_RANGES, useUsageByRepo, type RepoUsage, type UsageRange, type UsageTotals } from "./api";
import { change, dayRange, formatDuration, formatEstimate, formatTokens, type Change } from "./format";
import { UsageBars } from "./UsageBars";

const TREND_TONE: Record<Change["trend"], string> = {
  up: "text-running",
  down: "text-muted-foreground",
  flat: "text-muted-foreground",
  new: "text-running",
  none: "text-muted-foreground",
};

function Delta({ cur, prev }: { cur: number; prev: number | null | undefined }) {
  const c = change(cur, prev);
  if (!c.label) return null;
  return <span className={cn("font-mono text-[11px] tabular", TREND_TONE[c.trend])}>{c.label}</span>;
}

function Stat({ label, value, extra }: { label: string; value: ReactNode; extra?: ReactNode }) {
  return (
    <div className="min-w-0 rounded-lg border bg-card px-4 py-3">
      <p className="micro-label">{label}</p>
      <p className="mt-1.5 text-[22px] font-light leading-none tracking-tight tabular">{value}</p>
      {extra && <div className="mt-1.5 flex items-center gap-1.5 text-[11px] text-muted-foreground">{extra}</div>}
    </div>
  );
}

function Summary({ t, prev, previousLabel }: { t: UsageTotals; prev: UsageTotals | null; previousLabel: string }) {
  const vs = prev && previousLabel ? <span>vs {previousLabel}</span> : null;
  return (
    <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
      <Stat
        label="Agent time"
        value={formatDuration(t.runTimeMs)}
        extra={prev && <><Delta cur={t.runTimeMs} prev={prev.runTimeMs} />{vs}</>}
      />
      <Stat
        label="Tokens"
        value={formatTokens(t.tokens)}
        extra={<>{prev && <Delta cur={t.tokens} prev={prev.tokens} />}<span>{formatTokens(t.cacheReadTokens)} cache reads</span></>}
      />
      <Stat
        label="Runs"
        value={t.runs}
        extra={<span className="tabular">{t.finished} done · {t.failed} failed · {t.stopped} stopped · {t.turns} turns</span>}
      />
      <Stat label="API-equivalent cost" value={formatEstimate(t.costUsd)} extra={<span>estimate, not a bill</span>} />
    </div>
  );
}

const COLS = "grid-cols-[minmax(0,1.4fr)_120px_100px_80px_130px_90px_100px]";

function RepoRow({ r }: { r: RepoUsage }) {
  const u = r.usage;
  return (
    <div className="border-b border-hairline px-6 py-2.5 text-[12.5px]">
      <div className={cn("grid items-center", COLS)}>
        <span className="flex items-center gap-2 truncate font-mono text-[12px]">
          <RepoAvatar name={r.repo} size={12} />
          {r.repo}
        </span>
        <span className="flex items-baseline gap-2 tabular">
          {formatDuration(u.runTimeMs)} <Delta cur={u.runTimeMs} prev={r.prevRunTimeMs} />
        </span>
        <span className="flex items-baseline gap-2 tabular">
          {formatTokens(u.tokens)} <Delta cur={u.tokens} prev={r.prevTokens} />
        </span>
        <span className="tabular text-muted-foreground">{formatTokens(u.cacheReadTokens)}</span>
        <span className="tabular text-muted-foreground">
          {u.runs} <span className="text-faint">·</span> <span className="text-done">{u.finished}</span>/
          <span className="text-failed">{u.failed}</span>/{u.stopped}
        </span>
        <span className="tabular text-muted-foreground">{u.turns}</span>
        <span className="tabular text-muted-foreground">{formatEstimate(u.costUsd)}</span>
      </div>
      {r.busiest.length > 0 && (
        <div className="mt-1 flex flex-wrap gap-x-4 gap-y-0.5 pl-5 text-[11.5px] text-muted-foreground">
          {r.busiest.map((t) => (
            <Link key={t.threadId} to={`/agents/${t.threadId}`} className="max-w-[320px] truncate hover:text-foreground">
              {t.title} <span className="tabular text-faint">· {formatDuration(t.runTimeMs)} · {formatTokens(t.tokens)}</span>
            </Link>
          ))}
        </div>
      )}
    </div>
  );
}

function RepoTable({ repos }: { repos: RepoUsage[] }) {
  return (
    <div className="rounded-lg border bg-card">
      <div className={cn("grid border-b px-6 py-2", COLS)}>
        {["Repository", "Agent time", "Tokens", "Cache reads", "Runs · done/failed/stopped", "Turns", "Est. cost"].map((h) => (
          <span key={h} className="micro-label truncate">{h}</span>
        ))}
      </div>
      {repos.map((r) => (
        <RepoRow key={r.repoId} r={r} />
      ))}
    </div>
  );
}

/** How much each repository used the agents over a week, 30 days or all time. */
export function UsagePage() {
  const [range, setRange] = useState<UsageRange>("week");
  const report = useUsageByRepo(range);
  const r = report.data;
  const meta = USAGE_RANGES.find((x) => x.id === range) ?? USAGE_RANGES[0];
  const previousLabel = r?.previous ? meta.previous : "";
  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Usage"
        description={r ? dayRange(r.from, r.to) : undefined}
        actions={
          <Tabs value={range} onValueChange={(v) => setRange(v as UsageRange)}>
            <TabsList>
              {USAGE_RANGES.map((x) => (
                <TabsTrigger key={x.id} value={x.id}>{x.label}</TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
        }
      />
      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 py-5">
        {report.isError && <p className="text-[13px] text-failed">{errorMessage(report.error)}</p>}
        {report.isPending && <p className="text-[13px] text-muted-foreground">Adding up agent runs…</p>}
        {r && (
          <>
            <Summary t={r.totals} prev={r.previous} previousLabel={previousLabel} />
            {r.repos.length === 0 ? (
              <p className="py-10 text-center text-[13px] text-muted-foreground">No agent runs in this period.</p>
            ) : (
              <>
                <div className="rounded-lg border bg-card px-4 py-3">
                  <p className="micro-label mb-2">Agent time per repository</p>
                  <UsageBars repos={r.repos} previousLabel={previousLabel ? `Before (${previousLabel})` : null} />
                </div>
                <RepoTable repos={r.repos} />
              </>
            )}
            <p className="max-w-3xl text-[12px] leading-relaxed text-muted-foreground">
              Agent time is how long runs worked, as Claude Code measured it. Tokens count input, cache writes and output;
              cache reads are listed apart because they are cheap and very large. Cost is the API-equivalent estimate Claude
              Code reports, which is not what a Claude subscription is billed. Runs from before usage tracking was added have
              no cache figures, and their time is measured from start to finish.
            </p>
          </>
        )}
      </div>
    </div>
  );
}
