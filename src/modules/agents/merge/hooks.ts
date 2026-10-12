import { useMemo } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { errorMessage } from "@/lib/ipc";
import { api } from "../api";
import { keys, threadViewOnly } from "../hooks";
import { commitPrompt, mergeApi, type MergeInfo, type RepoMergeSettings } from "./api";

// Keys sit under the prefixes the event bridge in ../hooks.ts already
// invalidates on `agents://thread-updated` (["agents","threads"] and
// ["agents","thread",id], the thread view, which carries the same merge row
// for the thread page), so CI changes refresh these without extra wiring.
export const mergeKeys = {
  list: ["agents", "threads", "merge"] as const,
  one: (threadId: string) => ["agents", "thread", threadId, "merge"] as const,
  handoffs: (repoId: number) => ["agents", "handoffs", repoId] as const,
  settings: (repoId: number) => ["agents", "repoMergeSettings", repoId] as const,
  github: (threadId: string) => ["agents", "thread", threadId, "github"] as const,
};

const onError = (e: unknown) => toast.error(errorMessage(e));

/** Merge state of every open thread, keyed by thread id. */
export function useMergeMap() {
  const q = useQuery({ queryKey: mergeKeys.list, queryFn: mergeApi.list, staleTime: 30_000 });
  return useMemo(() => new Map<string, MergeInfo>((q.data ?? []).map((m) => [m.threadId, m])), [q.data]);
}

export const useMerge = (threadId: string) =>
  useQuery({ queryKey: mergeKeys.one(threadId), queryFn: () => mergeApi.get(threadId), enabled: !!threadId });

export const useHandoffs = (repoId: number) =>
  useQuery({ queryKey: mergeKeys.handoffs(repoId), queryFn: () => mergeApi.handoffs(repoId), enabled: repoId > 0 });

export const useRepoMergeSettings = (repoId: number) =>
  useQuery({ queryKey: mergeKeys.settings(repoId), queryFn: () => mergeApi.settings(repoId), enabled: repoId > 0 });

function useInvalidateMerge(threadId: string) {
  const qc = useQueryClient();
  return () => {
    qc.invalidateQueries(threadViewOnly(threadId));
    qc.invalidateQueries({ queryKey: mergeKeys.one(threadId) });
    qc.invalidateQueries({ queryKey: mergeKeys.list });
  };
}

/** Once a follow-up reached the thread's agent: refresh the thread and the queue, and say `done`. */
function useAfterSend(threadId: string) {
  const qc = useQueryClient();
  return (done: string) => {
    qc.invalidateQueries({ queryKey: keys.thread(threadId) });
    qc.invalidateQueries({ queryKey: keys.queue });
    toast.success(done);
  };
}

/** Send a follow-up to the thread's agent (resumes the session when idle). */
function useSendToAgent(threadId: string) {
  const sent = useAfterSend(threadId);
  return async (prompt: string, done: string) => {
    await api.threadSend(threadId, prompt);
    sent(done);
  };
}

export function useCreatePr(threadId: string) {
  const invalidate = useInvalidateMerge(threadId);
  const send = useSendToAgent(threadId);
  return useMutation({
    mutationFn: () => mergeApi.createPr(threadId),
    onSuccess: (out) => {
      invalidate();
      if (out.uncommitted.length > 0) {
        toast.warning(out.message, {
          description: out.uncommitted.slice(0, 6).join(", ") + (out.uncommitted.length > 6 ? "…" : ""),
          duration: 20_000,
          action: {
            label: "Ask agent to commit",
            onClick: () => void send(commitPrompt(out.uncommitted), "Asked the agent to commit").catch(onError),
          },
        });
      } else {
        toast.success(out.message);
      }
    },
    onError,
  });
}

export function useMergePr(threadId: string) {
  const qc = useQueryClient();
  const invalidate = useInvalidateMerge(threadId);
  return useMutation({
    mutationFn: () => mergeApi.merge(threadId),
    onSuccess: (out) => {
      invalidate();
      ["threads", "inbox", "worktrees"].forEach((k) => qc.invalidateQueries({ queryKey: ["agents", k] }));
      if (out.warning) toast.warning(out.warning);
      else toast.success(`Merged #${out.number}${out.worktreeRemoved ? " and removed the worktree" : ""}`);
    },
    onError,
  });
}

export function useCiRefresh(threadId: string) {
  const invalidate = useInvalidateMerge(threadId);
  return useMutation({ mutationFn: () => mergeApi.refresh(threadId), onSuccess: invalidate, onError });
}

export function useSendFailures(threadId: string) {
  const sent = useAfterSend(threadId);
  return useMutation({
    mutationFn: () => mergeApi.sendFailingChecks(threadId),
    onSuccess: () => sent("Sent the failing checks to the agent"),
    onError,
  });
}

export function useSaveRepoMergeSettings(repoId: number) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: Omit<RepoMergeSettings, "repoId">) => mergeApi.saveSettings(repoId, input),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: mergeKeys.settings(repoId) });
      toast.success("Saved");
    },
    onError,
  });
}

export const useThreadGithub = (threadId: string) =>
  useQuery({ queryKey: mergeKeys.github(threadId), queryFn: () => mergeApi.github(threadId), enabled: !!threadId });

/** The model's suggested message for the Commit dialog. */
export function useCommitDraft(threadId: string) {
  return useMutation({ mutationFn: () => mergeApi.commitDraft(threadId), onError });
}

export function useCommitApply(threadId: string) {
  const qc = useQueryClient();
  const invalidate = useInvalidateMerge(threadId);
  return useMutation({
    mutationFn: (message: string) => mergeApi.commitApply(threadId, message),
    onSuccess: (out) => {
      invalidate();
      qc.invalidateQueries({ queryKey: ["agents", "worktrees"] });
      toast.success(`Committed ${out.sha}`, { description: out.subject });
    },
    onError,
  });
}

export function useSetAutoMerge(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (on: boolean) => mergeApi.setAutoMerge(threadId, on),
    onSuccess: (g) => {
      qc.setQueryData(mergeKeys.github(threadId), g);
      toast.success(g.autoMerge ? "Dossier merges this pull request once its checks pass" : "Auto-merge is off");
    },
    onError,
  });
}

/** Push the thread's branch so its open pull request gets the new commits. */
export function usePushToPr(threadId: string) {
  const invalidate = useInvalidateMerge(threadId);
  return useMutation({
    mutationFn: () => mergeApi.push(threadId),
    onSuccess: () => {
      invalidate();
      toast.success("Pushed; the pull request has the new commits");
    },
    onError,
  });
}

export function useSetPrWatch(repoId: number) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (on: boolean) => mergeApi.setPrWatch(repoId, on),
    onSuccess: () => qc.invalidateQueries({ queryKey: mergeKeys.settings(repoId) }),
    onError,
  });
}
