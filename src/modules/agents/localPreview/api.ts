import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { isActive, isLocalUrl, type LocalPreviewStatus } from "./logic";
import { openExternal } from "@/lib/open";
import { commands, events } from "@/lib/bindings";

export type { LocalPhase, LocalPreviewStatus } from "./logic";

// Commands live in src-tauri/src/modules/agents/local_preview/commands.rs.
export const localPreviewApi = {
  status: () => commands.agentsLocalPreviewStatus(),
  start: (threadId: string) => commands.agentsLocalPreviewStart(threadId),
  stop: () => commands.agentsLocalPreviewStop(),
};

export const localPreviewKey = ["agents", "localPreview"] as const;

/**
 * The single local preview. Phase changes arrive as events; while it is
 * active the status is also polled so the output tail stays current.
 */
export function useLocalPreview() {
  const qc = useQueryClient();
  useEffect(() => {
    const sub = events.agentsLocalPreview.listen((e) => qc.setQueryData(localPreviewKey, e.payload));
    return () => {
      sub.then((un) => un());
    };
  }, [qc]);
  return useQuery({
    queryKey: localPreviewKey,
    queryFn: localPreviewApi.status,
    refetchInterval: (q) => (q.state.data && isActive(q.state.data.phase) ? 2_000 : false),
  });
}

export function useLocalPreviewActions() {
  const qc = useQueryClient();
  const onSuccess = (s: LocalPreviewStatus) => qc.setQueryData(localPreviewKey, s);
  const onError = (e: unknown) => toast.error(errorMessage(e));
  const start = useMutation({ mutationFn: (threadId: string) => localPreviewApi.start(threadId), onSuccess, onError });
  const stop = useMutation({ mutationFn: localPreviewApi.stop, onSuccess, onError });
  return { start, stop };
}

/** Open the dev server in the default browser (localhost only). */
export function openLocal(url: string) {
  if (isLocalUrl(url)) openExternal(url);
}
