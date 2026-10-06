import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useParams } from "react-router";
import { ChevronRight, ExternalLink, Square } from "lucide-react";
import { PageHeader } from "@/components/dossier/PageHeader";
import { Button } from "@/components/ui/button";
import { api, modelLabel, type Run, type Thread } from "../api";
import { formatCost, isActive, isLive, resetTime, shortPath, stateLabel } from "../format";
import { useQueueStatus, useRunAnyway, useStopThread, useThreadView } from "../hooks";
import { Transcript } from "../transcript/Transcript";
import { useTranscript } from "../transcript/query";
import { latestTodos, type Todo } from "../transcript/parse";
import { useStickToBottom } from "../transcript/scroll";
import { PermissionCard } from "../components/PermissionCard";
import { ThreadHelp } from "../help/HelpInbox";
import { StateChip } from "../components/StatusDot";
import { ThreadCiBadge } from "../merge/MergeActions";
import { CommitButton } from "../merge/CommitDialog";
import { ThreadTitle } from "../components/ThreadTitle";
import { ThreadMenu } from "../components/ThreadMenu";
import { LifecycleChip } from "../lifecycle/LifecycleMenu";
import { ThreadComposer } from "../composer/ThreadComposer";
import { useToolVisibility, VisibilityControl } from "../transcript/Visibility";
import type { ToolVisibility } from "../transcript/rows";
import { FindBar, useThreadFind } from "../transcript/FindBar";
import type { TranscriptFind } from "../transcript/Transcript";
import { PlanActionsContext, usePlanActions } from "../transcript/PlanCard";
import { QuoteButton } from "../transcript/QuoteButton";
import { appendQuote } from "../transcript/quote";
import { draftKey, updateDraft } from "../composer/drafts";
import { ThreadDetails } from "../details/ThreadDetails";
import { RunChangesLink, RunDiffSheet } from "../diff/RunChanges";
import { ForkRunMenu } from "../components/ForkRunMenu";
import { ThreadLineage } from "../components/ThreadLineage";
import { SidePanel } from "../components/SidePanel";
import { RewindUndoBar } from "../components/RewindDialog";
import { TerminalPanel, TerminalToggle, useTerminalShortcut } from "../terminal/TerminalPanel";
import { FilesView } from "../files/FilesView";
import { PaneTabs, type ThreadPane } from "../files/PaneTabs";

/** On runs a rewind undid; their items stay, dimmed. */
function RewoundChip() {
  return (
    <span className="inline-flex shrink-0 items-center rounded-full border px-2 py-0.5 text-[11px] text-muted-foreground" title="Rewound: Claude no longer remembers this run">
      Rewound
    </span>
  );
}

function RunSection({ thread, run, isLast, scrollEl, onTodos, visibility, find, onChanges }: {
  thread: Thread;
  run: Run;
  /** Open the run's diff (its "Changes" link). */
  onChanges: (runId: number) => void;
  isLast: boolean;
  scrollEl: HTMLElement | null;
  onTodos: (t: Todo[]) => void;
  visibility: ToolVisibility;
  /** The find bar's current match when it is in this run; it opens the run. */
  find: TranscriptFind | null;
}) {
  const [expanded, setOpen] = useState(isLast);
  const open = expanded || find !== null;
  const transcript = useTranscript(open ? run.id : null);
  const items = transcript.data?.items;
  useEffect(() => {
    if (isLast) onTodos(latestTodos(items ?? []));
  }, [items, isLast, onTodos]);
  const rewound = !!run.rewoundAt;
  if (!open) {
    return (
      <div onClick={() => setOpen(true)} className={`flex w-full cursor-pointer items-center gap-2 rounded-md border px-3 py-2 text-[12px] text-muted-foreground hover:bg-accent/40${rewound ? " opacity-60" : ""}`}>
        <button onClick={() => setOpen(true)} className="flex min-w-0 flex-1 items-center gap-2 text-left">
          <ChevronRight className="size-3 shrink-0" />
          {rewound && <RewoundChip />}
          <span className="truncate">{run.prompt.split("\n")[0]}</span>
        </button>
        <RunChangesLink run={run} onOpen={onChanges} />
        <span className="shrink-0">{stateLabel(run.state)} · {formatCost(run.costUsd)}</span>
      </div>
    );
  }
  return (
    <div>
      {rewound && <div className="mb-1"><RewoundChip /></div>}
      <div className="mb-1 flex justify-end empty:hidden"><RunChangesLink run={run} onOpen={onChanges} /></div>
      <div className={rewound ? "opacity-60" : undefined}>
        <Transcript runId={run.id} live={isLive(run.state)} scrollEl={scrollEl} visibility={visibility} find={find} />
      </div>
      {run.state === "queued" && <p className="text-[12px] text-muted-foreground">Queued. It starts when a slot frees up.</p>}
      {run.state === "paused_limit" && (
        <p className="text-[12px] text-needs">
          Paused by a Claude usage limit. The worktree and session are kept
          {run.resumeAt ? `, and it continues after ${resetTime(new Date(run.resumeAt * 1000).toISOString())}.` : "."}
        </p>
      )}
      {run.model && (
        <p className="mt-1 text-[11px] text-faint">{modelLabel(run.model)}{run.modelReason ? ` · ${run.modelReason}` : ""}</p>
      )}
      <ForkRunMenu thread={thread} run={run} />
      {run.error && run.state === "failed" && (
        <p className="selectable mt-2 rounded-md border border-failed/40 bg-failed/5 p-2 font-mono text-[11.5px] whitespace-pre-wrap text-failed">{run.error}</p>
      )}
    </div>
  );
}

/**
 * One mount per thread: the draft, the todo list and every pending callback
 * belong to the thread they were made on, so switching threads (palette,
 * notch, Home) starts clean instead of sending A's draft to B.
 */
export function ThreadPage() {
  const { threadId = "" } = useParams();
  return <ThreadView key={threadId} threadId={threadId} />;
}

function ThreadView({ threadId }: { threadId: string }) {
  const view = useThreadView(threadId);
  const stop = useStopThread();
  const queue = useQueueStatus();
  const runAnyway = useRunAnyway(threadId);
  const [todos, setTodos] = useState<Todo[]>([]);
  const [diffRun, setDiffRun] = useState<number | null>(null);
  const storedVisibility = useToolVisibility((s) => s.mode);
  const bottom = useRef<HTMLDivElement>(null);
  const [scrollEl, setScrollEl] = useState<HTMLDivElement | null>(null);
  const t = view.data?.thread;
  const runList = view.data?.runs ?? [];
  const pending = view.data?.pendingPermissions ?? [];
  const live = t ? isActive(t.state) : false;
  const find = useThreadFind(runList);
  // Find searches hidden calls too, so the transcript shows everything while it is open.
  const visibility = find.open ? "all" : storedVisibility;
  useStickToBottom(live ? scrollEl : null);
  const paused = t?.state === "paused_limit";
  const held = t?.state === "queued" && (queue.data?.heldForUsage ?? false);
  const cost = useMemo(() => runList.reduce((s, r) => s + (r.costUsd ?? 0), 0), [runList]);
  const tokens = useMemo(() => runList.reduce((s, r) => s + (r.inputTokens ?? 0) + (r.outputTokens ?? 0), 0), [runList]);
  const planActions = usePlanActions(t, runList.length ? runList[runList.length - 1].id : null, pending);
  const composerBox = useRef<HTMLDivElement>(null);
  const [closedSide, setClosedSide] = useState<string | null>(null);
  const sideId = view.data?.sideThreadId ?? null;
  const [pane, setPane] = useState<ThreadPane>("transcript");
  useTerminalShortcut(threadId, !view.data?.thread.sideOfThreadId);
  // The composer exposes no focus handle, so its textarea is found in the box around it.
  const quote = useCallback((text: string) => {
    updateDraft(draftKey(threadId), (d) => appendQuote(d, text));
    requestAnimationFrame(() => {
      const box = composerBox.current?.querySelector("textarea");
      if (!box) return;
      box.focus();
      box.setSelectionRange(box.value.length, box.value.length);
    });
  }, [threadId]);

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [runList.length, pending.length, t?.state]);

  // Opening a thread that woke from a snooze clears its "woke up" marker.
  const woke = !!t?.wokeAt && !t?.snoozedUntil;
  useEffect(() => {
    if (woke) api.threadWake(threadId).catch(() => {});
  }, [woke, threadId]);

  if (!t) return <div className="p-6 text-[13px] text-muted-foreground">{view.isError ? "This thread no longer exists." : "Loading…"}</div>;

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={<ThreadTitle threadId={threadId} title={t.title} />}
        description={`${t.repoName} · ${t.branch}`}
        actions={
          <>
            <ThreadDetails thread={t} runs={runList} merge={view.data?.merge} />
            <VisibilityControl />
            <LifecycleChip thread={t} />
            <StateChip state={t.state} />
            <ThreadCiBadge merge={view.data?.merge} />
            {!t.sideOfThreadId && <CommitButton thread={t} />}
            <Button size="sm" variant="ghost" onClick={() => api.openInEditor(t.worktreePath)} title={shortPath(t.worktreePath)}><ExternalLink />Open</Button>
            {!t.sideOfThreadId && <TerminalToggle threadId={threadId} />}
            {(paused || held) && (
              <Button size="sm" variant="outline" onClick={() => runAnyway.mutate()} disabled={runAnyway.isPending} title={paused ? "Resume now instead of waiting for the reset" : "Start past the usage hold"}>
                {held ? "Held: usage · Run anyway" : "Run anyway"}
              </Button>
            )}
            {(live || paused) && (
              <Button size="sm" variant="outline" onClick={() => stop.mutate(threadId)} disabled={stop.isPending}><Square />Stop</Button>
            )}
            <ThreadMenu thread={t} />
          </>
        }
      />
      <ThreadLineage thread={t} forkedFromTitle={view.data?.forkedFromTitle ?? null} sideOfTitle={view.data?.sideOfTitle ?? null} />
      <PaneTabs pane={pane} onChange={setPane} />
      {pane === "files" && <FilesView thread={t} />}
      {find.open && pane === "transcript" && <FindBar find={find} />}
      <PlanActionsContext.Provider value={planActions}>
      <div ref={setScrollEl} className={pane === "transcript" ? "min-h-0 flex-1 overflow-y-auto" : "hidden"}>
        <div className="mx-auto max-w-[820px] space-y-4 px-6 py-5">
          {runList.map((r, i) => (
            <RunSection key={r.id} thread={t} run={r} isLast={i === runList.length - 1} scrollEl={scrollEl} onTodos={setTodos} visibility={visibility} find={find.focus?.runId === r.id ? find.focus : null} onChanges={setDiffRun} />
          ))}
          {pending.map((p) => <PermissionCard key={p.requestId} request={p} threadId={threadId} />)}
          <ThreadHelp requests={view.data?.help ?? []} />
          <div ref={bottom} />
        </div>
      </div>
      </PlanActionsContext.Provider>
      <QuoteButton container={scrollEl} onQuote={quote} />
      <RunDiffSheet thread={t} runId={diffRun} onClose={() => setDiffRun(null)} />
      {view.data?.rewindUndo && !live && <RewindUndoBar threadId={threadId} rewind={view.data.rewindUndo} />}
      <div ref={composerBox}>
        <ThreadComposer thread={t} runs={runList} pending={pending} live={live} cost={cost} tokens={tokens} todos={todos} />
      </div>
      {!t.sideOfThreadId && <TerminalPanel thread={t} />}
      {sideId && sideId !== closedSide && <SidePanel key={sideId} threadId={threadId} sideThreadId={sideId} onClose={() => setClosedSide(sideId)} />}
    </div>
  );
}
