import { useMemo, useState } from "react";
import { MessageSquare } from "lucide-react";
import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { Composer } from "./Composer";
import { CommentThread } from "./CommentThread";
import { useCommentMutations, useComments, type Comment, type CommentAnchor } from "./api";

export interface CommentsPanelProps {
  targetKind: string;
  targetId: string;
  /** Attached to new top-level comments, e.g. the selected diff line. */
  anchor?: CommentAnchor;
  className?: string;
}

function groupThreads(all: Comment[]) {
  const replies = new Map<string, Comment[]>();
  const roots: Comment[] = [];
  for (const c of all) {
    if (c.parentId) replies.set(c.parentId, [...(replies.get(c.parentId) ?? []), c]);
    else roots.push(c);
  }
  return { roots, replies };
}

/** Threaded comments on any target, with a composer at the bottom. */
export function CommentsPanel({ targetKind, targetId, anchor, className }: CommentsPanelProps) {
  const { data, isLoading, error } = useComments(targetKind, targetId);
  const m = useCommentMutations(targetKind, targetId);
  const [showResolved, setShowResolved] = useState(false);

  const { roots, replies } = useMemo(() => groupThreads(data ?? []), [data]);
  const open = roots.filter((r) => !r.resolved);
  const resolvedCount = roots.length - open.length;
  const visible = showResolved ? roots : open;
  const hasAnchor = !!anchor && (anchor.file != null || anchor.line != null || !!anchor.quote);

  return (
    <section className={cn("flex min-h-0 flex-col", className)}>
      <header className="flex items-center gap-2 pb-2.5">
        <span className="micro-label">Comments</span>
        <span className="text-[11.5px] text-muted-foreground tabular">{open.length}</span>
        {resolvedCount > 0 && (
          <label className="ml-auto flex cursor-pointer items-center gap-1.5 text-[11.5px] text-muted-foreground">
            Show resolved ({resolvedCount})
            <Switch size="sm" checked={showResolved} onCheckedChange={setShowResolved} />
          </label>
        )}
      </header>

      <div className="min-h-0 flex-1 space-y-2 overflow-y-auto">
        {isLoading && <p className="py-3 text-[12.5px] text-muted-foreground">Loading comments…</p>}
        {error && <p className="py-3 text-[12.5px] text-failed">{errorMessage(error)}</p>}
        {!isLoading && !error && visible.length === 0 && (
          <div className="flex flex-col items-center gap-1.5 py-6 text-center text-[12.5px] text-muted-foreground">
            <MessageSquare className="size-4 opacity-60" />
            {roots.length === 0 ? "No comments yet." : "Every thread is resolved."}
          </div>
        )}
        {visible.map((root) => (
          <CommentThread key={root.id} root={root} replies={replies.get(root.id) ?? []} m={m} />
        ))}
      </div>

      <Composer
        className="mt-3 shrink-0"
        anchor={hasAnchor ? anchor : null}
        busy={m.add.isPending}
        onSubmit={(body) =>
          m.add.mutateAsync({ body, anchor: hasAnchor ? anchor : null }).catch((e) => {
            toast.error(errorMessage(e));
            throw e;
          })
        }
      />
    </section>
  );
}

/** Count of open threads on a target; renders nothing at zero. */
export function CommentCountBadge({ targetKind, targetId }: { targetKind: string; targetId: string }) {
  const { data } = useComments(targetKind, targetId);
  const n = (data ?? []).filter((c) => !c.parentId && !c.resolved).length;
  if (n === 0) return null;
  return (
    <span
      className="inline-flex h-[18px] min-w-[18px] items-center justify-center gap-0.5 rounded-full bg-muted px-1.5 text-[10.5px] text-muted-foreground tabular"
      title={`${n} open comment${n === 1 ? "" : "s"}`}
    >
      <MessageSquare className="size-2.5" />
      {n}
    </span>
  );
}
