import { useMemo } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import { Check, CornerDownRight } from "lucide-react";
import { toast } from "sonner";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { errorMessage } from "@/lib/ipc";
import { useTree } from "../api";
import { AnchorChip } from "../comments/AnchorChip";
import { commentsApi, commentKeys, useCommentsInbox, type InboxItem } from "../comments/api";
import { Markdown } from "../components/Markdown";
import { displayTitle } from "../tree";
import { timeAgo } from "@/lib/format";

/** Where a comment target lives in the app, if Dossier knows the kind. */
function targetLink(kind: string, id: string, pageTitle?: string): { to?: string; label: string } {
  switch (kind) {
    case "agents.run":
      return { to: `/review?run=${encodeURIComponent(id)}`, label: `Agent run ${id.slice(0, 8)}` };
    case "notes.page":
      return { to: `/notes/${id}`, label: pageTitle ?? "Note" };
    default:
      return { label: `${kind}:${id}` };
  }
}

function groupByTarget(items: InboxItem[]) {
  const groups = new Map<string, InboxItem[]>();
  for (const it of items) {
    const key = `${it.targetKind}\u0000${it.targetId}`;
    groups.set(key, [...(groups.get(key) ?? []), it]);
  }
  return [...groups.values()];
}

/** Every unresolved thread across the app, grouped by what it is about. */
export function CommentsInbox() {
  const { data, isLoading, error } = useCommentsInbox();
  const tree = useTree();
  const qc = useQueryClient();
  const groups = useMemo(() => groupByTarget(data ?? []), [data]);
  const resolve = useMutation({
    mutationFn: (c: InboxItem) => commentsApi.update(c.id, { resolved: true }),
    onSuccess: () => void qc.invalidateQueries({ queryKey: commentKeys.all }),
    onError: (e) => toast.error(errorMessage(e)),
  });
  const titleOf = (id: string) => {
    const p = tree.data?.find((x) => x.id === id);
    return p ? displayTitle(p) : undefined;
  };

  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <PageHeader title="Comments" description="Open threads across agents and notes, newest first." />
      <div className="mx-auto w-full max-w-[820px] space-y-6 p-6">
        {isLoading && <p className="text-[13px] text-muted-foreground">Loading…</p>}
        {error && <p className="text-[13px] text-failed">{errorMessage(error)}</p>}
        {!isLoading && !error && groups.length === 0 && (
          <p className="text-[13px] text-muted-foreground">
            Nothing open. Comments you leave on agent output and notes collect here until you resolve them.
          </p>
        )}
        {groups.map((items) => {
          const first = items[0];
          const t = targetLink(first.targetKind, first.targetId, titleOf(first.targetId));
          return (
            <section key={`${first.targetKind}:${first.targetId}`}>
              <header className="mb-2 flex items-center gap-2">
                {t.to ? (
                  <Link to={t.to} className="text-[13px] font-medium hover:underline">
                    {t.label}
                  </Link>
                ) : (
                  <span className="font-mono text-[12.5px]">{t.label}</span>
                )}
                <span className="text-[11.5px] text-muted-foreground tabular">{items.length}</span>
              </header>
              <ul className="divide-y rounded-lg border bg-card/60">
                {items.map((c) => (
                  <li key={c.id} className="group/item px-3 py-2.5">
                    <div className="mb-1 flex items-center gap-2 text-[11.5px] text-muted-foreground">
                      {c.anchor && <AnchorChip anchor={c.anchor} className="max-w-[60%]" />}
                      <span>{timeAgo(c.createdAt)}</span>
                      {c.replyCount > 0 && (
                        <span className="flex items-center gap-0.5">
                          <CornerDownRight className="size-3" />
                          {c.replyCount}
                        </span>
                      )}
                      <Button
                        size="xs"
                        variant="ghost"
                        className="ml-auto opacity-0 group-hover/item:opacity-100"
                        disabled={resolve.isPending}
                        onClick={() => resolve.mutate(c)}
                      >
                        <Check /> Resolve
                      </Button>
                    </div>
                    <Markdown className="line-clamp-4">{c.body}</Markdown>
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
    </div>
  );
}
