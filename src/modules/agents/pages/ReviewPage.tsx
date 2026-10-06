import { useEffect, useMemo } from "react";
import { useSearchParams } from "react-router";
import { PageHeader } from "@/components/dossier/PageHeader";
import { cn } from "@/lib/utils";
import { formatCost } from "../format";
import { useReviewInbox } from "../hooks";
import { ReviewDetail } from "../components/ReviewDetail";
import { RepoAvatar, StatusIcon } from "../components/StatusDot";
import { CiBadge } from "../merge/CiBadge";
import { useMergeMap } from "../merge/hooks";
import { useCachedPreviews } from "../preview/api";
import { PreviewChip } from "../preview/PreviewRow";
import { timeAgo } from "@/lib/format";

/** Inbox of finished runs awaiting review: list on the left, detail on the right. */
export function ReviewPage() {
  const inbox = useReviewInbox();
  const merges = useMergeMap();
  const previews = useCachedPreviews();
  const [params, setParams] = useSearchParams();
  const items = inbox.data ?? [];
  const selectedId = Number(params.get("run") ?? 0);
  const selected = useMemo(() => items.find((i) => i.run.id === selectedId) ?? items[0], [items, selectedId]);

  useEffect(() => {
    if (selected && selected.run.id !== selectedId) setParams({ run: String(selected.run.id) }, { replace: true });
  }, [selected, selectedId, setParams]);

  return (
    <div className="flex h-full flex-col">
      <PageHeader title="Review" description={`${items.length} finished ${items.length === 1 ? "run" : "runs"} waiting`} />
      <div className="flex min-h-0 flex-1">
        <ul className="w-[300px] shrink-0 overflow-y-auto border-r">
          {items.length === 0 && (
            <li className="p-6 text-[12.5px] text-muted-foreground">
              {inbox.isPending ? "Loading…" : "Nothing to review. Finished runs land here with their changes and response."}
            </li>
          )}
          {items.map(({ run, thread, summary }) => (
            <li key={run.id}>
              <button
                onClick={() => setParams({ run: String(run.id) })}
                className={cn("flex w-full flex-col gap-1 border-b border-hairline px-4 py-2.5 text-left hover:bg-accent/40", selected?.run.id === run.id && "bg-accent/60")}
              >
                <span className="flex items-center gap-2 text-[12.5px]">
                  <StatusIcon state={run.state} />
                  <span className="truncate">{thread.title}</span>
                  <span className="ml-auto flex shrink-0 items-center gap-1"><PreviewChip status={previews.get(thread.id)} /><CiBadge merge={merges.get(thread.id)} compact /></span>
                </span>
                <span className="flex items-center gap-1.5 pl-5 font-mono text-[11px] text-muted-foreground tabular">
                  <RepoAvatar name={thread.repoName} size={10} />
                  {thread.repoName} · {summary ? `${summary.filesChanged} files` : "no diff"} · {formatCost(run.costUsd)} · {timeAgo(run.endedAt)}
                </span>
              </button>
            </li>
          ))}
        </ul>
        <div className="min-w-0 flex-1 overflow-hidden">
          {selected ? <ReviewDetail key={selected.run.id} item={selected} /> : null}
        </div>
      </div>
    </div>
  );
}
