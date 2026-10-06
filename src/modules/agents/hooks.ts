import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { events } from "@/lib/bindings";
import { errorMessage } from "@/lib/ipc";
import { api, type ComposerSend, type ForkInput, type Model, type RewindInput, type QueuedKind, type RepoInput, type Run, type RunState, type StartInput, type ThreadDiffSource, type ThreadPatch } from "./api";
import { isTerminal } from "./format";
import { applyLiveItem } from "./transcript/query";
import { useDebounced } from "@/lib/hooks";

export const keys = {
  repos: ["agents", "repos"] as const,
  threads: (archived: boolean) => ["agents", "threads", archived] as const,
  /** The thread's view; its merge and preview rows are keyed under it. */
  thread: (id: string) => ["agents", "thread", id] as const,
  queue: ["agents", "queue"] as const,
  inbox: ["agents", "inbox"] as const,
  diff: (threadId: string) => ["agents", "diff", threadId] as const,
  worktrees: ["agents", "worktrees"] as const,
  activity: (days: number) => ["agents", "activity", days] as const,
  prs: ["agents", "prs"] as const,
  remote: ["agents", "remote"] as const,
  remoteStatus: ["agents", "remoteStatus"] as const,
  hooks: ["agents", "hooks"] as const,
  usage: ["agents", "usage"] as const,
  route: (choice: Model, prompt: string) => ["agents", "route", choice, prompt] as const,
  /** Under the thread's key, so a thread update refreshes it too. */
  queuedMessages: (threadId: string) => ["agents", "thread", threadId, "queue"] as const,
  slash: (threadId: string) => ["agents", "slash", threadId] as const,
};

/** A thread's view alone, leaving the merge and preview rows keyed under it (a preview refetch can call gh). */
export const threadViewOnly = (threadId: string) => ({ queryKey: keys.thread(threadId), exact: true });

/** The agents module's live updates (mounted once by the shell). */
export function useAgentsEventBridge() {
  const qc = useQueryClient();
  useEffect(() => {
    const subs = [
      events.agentsThreadUpdated.listen(({ payload: { threadId, state } }) => {
        qc.invalidateQueries({ queryKey: ["agents", "threads"] });
        qc.invalidateQueries({ queryKey: keys.thread(threadId) });
        qc.invalidateQueries({ queryKey: keys.queue });
        if (state === "paused_limit") qc.invalidateQueries({ queryKey: keys.usage });
        if (isTerminal(state as RunState)) {
          qc.invalidateQueries({ queryKey: keys.inbox });
          qc.invalidateQueries({ queryKey: keys.worktrees });
          qc.invalidateQueries({ queryKey: keys.diff(threadId) });
          qc.invalidateQueries({ queryKey: ["agents", "usageByRepo"] });
        }
      }),
      events.agentsQueueChanged.listen(({ payload: { threadId } }) => {
        qc.invalidateQueries({ queryKey: keys.queuedMessages(threadId) });
      }),
      events.agentsItemChanged.listen(({ payload: { runId, item } }) => applyLiveItem(qc, runId, item)),
      events.agentsNeedsYou.listen(({ payload: { threadId } }) => {
        qc.invalidateQueries(threadViewOnly(threadId));
      }),
      events.agentsRemoteUpdated.listen(() => {
        qc.invalidateQueries({ queryKey: keys.remote });
      }),
      events.agentsUsage.listen(() => {
        qc.invalidateQueries({ queryKey: keys.usage });
        qc.invalidateQueries({ queryKey: keys.queue });
      }),
      events.agentsAutomation.listen(() => {
        qc.invalidateQueries({ queryKey: ["agents", "mailAuto"] });
        qc.invalidateQueries({ queryKey: ["agents", "threads"] });
        qc.invalidateQueries({ queryKey: keys.queue });
      }),
      events.agentsDependabot.listen(() => {
        qc.invalidateQueries({ queryKey: ["agents", "dependabot"] });
      }),
      events.agentsCiWatch.listen(() => {
        qc.invalidateQueries({ queryKey: ["agents", "ciWatch"] });
      }),
      events.agentsHelpRequest.listen(({ payload: { threadId } }) => {
        qc.invalidateQueries({ queryKey: ["agents", "help"] });
        qc.invalidateQueries(threadViewOnly(threadId));
        qc.invalidateQueries({ queryKey: keys.queue });
      }),
    ];
    return () => {
      subs.forEach((p) => p.then((un) => un()));
    };
  }, [qc]);
}

export const useRepos = () => useQuery({ queryKey: keys.repos, queryFn: api.repos });
export const useThreads = (archived = false) =>
  useQuery({ queryKey: keys.threads(archived), queryFn: () => api.threads(archived) });
/** Everything the thread page shows, in one read. */
export const useThreadView = (threadId: string) =>
  useQuery({
    queryKey: keys.thread(threadId),
    queryFn: () => api.threadView(threadId),
    // Running help requests (a preview build can take minutes) settle without an event.
    refetchInterval: (q) => (q.state.data?.help.some((r) => r.status === "running" || r.status === "approved") ? 10_000 : false),
  });
export const useQueueStatus = () =>
  useQuery({ queryKey: keys.queue, queryFn: api.queueStatus, refetchInterval: 30_000 });
export const useReviewInbox = () => useQuery({ queryKey: keys.inbox, queryFn: api.reviewInbox });
export const useThreadDiff = (threadId: string | null) =>
  useQuery({ queryKey: keys.diff(threadId ?? ""), queryFn: () => api.threadDiff(threadId as string), enabled: !!threadId });
/** Diff queries sit under `keys.diff(threadId)`, so a run ending refreshes them all. */
export const useRunDiff = (threadId: string, runId: number | null, ignoreWhitespace: boolean) =>
  useQuery({
    queryKey: [...keys.diff(threadId), "run", runId, ignoreWhitespace],
    queryFn: () => api.runDiff(runId as number, ignoreWhitespace),
    enabled: runId !== null,
    // A live run is compared with the worktree as it is now.
    refetchInterval: (q) => (q.state.data?.live ? 15_000 : false),
  });
export const useDiffSource = (threadId: string, source: ThreadDiffSource | null, sha: string | null, ignoreWhitespace: boolean) =>
  useQuery({
    queryKey: [...keys.diff(threadId), "source", source, sha, ignoreWhitespace],
    queryFn: () => api.threadDiffSource(threadId, source as ThreadDiffSource, sha, ignoreWhitespace),
    enabled: source !== null && (source !== "commit" || sha !== null),
  });
export const useThreadCommits = (threadId: string, enabled: boolean) =>
  useQuery({ queryKey: [...keys.diff(threadId), "commits"], queryFn: () => api.threadCommits(threadId), enabled });
/** Counts for a finished run's "Changes" link; fixed once its end checkpoint is. */
export const useRunDiffStat = (run: Run) =>
  useQuery({
    queryKey: [...keys.diff(run.threadId), "stat", run.id, run.endSha],
    queryFn: () => api.runDiffStat(run.id),
    enabled: !!run.startSha && !!run.endSha && isTerminal(run.state),
    staleTime: Infinity,
  });
export const useWorktrees = () => useQuery({ queryKey: keys.worktrees, queryFn: api.worktrees, staleTime: 60_000 });
export const useGitActivity = (days = 14) =>
  useQuery({ queryKey: keys.activity(days), queryFn: () => api.gitActivity(days), staleTime: 5 * 60_000 });
export const usePullRequests = () =>
  useQuery({ queryKey: keys.prs, queryFn: () => api.pullRequests(), staleTime: 2 * 60_000, retry: 0 });
export const useRemoteSessions = () => useQuery({ queryKey: keys.remote, queryFn: api.remoteSessions });
export const useRemoteStatus = () =>
  useQuery({ queryKey: keys.remoteStatus, queryFn: api.remoteStatus, refetchInterval: 15_000 });
export const useUsage = () => useQuery({ queryKey: keys.usage, queryFn: api.usage, refetchInterval: 60_000 });

/** What Auto would pick for the prompt being typed ("Fable — looks like diagnosis"). */
export function useRoutePreview(choice: Model, prompt: string) {
  const p = useDebounced(prompt.trim(), 300);
  return useQuery({
    queryKey: keys.route(choice, p),
    queryFn: () => api.routePreview(choice, p),
    enabled: p.length > 0,
    staleTime: Infinity,
    placeholderData: (prev) => prev,
  });
}

export const useHooksPreview = () => useQuery({ queryKey: keys.hooks, queryFn: api.hooksPreview, retry: 0 });

function invalidator(qc: ReturnType<typeof useQueryClient>, ...lists: readonly (readonly unknown[])[]) {
  return () => lists.forEach((k) => qc.invalidateQueries({ queryKey: k }));
}

const onError = (e: unknown) => toast.error(errorMessage(e));

export function useStartThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: StartInput) => api.threadStart(input),
    onSuccess: invalidator(qc, ["agents", "threads"], keys.queue, keys.worktrees),
    onError,
  });
}

/** The thread composer's send (with attachments; `queue` holds it for the next run while one is live). */
export function useSendFollowUp(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: ComposerSend) => api.composerSend(threadId, input),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.queue),
    onError,
  });
}

/** Follow-ups waiting for the thread's next run. */
export const useQueuedMessages = (threadId: string) =>
  useQuery({ queryKey: keys.queuedMessages(threadId), queryFn: () => api.queueList(threadId) });

export function useQueueActions(threadId: string) {
  const qc = useQueryClient();
  const onSuccess = invalidator(qc, keys.queuedMessages(threadId), keys.queue);
  const edit = useMutation({ mutationFn: (v: { kind: QueuedKind; id: number; text: string }) => api.queueEdit(threadId, v.kind, v.id, v.text), onSuccess, onError });
  const remove = useMutation({ mutationFn: (v: { kind: QueuedKind; id: number }) => api.queueRemove(threadId, v.kind, v.id), onSuccess, onError });
  const sendNow = useMutation({ mutationFn: (id: number) => api.queueSendNow(threadId, id), onSuccess: invalidator(qc, keys.thread(threadId), keys.queue), onError });
  return { edit, remove, sendNow };
}

/** The repo's Claude commands and skills, read when the `/` menu first opens. */
export const useSlashCommands = (threadId: string, enabled: boolean) =>
  useQuery({ queryKey: keys.slash(threadId), queryFn: () => api.slashCommands(threadId), enabled, staleTime: 60_000, retry: 0 });

/** `/clear`: the thread's next run starts a new Claude session. */
export function useClearSession(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => api.threadClear(threadId),
    onSuccess: invalidator(qc, keys.thread(threadId)),
    onError,
  });
}

/** "Fork from here": opens nothing itself; the caller navigates to the new thread. */
export function useForkThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: ForkInput) => api.threadFork(input),
    onSuccess: invalidator(qc, ["agents", "threads"], keys.queue, keys.worktrees),
    onError,
  });
}

/** "Rewind to before this run"; the caller reads `done` and `warning`. */
export function useRewind(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: RewindInput) => api.runRewind(input),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.diff(threadId), keys.worktrees),
    onError,
  });
}

/** "Undo rewind"; `force` goes past files changed since the rewind. */
export function useUndoRewind(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (force: boolean) => api.rewindUndo(threadId, force),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.diff(threadId), keys.worktrees),
    onError,
  });
}

/** `/side <question>`: a side chat on the thread, shown in its side panel. */
export function useStartSide(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (question: string) => api.sideStart(threadId, question),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.queue),
    onError,
  });
}

/** Closing the side panel archives its side chat. */
export function useCloseSide(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (sideThreadId: string) => api.sideClose(sideThreadId),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.queue),
    onError,
  });
}

export function useStopThread() {
  const qc = useQueryClient();
  return useMutation({ mutationFn: api.threadStop, onSuccess: invalidator(qc, keys.queue), onError });
}

export function useRunAnyway(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => api.runAnyway(threadId),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.queue),
    onError,
  });
}

/** Change the thread's model or permission mode. */
export function useUpdateThread(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (patch: ThreadPatch) => api.threadUpdate(threadId, patch),
    onSuccess: invalidator(qc, keys.thread(threadId), ["agents", "threads"]),
    onError,
  });
}

/** "Regenerate title"; a failure leaves the old title and says why. */
export function useRegenerateTitle(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => api.threadRegenerateTitle(threadId),
    onSuccess: invalidator(qc, keys.thread(threadId), ["agents", "threads"]),
    onError,
  });
}

export function useAnswerPermission(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { requestId: string; allow: boolean; message?: string; updatedInput?: unknown }) =>
      api.answerPermission(a.requestId, a.allow, a.message, a.updatedInput),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.queue),
    onError,
  });
}

/** Allow a prompt and the rules it offers until the run ends. */
export function useAllowForSession(threadId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (requestId: string) => api.allowPermissionForSession(requestId),
    onSuccess: invalidator(qc, keys.thread(threadId), keys.queue),
    onError,
  });
}

export function useMarkReviewed() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { runId: number; reviewed: boolean }) => api.markReviewed(a.runId, a.reviewed),
    onSuccess: invalidator(qc, keys.inbox),
    onError,
  });
}

/** Pin or unpin any thread (list rows); pinned threads list first. */
export function usePinThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { threadId: string; pinned: boolean }) => api.threadUpdate(a.threadId, { pinned: a.pinned }),
    onSuccess: (_t, a) => {
      qc.invalidateQueries({ queryKey: ["agents", "threads"] });
      qc.invalidateQueries(threadViewOnly(a.threadId));
    },
    onError,
  });
}

export function useArchiveThread() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { threadId: string; archived: boolean }) => api.threadArchive(a.threadId, a.archived),
    onSuccess: invalidator(qc, ["agents", "threads"], keys.inbox),
    onError,
  });
}

export function useRemoveWorktree() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (a: { repoId: number; path: string; force?: boolean }) => api.worktreeRemove(a.repoId, a.path, a.force),
    onSuccess: invalidator(qc, keys.worktrees),
    onError,
  });
}

export function useRepoMutations() {
  const qc = useQueryClient();
  const done = invalidator(qc, keys.repos, keys.worktrees, keys.remoteStatus);
  const add = useMutation({ mutationFn: (input: RepoInput) => api.repoAdd(input), onSuccess: done, onError });
  const update = useMutation({ mutationFn: (a: { id: number; input: RepoInput }) => api.repoUpdate(a.id, a.input), onSuccess: done, onError });
  const remove = useMutation({ mutationFn: (id: number) => api.repoRemove(id), onSuccess: done, onError });
  return { add, update, remove };
}

export function useInstallHooks() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: api.hooksInstall,
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: keys.hooks });
      toast.success("Hooks installed in ~/.claude/settings.json");
    },
    onError,
  });
}
