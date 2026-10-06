import { useState } from "react";
import { Check, MoreHorizontal, Pencil, RotateCcw, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { Markdown } from "../components/Markdown";
import { AnchorChip } from "./AnchorChip";
import { Composer } from "./Composer";
import { useCommentMutations, type Comment } from "./api";
import { timeAgo } from "@/lib/format";

type Mutations = ReturnType<typeof useCommentMutations>;

function CommentBody({ comment, m, isRoot }: { comment: Comment; m: Mutations; isRoot: boolean }) {
  const [editing, setEditing] = useState(false);
  const [saving, setSaving] = useState(false);
  const edited = comment.updatedAt !== comment.createdAt && !isRoot;

  const remove = () =>
    m.remove.mutate(comment.id, { onError: (e) => toast.error(errorMessage(e)) });

  return (
    <div className="group/comment">
      <div className="flex items-center gap-2 text-[11.5px] text-muted-foreground">
        <span className="font-medium text-foreground/90">You</span>
        <span title={new Date(comment.createdAt).toLocaleString()}>{timeAgo(comment.createdAt)}</span>
        {edited && <span className="text-faint">edited</span>}
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button
              className="ml-auto rounded p-0.5 opacity-0 transition-opacity group-hover/comment:opacity-100 hover:bg-muted data-[state=open]:opacity-100"
              aria-label="Comment actions"
            >
              <MoreHorizontal className="size-3.5" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => setEditing(true)}>
              <Pencil /> Edit
            </DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onSelect={remove}>
              <Trash2 /> {isRoot ? "Delete thread" : "Delete"}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {editing ? (
        <Composer
          className="mt-1.5"
          initial={comment.body}
          autoFocus
          submitLabel="Save"
          busy={saving}
          onCancel={() => setEditing(false)}
          onSubmit={(body) => {
            // Busy for this comment only; other open editors stay usable.
            setSaving(true);
            return m.update
              .mutateAsync({ id: comment.id, body })
              .then(() => setEditing(false))
              .catch((e) => {
                toast.error(errorMessage(e));
                throw e;
              })
              .finally(() => setSaving(false));
          }}
        />
      ) : (
        <Markdown className="mt-1">{comment.body}</Markdown>
      )}
    </div>
  );
}

interface CommentThreadProps {
  root: Comment;
  replies: Comment[];
  m: Mutations;
}

/** One Linear-style thread: anchor, root comment, replies, resolve + reply. */
export function CommentThread({ root, replies, m }: CommentThreadProps) {
  const [replying, setReplying] = useState(false);
  const [resolving, setResolving] = useState(false);

  const toggleResolved = () => {
    setResolving(true);
    m.update.mutate(
      { id: root.id, resolved: !root.resolved },
      { onError: (e) => toast.error(errorMessage(e)), onSettled: () => setResolving(false) },
    );
  };

  return (
    <article className={cn("rounded-lg border bg-card/60 p-3", root.resolved && "opacity-60")}>
      {root.anchor && <AnchorChip anchor={root.anchor} className="mb-2" />}
      <CommentBody comment={root} m={m} isRoot />
      {replies.length > 0 && (
        <div className="mt-2.5 space-y-2.5 border-l pl-3">
          {replies.map((r) => (
            <CommentBody key={r.id} comment={r} m={m} isRoot={false} />
          ))}
        </div>
      )}
      {replying ? (
        <Composer
          className="mt-2.5"
          placeholder="Reply…"
          autoFocus
          busy={m.add.isPending}
          onCancel={() => setReplying(false)}
          onSubmit={(body) =>
            m.add
              .mutateAsync({ body, parentId: root.id })
              .then(() => setReplying(false))
              .catch((e) => {
                toast.error(errorMessage(e));
                throw e;
              })
          }
        />
      ) : (
        <div className="mt-2 flex items-center gap-1">
          <Button variant="ghost" size="xs" onClick={() => setReplying(true)}>
            Reply
          </Button>
          <Button variant="ghost" size="xs" onClick={toggleResolved} disabled={resolving}>
            {root.resolved ? <RotateCcw /> : <Check />}
            {root.resolved ? "Reopen" : "Resolve"}
          </Button>
        </div>
      )}
    </article>
  );
}
