import { useMemo, useState } from "react";
import { useSearchParams } from "react-router";
import { CircleDot, GitPullRequestArrow } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { errorMessage } from "@/lib/ipc";
import { timeAgo } from "@/lib/format";
import { usePullRequests, useRepos } from "../hooks";
import type { Issue } from "../github/api";
import { useIssues, useStartDefaults, useStartFromIssue } from "../github/hooks";
import { WorkOnPrDialog, type PrTarget } from "../github/WorkOnPrDialog";

type Tab = "issues" | "prs";

function IssueRow({ repoId, issue }: { repoId: number; issue: Issue }) {
  const defaults = useStartDefaults(repoId);
  const start = useStartFromIssue();
  return (
    <li className="flex items-center gap-3 border-b border-hairline px-6 py-2 text-[12.5px]">
      <span className="shrink-0 font-mono text-[11.5px] text-muted-foreground tabular">#{issue.number}</span>
      <span className="min-w-0 flex-1 truncate" title={issue.body.slice(0, 400)}>{issue.title}</span>
      {issue.labels.slice(0, 3).map((l) => <span key={l} className="hidden shrink-0 rounded border px-1 text-[10.5px] text-muted-foreground sm:inline">{l}</span>)}
      <Button
        size="sm"
        variant="outline"
        disabled={start.isPending}
        onClick={() => start.mutate({ repoId, number: issue.number, model: defaults.model, permissionMode: defaults.permissionMode, effort: null })}
        title={`Start a thread with "Fix #${issue.number}: ${issue.title}"`}
      >
        <CircleDot />{start.isPending ? "Starting…" : "Start thread"}
      </Button>
    </li>
  );
}

function IssuesList({ repoId }: { repoId: number }) {
  const issues = useIssues(repoId);
  if (issues.isError) return <p className="px-6 py-6 text-[12.5px] text-muted-foreground">{errorMessage(issues.error)}</p>;
  if (issues.isPending) return <p className="px-6 py-6 text-[12.5px] text-muted-foreground">Asking gh…</p>;
  if ((issues.data ?? []).length === 0) return <p className="px-6 py-6 text-[12.5px] text-muted-foreground">No open issues.</p>;
  return <ul>{issues.data.map((i) => <IssueRow key={i.number} repoId={repoId} issue={i} />)}</ul>;
}

function PrList({ repoId }: { repoId: number }) {
  const prs = usePullRequests();
  const [target, setTarget] = useState<PrTarget | null>(null);
  const list = (prs.data ?? []).filter((p) => p.repoId === repoId);
  if (prs.isError) return <p className="px-6 py-6 text-[12.5px] text-muted-foreground">{errorMessage(prs.error)}</p>;
  if (prs.isPending) return <p className="px-6 py-6 text-[12.5px] text-muted-foreground">Asking gh…</p>;
  if (list.length === 0) return <p className="px-6 py-6 text-[12.5px] text-muted-foreground">No open pull requests.</p>;
  return (
    <>
      <ul>
        {list.map((p) => (
          <li key={p.url} className="flex items-center gap-3 border-b border-hairline px-6 py-2 text-[12.5px]">
            <span className="shrink-0 font-mono text-[11.5px] text-muted-foreground tabular">#{p.number}</span>
            <span className="min-w-0 flex-1 truncate">
              {p.isDraft && <span className="mr-1 text-faint">Draft</span>}
              {p.title}
            </span>
            <span className="hidden shrink-0 font-mono text-[11px] text-muted-foreground sm:inline">{p.headRefName} · {timeAgo(p.updatedAt)}</span>
            <Button size="sm" variant="outline" onClick={() => setTarget({ repoId, number: p.number, title: p.title, headRefName: p.headRefName })}>
              <GitPullRequestArrow />Work on PR
            </Button>
          </li>
        ))}
      </ul>
      <WorkOnPrDialog pr={target} onClose={() => setTarget(null)} />
    </>
  );
}

/** Start a thread from a GitHub issue, or on an existing pull request's branch. */
export function GithubStartPage() {
  const [params, setParams] = useSearchParams();
  const repos = useRepos();
  const tab: Tab = params.get("tab") === "prs" ? "prs" : "issues";
  const githubRepos = useMemo(() => (repos.data ?? []).filter((r) => r.enabled && !!r.remote), [repos.data]);
  const chosen = Number(params.get("repo") ?? 0);
  const repoId = githubRepos.some((r) => r.id === chosen) ? chosen : (githubRepos[0]?.id ?? 0);
  const set = (patch: Record<string, string>) => setParams({ tab, repo: String(repoId), ...patch }, { replace: true });
  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Start from GitHub"
        description="A thread from an open issue, or on an open pull request's branch."
        actions={
          <>
            <div className="flex rounded-md border p-0.5">
              {(["issues", "prs"] as const).map((t) => (
                <Button key={t} size="sm" variant={tab === t ? "secondary" : "ghost"} onClick={() => set({ tab: t })}>
                  {t === "issues" ? "Issues" : "Pull requests"}
                </Button>
              ))}
            </div>
            <Select value={repoId ? String(repoId) : ""} onValueChange={(v) => set({ repo: v })}>
              <SelectTrigger className="w-48"><SelectValue placeholder="Repository" /></SelectTrigger>
              <SelectContent>{githubRepos.map((r) => <SelectItem key={r.id} value={String(r.id)}>{r.name}</SelectItem>)}</SelectContent>
            </Select>
          </>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto pb-10">
        {repoId === 0 ? (
          <p className="px-6 py-6 text-[12.5px] text-muted-foreground">
            {repos.isPending ? "Loading repositories…" : "No enabled repository has a GitHub remote. Set one in Settings → Repositories & agents."}
          </p>
        ) : tab === "issues" ? (
          <IssuesList repoId={repoId} />
        ) : (
          <PrList repoId={repoId} />
        )}
      </div>
    </div>
  );
}
