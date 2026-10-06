import { useMemo, useState } from "react";
import { useNavigate } from "react-router";
import { Archive, Check, ExternalLink, MessageSquare, Send, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { CommentsPanel, useComments } from "@/modules/notes/public";
import { api, type ReviewItem } from "../api";
import { formatCost, shortPath, stateLabel } from "../format";
import { useArchiveThread, useMarkReviewed, useRemoveWorktree, useThreadDiff } from "../hooks";
import type { Anchor } from "./DiffViewer";
import { DiffPanel } from "../diff/DiffPanel";
import { StateChip } from "./StatusDot";
import { MergeActions } from "../merge/MergeActions";
import { PreviewRow } from "../preview/PreviewRow";
import { LocalPreviewRow } from "../localPreview/LocalPreviewRow";
import { plural } from "@/lib/format";

const TARGET_KIND = "agents.run";

type CommentAnchor = { file?: string; line?: number; quote?: string };

/** Format unresolved comments as a follow-up prompt for the agent. */
export function commentsToPrompt(comments: { body: string; anchor: CommentAnchor | null; resolved: boolean }[]): string {
  const open = comments.filter((c) => !c.resolved);
  const lines = open.map((c, i) => {
    const where = c.anchor?.file ? `${c.anchor.file}${c.anchor.line ? `:${c.anchor.line}` : ""}` : "general";
    const quote = c.anchor?.quote ? `\n   > ${c.anchor.quote.split("\n").join("\n   > ")}` : "";
    return `${i + 1}. [${where}]${quote}\n   ${c.body.trim()}`;
  });
  return `Please address these review comments on your last changes, then commit:\n\n${lines.join("\n\n")}`;
}

export function ReviewDetail({ item }: { item: ReviewItem }) {
  const { run, thread, summary } = item;
  const navigate = useNavigate();
  const diff = useThreadDiff(thread.id);
  const mark = useMarkReviewed();
  const archive = useArchiveThread();
  const removeWt = useRemoveWorktree();
  const comments = useComments(TARGET_KIND, String(run.id));
  const [anchor, setAnchor] = useState<CommentAnchor | null>(null);
  const [tab, setTab] = useState("response");
  const [sending, setSending] = useState(false);

  const marked = useMemo(() => {
    const s = new Set<string>();
    for (const c of comments.data ?? []) if (c.anchor?.file && c.anchor.line) s.add(`${c.anchor.file}:${c.anchor.line}`);
    return s;
  }, [comments.data]);
  const unresolved = (comments.data ?? []).filter((c) => !c.resolved).length;

  const sendComments = async () => {
    if (!comments.data || unresolved === 0) return;
    setSending(true);
    try {
      await api.threadSend(thread.id, commentsToPrompt(comments.data));
      toast.success(`Sent ${plural(unresolved, "comment")} to the agent`);
      navigate(`/agents/${thread.id}`);
    } catch (e) {
      toast.error(String((e as { message?: string }).message ?? e));
    } finally {
      setSending(false);
    }
  };
  const onQuote = () => {
    const sel = window.getSelection()?.toString().trim();
    if (sel) { setAnchor({ quote: sel.slice(0, 500) }); setTab("comments"); }
  };
  const onLine = (a: Anchor, text: string) => {
    setAnchor({ file: a.file, line: a.line, quote: text.trim().slice(0, 200) || undefined });
    setTab("comments");
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b px-5 py-3">
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-[14px] font-medium">{thread.title}</h2>
          <p className="truncate font-mono text-[11.5px] text-muted-foreground">{thread.repoName} · {thread.branch} · {shortPath(thread.worktreePath)}</p>
        </div>
        <StateChip state={run.state} />
        <MergeActions thread={thread} />
        <Button size="sm" variant="ghost" onClick={() => navigate(`/agents/${thread.id}`)}><Send />Follow-up</Button>
        <Button size="sm" variant="ghost" onClick={() => api.openInEditor(thread.worktreePath).catch((e) => toast.error(String(e.message ?? e)))}><ExternalLink />Open</Button>
        <Button size="sm" variant="outline" onClick={() => mark.mutate({ runId: run.id, reviewed: true })} disabled={mark.isPending}><Check />Mark reviewed</Button>
        <Button size="icon-sm" variant="ghost" title="Archive thread" onClick={() => archive.mutate({ threadId: thread.id, archived: true })}><Archive /></Button>
        <Button
          size="icon-sm"
          variant="ghost"
          title="Remove worktree"
          onClick={() => confirm(`Remove worktree ${shortPath(thread.worktreePath)}?`) && removeWt.mutate({ repoId: thread.repoId, path: thread.worktreePath })}
        >
          <Trash2 />
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-b bg-card/40 px-5 py-2 font-mono text-[11.5px] text-muted-foreground tabular">
        <span>{stateLabel(run.state)} · {formatCost(run.costUsd)} · {run.numTurns ?? "?"} turns</span>
        {summary && (
          <span>
            {plural(summary.filesChanged, "file")} · <span className="text-done">+{summary.insertions}</span> <span className="text-failed">−{summary.deletions}</span> · {plural(summary.commits.length, "commit")}
          </span>
        )}
        {summary && summary.uncommitted.length > 0 && <span className="text-needs">{plural(summary.uncommitted.length, "uncommitted file")}</span>}
        {summary && summary.blocked > 0 && <span className="text-needs" title="Tool calls outside the worktree that Dossier refused">{plural(summary.blocked, "blocked call")}</span>}
        {run.error && <span className="truncate text-failed" title={run.error}>{run.error.slice(0, 120)}</span>}
        <PreviewRow thread={thread} />
        <LocalPreviewRow thread={thread} />
      </div>
      <Tabs value={tab} onValueChange={setTab} className="flex min-h-0 flex-1 flex-col">
        <TabsList variant="line" className="mx-5 mt-2">
          <TabsTrigger value="response">Response</TabsTrigger>
          <TabsTrigger value="changes">Changes {diff.data ? `(${diff.data.length})` : ""}</TabsTrigger>
          <TabsTrigger value="comments">Comments {unresolved > 0 ? `(${unresolved})` : ""}</TabsTrigger>
        </TabsList>
        <TabsContent value="response" className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
          <p onMouseUp={onQuote} className="selectable max-w-[760px] text-[13.5px] leading-6 whitespace-pre-wrap">
            {run.resultText ?? (run.state === "failed" ? "The run ended without a final response." : "No response text.")}
          </p>
          {summary && summary.commits.length > 0 && (
            <div className="mt-5">
              <p className="micro-label mb-1">Commits</p>
              <ul className="font-mono text-[12px]">
                {summary.commits.map((c) => <li key={c.sha}><span className="text-faint">{c.sha}</span> {c.subject}</li>)}
              </ul>
            </div>
          )}
          {summary && summary.diffStat && (
            <pre className="selectable mt-4 font-mono text-[11.5px] text-muted-foreground whitespace-pre-wrap">{summary.diffStat}</pre>
          )}
        </TabsContent>
        <TabsContent value="changes" className="min-h-0 flex-1 overflow-hidden px-5 py-3">
          <DiffPanel
            thread={thread}
            runId={run.id}
            viewer="review"
            onLineClick={onLine}
            marked={marked}
            selected={anchor?.file && anchor.line ? { file: anchor.file, line: anchor.line } : null}
          />
        </TabsContent>
        <TabsContent value="comments" className="min-h-0 flex-1 overflow-y-auto px-5 py-3">
          <div className="mb-3 flex items-center gap-2">
            <Button size="sm" onClick={sendComments} disabled={unresolved === 0 || sending}>
              <MessageSquare />Send {unresolved} {unresolved === 1 ? "comment" : "comments"} to agent
            </Button>
            {anchor && (
              <span className="truncate font-mono text-[11.5px] text-muted-foreground">
                anchored to {anchor.file ? `${anchor.file}:${anchor.line}` : "quote"} · <button className="underline" onClick={() => setAnchor(null)}>clear</button>
              </span>
            )}
          </div>
          <CommentsPanel targetKind={TARGET_KIND} targetId={String(run.id)} anchor={anchor ?? undefined} />
        </TabsContent>
      </Tabs>
    </div>
  );
}
