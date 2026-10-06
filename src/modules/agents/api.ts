import { commands, type Value } from "@/lib/bindings";
import type { GitActivity, QueueStatus, Route, RoutePreview, HooksPreview, ModelChoice } from "@/lib/bindings";
export type { GitActivity, QueueStatus, Route, RoutePreview, HooksPreview, ModelChoice };
import type { Repo_Serialize, RepoInput_Deserialize, RepoScan_Serialize, Thread_Serialize, Run_Serialize, PermissionRequest_Serialize, NumstatEntry_Serialize, Summary_Serialize, ReviewItem_Serialize, FileDiff_Serialize, WorktreeInfo_Serialize, PullRequest_Serialize, UsageView_Serialize, RemoteSession_Serialize, RemoteStatus_Serialize, StartInput_Deserialize } from "@/lib/bindings";
export type Repo = Repo_Serialize;
export type RepoInput = RepoInput_Deserialize;
export type RepoScan = RepoScan_Serialize;
export type Thread = Thread_Serialize;
export type Run = Run_Serialize;
export type PermissionRequest = PermissionRequest_Serialize;
export type NumstatEntry = NumstatEntry_Serialize;
export type Summary = Summary_Serialize;
export type ReviewItem = ReviewItem_Serialize;
export type FileDiff = FileDiff_Serialize;
export type WorktreeInfo = WorktreeInfo_Serialize;
export type PullRequest = PullRequest_Serialize;
export type UsageView = UsageView_Serialize;
export type RemoteSession = RemoteSession_Serialize;
export type RemoteStatus = RemoteStatus_Serialize;
export type StartInput = StartInput_Deserialize;
/** The thread fields its page can change; a field left out stays as it is. */
export type ThreadPatch = Parameters<typeof commands.agentsThreadUpdate>[1];
// Taken from the commands so they hold whatever the generator names them (Item_Serialize…).
/** A page of a run's transcript items, oldest first. Mirrors items_store.rs. */
export type ItemsPage = Awaited<ReturnType<typeof commands.agentsItemsPage>>;
/** One transcript item; a tool's result comes as a ~1 KB `resultHead`. */
export type Item = ItemsPage["items"][number];
export type ItemKind = Item["kind"];
/** One run's changes, or why there are none (`available` false). */
export type RunDiff = Awaited<ReturnType<typeof commands.agentsRunDiff>>;
export type RunDiffStat = NonNullable<Awaited<ReturnType<typeof commands.agentsRunDiffStat>>>;
export type BranchCommit = Awaited<ReturnType<typeof commands.agentsThreadCommits>>[number];
/** Diff sources served by `agents_thread_diff_source`. */
export type ThreadDiffSource = "uncommitted" | "branch" | "commit";
/** A follow-up waiting for the thread's next run (composer/queue.rs). */
export type QueuedMessage = Awaited<ReturnType<typeof commands.agentsQueueList>>[number];
export type QueuedKind = QueuedMessage["kind"];
/** What the thread composer sends (composer/mod.rs). */
export type ComposerSend = Parameters<typeof commands.agentsComposerSend>[1];
/** "Fork from here" (fork.rs): the source thread, the run to branch from and the fork's first message. */
export type ForkInput = Parameters<typeof commands.agentsThreadFork>[0];
/** "Rewind to before this run" (rewind.rs): which run, whether files go back too, and `force` past the owner's own edits. */
export type RewindInput = Parameters<typeof commands.agentsRunRewind>[0];
/** `done` false: files changed since the last run (`changedPaths`), so nothing was rewound yet. */
export type RewindResult = Awaited<ReturnType<typeof commands.agentsRunRewind>>;
/** A branch the new-thread composer can start a worktree from (branches.rs). */
export type BranchRef = Awaited<ReturnType<typeof commands.agentsRepoBranches>>[number];
/** Per-repo settle script and auto-pull switch (repo_lifecycle.rs). */
export type RepoLifecycle = Awaited<ReturnType<typeof commands.agentsRepoLifecycleGet>>;
export type RepoLifecycleInput = Parameters<typeof commands.agentsRepoLifecycleSet>[0];
/** The last worktree cleanup: removed and kept worktrees with reasons (cleanup.rs). */
export type CleanupReport = NonNullable<Awaited<ReturnType<typeof commands.agentsWorktreeCleanupReport>>>;
export type CleanupEntry = CleanupReport["kept"][number];
/** A repo command or skill for the `/` menu. */
export type RepoSlashCommand = Awaited<ReturnType<typeof commands.agentsSlashCommands>>[number];

// Types mirror src-tauri/src/modules/agents/{model,state}.rs (camelCase).

export type RunState = "queued" | "starting" | "working" | "needs_you" | "done" | "failed" | "cancelled" | "paused_limit";
export type ThreadState = RunState | "idle";
/** A thread's model choice. Never below Opus 5.5; Auto routes hard work to Fable. */
export type Model = ModelChoice;
export type PermissionMode = "auto" | "manual" | "acceptEdits" | "plan";

export const MODELS: { id: Model; label: string }[] = [
  { id: "auto", label: "Auto" },
  { id: "opus", label: "Opus 5.5" },
  { id: "fable", label: "Fable 5.1" },
];

/** Label for a choice ("auto") or a CLI id ("claude-fable-5-1"). */
export function modelLabel(id: string | null | undefined): string {
  if (!id) return "Auto";
  if (id === "fable" || id === "claude-fable-5-1") return "Fable 5.1";
  if (id === "auto") return "Auto";
  return "Opus 5.5";
}

/** A settings or select value that is not a known choice falls back to Auto. */
export function normaliseModel(v: unknown): Model {
  return v === "opus" || v === "fable" ? v : "auto";
}

export const PERMISSION_MODES: { id: PermissionMode; label: string }[] = [
  { id: "auto", label: "Auto" },
  { id: "manual", label: "Ask before edits" },
  { id: "acceptEdits", label: "Accept edits" },
  { id: "plan", label: "Plan" },
];

/** `--effort` for a thread's runs; "default" leaves the CLI's own (stored as null). */
export type EffortChoice = "default" | "low" | "medium" | "high" | "max";

export const EFFORTS: { id: EffortChoice; label: string }[] = [
  { id: "default", label: "Default effort" },
  { id: "low", label: "Low effort" },
  { id: "medium", label: "Medium effort" },
  { id: "high", label: "High effort" },
  { id: "max", label: "Max effort" },
];

/** A stored effort that is not a known level reads as the default. */
export function normaliseEffort(v: unknown): EffortChoice {
  return EFFORTS.find((e) => e.id === v)?.id ?? "default";
}

export type UsageLevel = "ok" | "warning" | "limited";

/** Mirrors agent_cache::CacheInfo: the shared tool cache agents write to. */
export interface AgentCacheInfo {
  path: string;
  bytes: number;
  exists: boolean;
}

export const api = {
  repos: () => commands.agentsReposList(),
  repoScan: (path: string) => commands.agentsRepoScan(path),
  repoAdd: (input: RepoInput) => commands.agentsRepoAdd(input),
  repoUpdate: (id: number, input: RepoInput) => commands.agentsRepoUpdate(id, input),
  repoRemove: (id: number) => commands.agentsRepoRemove(id),
  worktrees: () => commands.agentsWorktreesList(),
  worktreeRemove: (repoId: number, path: string, force = false) =>
    commands.agentsWorktreeRemove(repoId, path, force),
  threadStart: (input: StartInput) => commands.agentsThreadStart(input),
  threadSend: (threadId: string, prompt: string) => commands.agentsThreadSend(threadId, prompt),
  /** The composer's send: declines a waiting permission prompt with the text as the reason. */
  threadReply: (threadId: string, prompt: string) => commands.agentsThreadReply(threadId, prompt),
  threadStop: (threadId: string) => commands.agentsThreadStop(threadId),
  /** The thread composer's send: attachments, steer or queue, or an answer to a waiting prompt. */
  composerSend: (threadId: string, input: ComposerSend) => commands.agentsComposerSend(threadId, input),
  queueList: (threadId: string) => commands.agentsQueueList(threadId),
  queueEdit: (threadId: string, kind: QueuedKind, id: number, text: string) => commands.agentsQueueEdit(threadId, kind, id, text),
  queueRemove: (threadId: string, kind: QueuedKind, id: number) => commands.agentsQueueRemove(threadId, kind, id),
  queueSendNow: (threadId: string, id: number) => commands.agentsQueueSendNow(threadId, id),
  slashCommands: (threadId: string) => commands.agentsSlashCommands(threadId),
  /** `/clear`: the next run starts a new Claude session. */
  threadClear: (threadId: string) => commands.agentsThreadClear(threadId),
  /** A new thread on its own worktree from the run's end state, carrying the conversation so far. */
  threadFork: (input: ForkInput) => commands.agentsThreadFork(input),
  /** Rewind the conversation (and optionally the files) to before a finished run. */
  runRewind: (input: RewindInput) => commands.agentsRunRewind(input),
  /** Undo the thread's newest rewind while no run started since. */
  rewindUndo: (threadId: string, force = false) => commands.agentsRewindUndo(threadId, force),
  /** `/side`: a read-only side chat forked from the thread's session. */
  sideStart: (threadId: string, question: string) => commands.agentsSideStart(threadId, question),
  /** The side panel closed: stop the side chat if needed and archive it. */
  sideClose: (sideThreadId: string) => commands.agentsSideClose(sideThreadId),
  threadArchive: (threadId: string, archived: boolean) =>
    commands.agentsThreadArchive(threadId, archived),
  threads: (includeArchived = false) => commands.agentsThreadsList(includeArchived),
  /** Settle (done for now) or un-settle; a new run reopens a settled thread. */
  threadSettle: (threadId: string, settled: boolean) => commands.agentsThreadSettle(threadId, settled),
  /** Snooze until `until` (an ISO instant); notifications are muted meanwhile. */
  threadSnooze: (threadId: string, until: string) => commands.agentsThreadSnooze(threadId, until),
  /** Wake a snoozed thread now, or clear the "woke up" marker. */
  threadWake: (threadId: string) => commands.agentsThreadWake(threadId),
  repoBranches: (repoId: number) => commands.agentsRepoBranches(repoId),
  repoLifecycle: (repoId: number) => commands.agentsRepoLifecycleGet(repoId),
  repoLifecycleSet: (input: RepoLifecycleInput) => commands.agentsRepoLifecycleSet(input),
  cleanupReport: () => commands.agentsWorktreeCleanupReport(),
  cleanupRun: () => commands.agentsWorktreeCleanupRun(),
  threadView: (threadId: string) => commands.agentsThreadView(threadId),
  /** Token usage on the thread's newest main-agent message, for the context meter; null when none is stored. */
  threadContext: (threadId: string) => commands.agentsThreadContext(threadId),
  queueStatus: () => commands.agentsQueueStatus(),
  threadUpdate: (threadId: string, patch: ThreadPatch) => commands.agentsThreadUpdate(threadId, patch),
  /** Ask the model for a new title now, replacing the current one. */
  threadRegenerateTitle: (threadId: string) => commands.agentsThreadRegenerateTitle(threadId),
  routePreview: (choice: Model, prompt: string) => commands.agentsRoutePreview(choice, prompt),
  usage: () => commands.agentsUsageGet(),
  runAnyway: (threadId: string) => commands.agentsRunAnyway(threadId),
  itemsPage: (runId: number, beforeOrdinal: number | null, limit: number) => commands.agentsItemsPage(runId, beforeOrdinal, limit),
  itemResult: (runId: number, itemId: string) => commands.agentsItemResult(runId, itemId),
  answerPermission: (requestId: string, allow: boolean, message?: string, updatedInput?: unknown) =>
    commands.agentsPermissionAnswer(requestId, allow, message ?? null, (updatedInput ?? null) as Value),
  allowPermissionForSession: (requestId: string) => commands.agentsPermissionAllowSession(requestId),
  reviewInbox: () => commands.agentsReviewInbox(),
  markReviewed: (runId: number, reviewed: boolean) => commands.agentsRunMarkReviewed(runId, reviewed),
  openInEditor: (path: string) => commands.agentsOpenInEditor(path),
  threadDiff: (threadId: string) => commands.agentsThreadDiff(threadId),
  /** One run's changes between its start and end checkpoints (diff_sources.rs). */
  runDiff: (runId: number, ignoreWhitespace: boolean) => commands.agentsRunDiff(runId, ignoreWhitespace),
  /** "+12 −3 · 4 files" for a finished run with checkpoints; null without them. */
  runDiffStat: (runId: number) => commands.agentsRunDiffStat(runId),
  /** The newest 100 commits on the thread's branch since its base, newest first. */
  threadCommits: (threadId: string) => commands.agentsThreadCommits(threadId),
  threadDiffSource: (threadId: string, source: ThreadDiffSource, sha: string | null, ignoreWhitespace: boolean) =>
    commands.agentsThreadDiffSource(threadId, source, sha, ignoreWhitespace),
  gitActivity: (days = 14) => commands.agentsGitActivity(days),
  pullRequests: (force = false) => commands.agentsPullRequests(force),
  hooksPreview: () => commands.agentsHooksPreview(),
  hooksInstall: () => commands.agentsHooksInstall(),
  cacheInfo: () => commands.agentsCacheInfo(),
  cacheClear: () => commands.agentsCacheClear(),
  remoteStatus: () => commands.agentsRemoteControlStatus(),
  remoteSessions: () => commands.agentsRemoteSessionsList(),
  remoteRefresh: () => commands.agentsRemoteRefresh(),
};
