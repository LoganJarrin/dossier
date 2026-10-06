import { useState } from "react";
import { GitPullRequest, GitPullRequestArrow } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Empty, Widget } from "@/components/dossier/Widget";
import { errorMessage } from "@/lib/ipc";
import type { PullRequest } from "../api";

import { usePullRequests } from "../hooks";
import { RepoAvatar } from "../components/StatusDot";
import { timeAgo } from "@/lib/format";
import { WorkOnPrDialog, type PrTarget } from "../github/WorkOnPrDialog";

function Row({ pr, onWork }: { pr: PullRequest; onWork: (t: PrTarget) => void }) {
  return (
    <li className="group flex items-center gap-1">
      <button onClick={() => openUrl(pr.url)} className="flex min-w-0 flex-1 items-center gap-2.5 py-1.5 text-left text-[12.5px] hover:text-foreground">
        <RepoAvatar name={pr.repoName} size={12} />
        <span className="truncate">
          {pr.isDraft && <span className="mr-1 text-faint">Draft</span>}
          {pr.title}
        </span>
        <span className="ml-auto shrink-0 font-mono text-[11px] text-muted-foreground tabular">
          #{pr.number} · {pr.reviewDecision === "APPROVED" ? "approved" : pr.reviewDecision === "CHANGES_REQUESTED" ? "changes" : timeAgo(pr.updatedAt)}
        </span>
      </button>
      <button
        onClick={() => onWork({ repoId: pr.repoId, number: pr.number, title: pr.title, headRefName: pr.headRefName })}
        className="shrink-0 rounded p-1 text-muted-foreground opacity-0 hover:text-foreground focus-visible:opacity-100 group-hover:opacity-100"
        title="Work on this pull request in a new thread"
        aria-label={`Work on pull request #${pr.number}`}
      >
        <GitPullRequestArrow className="size-3.5" />
      </button>
    </li>
  );
}

export function PullRequestsWidget() {
  const prs = usePullRequests();
  const list = prs.data ?? [];
  const waiting = list.filter((p) => !p.mine && !p.isDraft);
  const mine = list.filter((p) => p.mine);
  const [target, setTarget] = useState<PrTarget | null>(null);
  return (
    <Widget title="Pull requests" icon={GitPullRequest} count={list.length}>
      {prs.isError ? (
        <Empty>{errorMessage(prs.error)}</Empty>
      ) : list.length === 0 ? (
        <Empty>{prs.isPending ? "Asking gh…" : "No open pull requests on your repos."}</Empty>
      ) : (
        <div className="space-y-2">
          {waiting.length > 0 && (
            <div>
              <p className="micro-label">Waiting on your review</p>
              <ul className="divide-y">{waiting.slice(0, 5).map((p) => <Row key={p.url} pr={p} onWork={setTarget} />)}</ul>
            </div>
          )}
          {mine.length > 0 && (
            <div>
              <p className="micro-label">Yours</p>
              <ul className="divide-y">{mine.slice(0, 5).map((p) => <Row key={p.url} pr={p} onWork={setTarget} />)}</ul>
            </div>
          )}
        </div>
      )}
      <WorkOnPrDialog pr={target} onClose={() => setTarget(null)} />
    </Widget>
  );
}
