import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { commands } from "@/lib/bindings";
import type { Comment_Serialize, InboxItem_Serialize } from "@/lib/bindings";
export type Comment = Comment_Serialize;
export type InboxItem = InboxItem_Serialize;

// Mirrors src-tauri/src/modules/notes/comments.rs.

export interface CommentAnchor {
  file?: string;
  line?: number;
  quote?: string;
}

export const commentKeys = {
  all: ["notes", "comments"] as const,
  target: (kind: string, id: string) => ["notes", "comments", "target", kind, id] as const,
  inbox: ["notes", "comments", "inbox"] as const,
};

export const commentsApi = {
  list: (targetKind: string, targetId: string) =>
    commands.notesCommentsList(targetKind, targetId),
  add: (a: {
    targetKind: string;
    targetId: string;
    body: string;
    anchor?: CommentAnchor | null;
    parentId?: string | null;
  }) =>
    commands.notesCommentAdd(a.targetKind, a.targetId, a.anchor ?? null, a.body, a.parentId ?? null),
  update: (id: string, patch: { body?: string; resolved?: boolean }) =>
    commands.notesCommentUpdate(id, patch.body ?? null, patch.resolved ?? null),
  remove: (id: string) => commands.notesCommentDelete(id),
  inbox: () => commands.notesCommentsInbox(),
};

/** All comments (thread roots and replies) on one target, oldest first. */
export function useComments(targetKind: string, targetId: string) {
  return useQuery({
    queryKey: commentKeys.target(targetKind, targetId),
    queryFn: () => commentsApi.list(targetKind, targetId),
    enabled: !!targetKind && !!targetId,
  });
}

export function useCommentsInbox() {
  return useQuery({ queryKey: commentKeys.inbox, queryFn: commentsApi.inbox });
}

/** Add / update / delete, each refreshing the target's list and the inbox. */
export function useCommentMutations(targetKind: string, targetId: string) {
  const qc = useQueryClient();
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: commentKeys.target(targetKind, targetId) });
    void qc.invalidateQueries({ queryKey: commentKeys.inbox });
  };
  return {
    add: useMutation({
      mutationFn: (a: { body: string; anchor?: CommentAnchor | null; parentId?: string | null }) =>
        commentsApi.add({ targetKind, targetId, ...a }),
      onSuccess: refresh,
    }),
    update: useMutation({
      mutationFn: (a: { id: string; body?: string; resolved?: boolean }) =>
        commentsApi.update(a.id, { body: a.body, resolved: a.resolved }),
      onSuccess: refresh,
    }),
    remove: useMutation({ mutationFn: commentsApi.remove, onSuccess: refresh }),
  };
}

/** Human label for an anchor: `src/lib.rs:42` or the quoted text. */
export function anchorLabel(a: CommentAnchor | null | undefined): string | null {
  if (!a) return null;
  if (a.file) return a.line != null ? `${a.file}:${a.line}` : a.file;
  if (a.quote) return a.quote;
  if (a.line != null) return `line ${a.line}`;
  return null;
}

