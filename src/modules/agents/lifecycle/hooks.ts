import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { api, type RepoLifecycleInput, type Thread } from "../api";
import { keys, threadViewOnly } from "../hooks";
import { localTimeZone, wakeLabel } from "./snooze";
import { sectionOf } from "./sections";

/** How long settle and snooze offer Undo (settle.rs waits a little longer before the settle script). */
export const UNDO_MS = 5_000;

const onError = (e: unknown) => toast.error(errorMessage(e));

function refresh(qc: QueryClient, threadId: string) {
  qc.invalidateQueries({ queryKey: ["agents", "threads"] });
  qc.invalidateQueries(threadViewOnly(threadId));
}

/** Undo: put a thread back how it was before `action`. */
async function restore(qc: QueryClient, before: Thread, action: "settle" | "snooze") {
  const now = new Date();
  try {
    const was = sectionOf(before, now);
    if (was === "settled") {
      if (action === "snooze") await api.threadSettle(before.id, true);
    } else if (was === "snoozed" && before.snoozedUntil && Date.parse(before.snoozedUntil) > now.getTime()) {
      await api.threadSnooze(before.id, before.snoozedUntil);
    } else if (action === "settle") {
      await api.threadSettle(before.id, false);
    } else {
      await api.threadWake(before.id);
    }
  } catch (e) {
    onError(e);
  } finally {
    refresh(qc, before.id);
  }
}

/** Settle (with a 5-second Undo) or un-settle a thread. */
export function useSettleThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { thread: Thread; settled: boolean }) => api.threadSettle(a.thread.id, a.settled),
    onSuccess: (_t, a) => {
      refresh(qc, a.thread.id);
      if (!a.settled) return;
      toast("Thread settled", {
        description: a.thread.title,
        duration: UNDO_MS,
        action: { label: "Undo", onClick: () => void restore(qc, a.thread, "settle") },
      });
    },
    onError,
  });
}

/** Snooze until `until`, with a 5-second Undo. */
export function useSnoozeThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { thread: Thread; until: Date }) => api.threadSnooze(a.thread.id, a.until.toISOString()),
    onSuccess: (_t, a) => {
      refresh(qc, a.thread.id);
      toast(`Snoozed until ${wakeLabel(a.until, new Date(), localTimeZone())}`, {
        description: a.thread.title,
        duration: UNDO_MS,
        action: { label: "Undo", onClick: () => void restore(qc, a.thread, "snooze") },
      });
    },
    onError,
  });
}

/** Wake a snoozed thread now, or clear its "woke up" marker. */
export function useWakeThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (threadId: string) => api.threadWake(threadId),
    onSuccess: (_t, threadId) => refresh(qc, threadId),
    onError,
  });
}

export const useRepoBranches = (repoId: number | null, enabled: boolean) =>
  useQuery({
    queryKey: ["agents", "branches", repoId],
    queryFn: () => api.repoBranches(repoId as number),
    enabled: enabled && repoId !== null,
    staleTime: 30_000,
  });

const lifecycleKey = (repoId: number) => ["agents", "repoLifecycle", repoId] as const;

export const useRepoLifecycle = (repoId: number) => useQuery({ queryKey: lifecycleKey(repoId), queryFn: () => api.repoLifecycle(repoId) });

export function useSaveRepoLifecycle() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: RepoLifecycleInput) => api.repoLifecycleSet(input),
    onSuccess: (saved) => {
      qc.setQueryData(lifecycleKey(saved.repoId), saved);
      toast.success("Saved");
    },
    onError,
  });
}

const reportKey = ["agents", "cleanupReport"] as const;

export const useCleanupReport = () => useQuery({ queryKey: reportKey, queryFn: api.cleanupReport });

export function useRunCleanup() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.cleanupRun,
    onSuccess: (report) => {
      qc.setQueryData(reportKey, report);
      qc.invalidateQueries({ queryKey: keys.worktrees });
      toast.success(report.removed.length ? `Removed ${report.removed.length} worktree${report.removed.length === 1 ? "" : "s"}` : "Nothing to remove");
    },
    onError,
  });
}
