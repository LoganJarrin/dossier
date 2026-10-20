import { useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { pollInterval, type PreviewStatus } from "./logic";
import { commands } from "@/lib/bindings";

export type { PreviewState, PreviewStatus } from "./logic";

// Commands live in src-tauri/src/modules/agents/preview.rs.
export const previewApi = {
  status: (threadId: string, force?: boolean) => commands.agentsPreviewStatus(threadId, force ?? null),
  cached: () => commands.agentsPreviewCached(),
  push: (threadId: string) => commands.agentsBranchPush(threadId),
};

// Under ["agents","thread",id] (the thread view's key) so
// `agents://thread-updated` (sent after a push) refetches it through the
// existing event bridge.
export const previewKeys = {
  one: (threadId: string) => ["agents", "thread", threadId, "preview"] as const,
  cached: ["agents", "previews", "cached"] as const,
};

/**
 * One thread's preview. Polls every 15 s while Vercel is building, and for a
 * few minutes after the owner pushes, until it is ready or failed.
 */
export function usePreview(threadId: string, pushedAt: number | null) {
  return useQuery({
    queryKey: previewKeys.one(threadId),
    queryFn: () => previewApi.status(threadId),
    enabled: !!threadId,
    staleTime: 30_000,
    retry: false,
    refetchInterval: (query) => pollInterval(query.state.data, pushedAt, Date.now()),
  });
}

/** Cached statuses only (no gh calls), keyed by thread id, for list chips. */
export function useCachedPreviews() {
  const q = useQuery({ queryKey: previewKeys.cached, queryFn: previewApi.cached, staleTime: 30_000 });
  return useMemo(() => new Map<string, PreviewStatus>((q.data ?? []).map((p) => [p.threadId, p])), [q.data]);
}

/** "Push branch for a preview": an explicit push, never a PR. */
export function usePushForPreview(threadId: string) {
  const qc = useQueryClient();
  const [pushedAt, setPushedAt] = useState<number | null>(null);
  const mutation = useMutation({
    mutationFn: () => previewApi.push(threadId),
    onSuccess: (message) => {
      setPushedAt(Date.now());
      toast.success(message);
      // The thread's view, merge row and this preview.
      qc.invalidateQueries({ queryKey: ["agents", "thread", threadId] });
    },
    onError: (e) => toast.error(errorMessage(e)),
  });
  return { mutation, pushedAt };
}
