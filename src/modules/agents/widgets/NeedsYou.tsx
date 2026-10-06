import { Link } from "react-router";
import { Inbox } from "lucide-react";
import { Empty, Widget } from "@/components/dossier/Widget";
import { formatCost } from "../format";
import { useReviewInbox, useThreads } from "../hooks";
import { RepoAvatar, StatusIcon } from "../components/StatusDot";
import { usePendingHelp } from "../help/api";
import { actionLabel } from "../help/format";
import { timeAgo } from "@/lib/format";

/** Needs you (pending permissions and help requests) on top, then the review queue. */
export function NeedsYouWidget() {
  const threads = useThreads();
  const inbox = useReviewInbox();
  const help = usePendingHelp().data ?? [];
  const needs = (threads.data ?? []).filter((t) => t.state === "needs_you");
  const review = inbox.data ?? [];
  const total = needs.length + help.length + review.length;
  return (
    <Widget title="Needs you" icon={Inbox} count={total} action={<Link to="/review" className="text-[11.5px] text-muted-foreground hover:text-foreground">Review</Link>}>
      {total === 0 ? (
        <Empty>Nothing is waiting on you.</Empty>
      ) : (
        <ul className="divide-y">
          {needs.map((t) => (
            <li key={t.id}>
              <Link to={`/agents/${t.id}`} className="flex items-center gap-2.5 py-1.5 text-[12.5px]">
                <StatusIcon state="needs_you" />
                <span className="truncate">{t.title}</span>
                <span className="ml-auto shrink-0 text-[11px] text-needs">waiting for an answer</span>
              </Link>
            </li>
          ))}
          {help.slice(0, 3).map((r) => (
            <li key={`help-${r.id}`}>
              <Link to={`/agents/${r.threadId}`} className="flex items-center gap-2.5 py-1.5 text-[12.5px]">
                <StatusIcon state="needs_you" />
                <span className="truncate">{r.threadTitle}</span>
                <span className="ml-auto shrink-0 text-[11px] text-needs">asks: {actionLabel(r.action).toLowerCase()}</span>
              </Link>
            </li>
          ))}
          {review.slice(0, Math.max(0, 6 - Math.min(needs.length, 3) - Math.min(help.length, 3))).map(({ run, thread, summary }) => (
            <li key={run.id}>
              <Link to={`/review?run=${run.id}`} className="flex items-center gap-2.5 py-1.5 text-[12.5px]">
                <StatusIcon state={run.state} />
                <span className="truncate">{thread.title}</span>
                <span className="ml-auto flex shrink-0 items-center gap-1.5 font-mono text-[11px] text-muted-foreground tabular">
                  <RepoAvatar name={thread.repoName} size={10} />
                  {summary ? `${summary.filesChanged} files` : "—"} · {formatCost(run.costUsd)} · {timeAgo(run.endedAt)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </Widget>
  );
}
