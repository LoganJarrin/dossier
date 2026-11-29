import { useEffect, useState } from "react";
import { ChevronRight, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { SETTING_KEYS } from "@/lib/bindings";
import { timeAgo } from "@/lib/format";
import { useSetSetting, useSetting } from "@/lib/settings";
import { cn } from "@/lib/utils";
import type { CleanupEntry, Repo } from "../api";
import { shortPath } from "../format";
import { useRepos } from "../hooks";
import { RepoAvatar } from "../components/StatusDot";
import { useCleanupReport, useRepoLifecycle, useRunCleanup, useSaveRepoLifecycle } from "./hooks";

const DEFAULT_DAYS = 14;

function plural(n: number, one: string) {
  return `${n} ${one}${n === 1 ? "" : "s"}`;
}

/** Why a worktree qualified ("merged", "inactive 20 days"). Mirrors cleanup.rs. */
function removeLabel(r: CleanupEntry["reason"]): string {
  return r.kind === "merged" ? "PR merged" : `inactive ${plural(r.days, "day")}`;
}

/** Why a qualifying worktree stayed. Mirrors cleanup.rs `KeepReason`. */
function keepLabel(k: NonNullable<CleanupEntry["kept"]>): string {
  switch (k.kind) {
    case "busy":
      return "an agent is using it";
    case "uncommitted":
      return "uncommitted changes";
    case "unpushed":
      return `${plural(k.commits, "commit")} not pushed`;
    case "notOnRemote":
      return `branch not on origin (${plural(k.commits, "commit")})`;
    case "notAgentBranch":
      return "not on a dossier/ branch";
    case "outsideWorktrees":
      return "outside ~/worktrees";
    case "mainCheckout":
      return "the main checkout";
    case "gitError":
      return `git error: ${k.message}`;
  }
}

function CleanupDays() {
  const value = useSetting<number>(SETTING_KEYS.agentsWorktreeCleanupDays, DEFAULT_DAYS);
  const set = useSetSetting<number>(SETTING_KEYS.agentsWorktreeCleanupDays);
  return (
    <label className="block text-[12.5px]">
      <span className="micro-label mb-1 block">Remove inactive worktrees after (days)</span>
      <Input
        type="number"
        min={0}
        max={365}
        defaultValue={value}
        key={value}
        className="w-32 tabular"
        onBlur={(e) => {
          const n = Math.round(Number(e.target.value));
          if (!Number.isNaN(n) && n !== value) set.mutate(Math.min(365, Math.max(0, n)));
        }}
      />
      <span className="mt-1 block text-[11.5px] text-muted-foreground">
        Checked daily. 0 turns this rule off; worktrees of settled or archived threads whose PR merged are still removed. A worktree with uncommitted changes or unpushed commits is never removed.
      </span>
    </label>
  );
}

function CleanupReportView() {
  const report = useCleanupReport();
  const run = useRunCleanup();
  const r = report.data;
  return (
    <div className="space-y-2">
      <div className="flex items-center gap-3 text-[12.5px]">
        <Button size="sm" variant="outline" onClick={() => run.mutate()} disabled={run.isPending}>
          {run.isPending && <Loader2 className="animate-spin" />}Clean up now
        </Button>
        <span className="text-muted-foreground">
          {r ? `Last run ${timeAgo(r.ranAt)}: removed ${r.removed.length}, kept ${r.kept.length}.` : "Not run yet."}
        </span>
      </div>
      {r && r.kept.length > 0 && (
        <ul className="divide-y rounded-md border text-[12px]">
          {r.kept.map((k) => (
            <li key={k.path} className="flex items-center gap-3 px-3 py-1.5">
              <div className="min-w-0 flex-1">
                <p className="truncate">{k.threadTitle}</p>
                <p className="truncate font-mono text-[11px] text-muted-foreground">{shortPath(k.path)}</p>
              </div>
              <span className="shrink-0 text-[11.5px] text-muted-foreground">{removeLabel(k.reason)}, kept: {k.kept ? keepLabel(k.kept) : "?"}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function RepoLifecycleRow({ repo }: { repo: Repo }) {
  const [open, setOpen] = useState(false);
  const current = useRepoLifecycle(repo.id);
  const save = useSaveRepoLifecycle();
  const [script, setScript] = useState("");
  const [timeout, setTimeoutSecs] = useState("300");
  const [autoPull, setAutoPull] = useState(false);
  useEffect(() => {
    if (!current.data) return;
    setScript(current.data.settleScript);
    setTimeoutSecs(String(current.data.settleTimeoutSecs));
    setAutoPull(current.data.autoPull);
  }, [current.data]);
  const submit = () =>
    save.mutate({ repoId: repo.id, settleScript: script, settleTimeoutSecs: Number(timeout) || null, autoPull });
  return (
    <li className="py-1.5">
      <button onClick={() => setOpen(!open)} className="flex w-full items-center gap-2 text-left text-[12.5px]">
        <ChevronRight className={cn("size-3 text-faint transition-transform", open && "rotate-90")} />
        <RepoAvatar name={repo.name} size={14} />
        <span>{repo.name}</span>
        <span className="ml-auto text-[11px] text-muted-foreground">
          {[current.data?.settleScript ? "settle script" : null, current.data?.autoPull ? "auto-pull" : null].filter(Boolean).join(" · ")}
        </span>
      </button>
      {open && (
        <form className="mt-2 space-y-3 pl-5" onSubmit={(e) => { e.preventDefault(); submit(); }}>
          <label className="block">
            <span className="micro-label mb-1 block">Settle script</span>
            <Textarea value={script} onChange={(e) => setScript(e.target.value)} placeholder="cargo clean" className="min-h-[44px] font-mono text-[12px]" />
            <span className="mt-1 block text-[11.5px] text-muted-foreground">
              Runs with sh in the thread's worktree when a thread settles (after the Undo window), never for side chats. Output goes to the log.
            </span>
          </label>
          <label className="block">
            <span className="micro-label mb-1 block">Timeout (seconds)</span>
            <Input type="number" min={10} max={3600} value={timeout} onChange={(e) => setTimeoutSecs(e.target.value)} className="w-32 tabular" />
          </label>
          <label className="flex items-start gap-2 text-[12.5px]">
            <Switch checked={autoPull} onCheckedChange={setAutoPull} />
            <span>
              Auto-pull {repo.defaultBranch}
              <span className="block text-[11.5px] text-muted-foreground">
                Before a new worktree, fetch origin/{repo.defaultBranch} and fast-forward {shortPath(repo.path)} when it is clean and on {repo.defaultBranch}. Otherwise the checkout is left alone and the worktree starts from origin/{repo.defaultBranch}.
              </span>
            </span>
          </label>
          <Button type="submit" size="sm" disabled={save.isPending}>Save</Button>
        </form>
      )}
    </li>
  );
}

/** Settings block: worktree cleanup, its last report, and each repo's settle script and auto-pull. */
export function WorktreeLifecycleSettings() {
  const repos = useRepos();
  const list = (repos.data ?? []).filter((r) => r.enabled);
  return (
    <div className="space-y-4">
      <p className="micro-label">Worktree cleanup</p>
      <CleanupDays />
      <CleanupReportView />
      {list.length > 0 && (
        <>
          <p className="micro-label pt-2">Per repository</p>
          <ul className="divide-y">{list.map((r) => <RepoLifecycleRow key={r.id} repo={r} />)}</ul>
        </>
      )}
    </div>
  );
}
