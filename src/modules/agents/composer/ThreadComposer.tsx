import { useRef, useState, type KeyboardEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowUp, ListPlus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import { MODELS, normaliseEffort, PERMISSION_MODES, type Model, type PermissionMode, type PermissionRequest, type Run, type Thread } from "../api";
import { formatCost } from "../format";
import { toast } from "sonner";
import { useClearSession, useSendFollowUp, useStartSide, useUpdateThread } from "../hooks";
import { transcriptKeys, type RunTranscript } from "../transcript/query";
import type { Todo } from "../transcript/parse";
import { draftKey, useDraft } from "./drafts";
import { composerAction, cycle, keyOf, sendHint } from "./keys";
import { promptHistory, recallStep, type RecallCursor } from "./recall";
import { useSendKey } from "./settings";
import { EffortPicker } from "./EffortPicker";
import { parseCommand, sideQuestion } from "./slash";
import { ATTACHMENTS_ONLY_PROMPT } from "./attachments";
import { AttachButton, AttachmentChips } from "./AttachmentChips";
import { QueuePanel } from "./QueuePanel";
import { SlashMenu } from "./SlashMenu";
import { useAttachments } from "./useAttachments";
import { useSlashMenu } from "./useSlashMenu";

const MODE_IDS = PERMISSION_MODES.map((m) => m.id);

interface Props {
  thread: Thread;
  runs: readonly Run[];
  pending: readonly PermissionRequest[];
  live: boolean;
  cost: number;
  tokens: number;
  todos: readonly Todo[];
}

function TodoCard({ todos }: { todos: readonly Todo[] }) {
  return (
    <div className="mb-2 rounded-md border bg-card/60 p-2.5 text-[12px]">
      <p className="micro-label mb-1">Task progress · {todos.filter((x) => x.status === "completed").length}/{todos.length}</p>
      <ul className="space-y-0.5">
        {todos.map((x, i) => (
          <li key={i} className={cn("flex items-center gap-2", x.status === "completed" && "text-muted-foreground line-through")}>
            <span className={cn("inline-block size-1.5 rounded-full", x.status === "completed" ? "bg-done" : x.status === "in_progress" ? "bg-running animate-pulse" : "bg-faint")} />
            {x.content}
          </li>
        ))}
      </ul>
    </div>
  );
}

function placeholderFor(pending: readonly PermissionRequest[], live: boolean): string {
  if (pending.some((r) => r.toolName === "AskUserQuestion")) return "Type your answer; Claude reads it as your reply";
  if (pending.length > 0) return "Reply to decline the request; Claude reads your reply as the reason";
  return live
    ? "Claude is working: it reads this at its next step (⌘⇧↵ queues it for the next run instead)"
    : "Send a follow-up, / for commands; the session resumes with context";
}

/**
 * The thread page's follow-up composer: its draft, ↑ recall, the send key,
 * the model/effort/mode shortcuts, attachments, the `/` menu, `/clear`, and
 * the queue of follow-ups waiting for the next run.
 */
export function ThreadComposer({ thread: t, runs, pending, live, cost, tokens, todos }: Props) {
  const qc = useQueryClient();
  const send = useSendFollowUp(t.id);
  const update = useUpdateThread(t.id);
  const clear = useClearSession(t.id);
  const side = useStartSide(t.id);
  const sendKey = useSendKey();
  const { text, setDraft, show } = useDraft(draftKey(t.id));
  const recall = useRef<RecallCursor>(null);
  const [modelOpen, setModelOpen] = useState(false);
  const [effortOpen, setEffortOpen] = useState(false);
  const atts = useAttachments();

  const edit = (value: string) => {
    recall.current = null;
    setDraft(value);
  };
  const slash = useSlashMenu(t.id, text, edit);
  const busy = send.isPending || clear.isPending || side.isPending;
  const canSend = (text.trim().length > 0 || atts.items.length > 0) && !busy;

  const deliver = (prompt: string, queue: boolean) => {
    // Cleared through the promise so a send that lands after leaving the page still clears the stored draft; the hook toasts errors.
    send.mutateAsync({ prompt, attachments: atts.payload(), queue }).then((res) => {
      edit("");
      atts.clear();
      if (res.queued) toast.success("Queued for the next run");
    }, () => undefined);
  };

  const submit = (queue = false) => {
    const p = text.trim();
    if (!canSend) return;
    // "/side …" and "/btw …" open a read-only side chat; they never reach this thread, live or not.
    const question = sideQuestion(p);
    if (question !== null) {
      if (!question) toast.error("Write your question after the command, e.g. /side why does this test hang?");
      else if (atts.items.length > 0) toast.error("Side chats take text only; remove the attachments first");
      else side.mutateAsync(question).then(() => edit(""), () => undefined);
      return;
    }
    const cmd = parseCommand(p);
    if (cmd?.name === "clear") {
      // "/clear more text" clears, then sends the rest as the new session's first message.
      clear.mutateAsync().then(() => {
        toast.success("The next run starts a new Claude session");
        // While a run is live the rest waits for the new session instead of steering the old one.
        if (cmd.rest || atts.items.length > 0) deliver(cmd.rest || ATTACHMENTS_ONLY_PROMPT, queue || live);
        else edit("");
      }, () => undefined);
      return;
    }
    // Slash commands (/compact, the repo's) wait for the turn to end rather than steering into it.
    deliver(p || ATTACHMENTS_ONLY_PROMPT, queue || (live && cmd !== null));
  };
  // Read at the key press from the runs' cached transcripts; nothing is fetched for recall.
  const history = () => promptHistory(runs.map((r) => ({ prompt: r.prompt, items: qc.getQueryData<RunTranscript>(transcriptKeys.items(r.id))?.items })));

  // On the box around the textarea and its pickers: model, effort and mode work from either; send, queue, recall and the / menu only from the textarea.
  const onKey = (e: KeyboardEvent<HTMLElement>) => {
    if (e.target instanceof HTMLTextAreaElement && slash.onKey(e)) return;
    const action = composerAction(keyOf(e), sendKey);
    if (action === null || action === "background") return;
    if (action === "model" || action === "mode" || action === "effort") {
      e.preventDefault();
      if (action === "model") setModelOpen(true);
      else if (action === "effort") setEffortOpen(true);
      else update.mutate({ mode: cycle(MODE_IDS, t.permissionMode as PermissionMode) });
      return;
    }
    if (!(e.target instanceof HTMLTextAreaElement)) return;
    if (action === "send" || action === "queue") {
      e.preventDefault();
      submit(action === "queue");
      return;
    }
    const step = recallStep(history(), recall.current, text, action === "recallUp" ? "up" : "down");
    if (!step) return;
    e.preventDefault();
    recall.current = step.cursor;
    show(step.text);
  };

  return (
    <div className="border-t bg-background">
      <div className="mx-auto max-w-[820px] px-6 py-3">
        {todos.length > 0 && live && <TodoCard todos={todos} />}
        <QueuePanel threadId={t.id} live={live} />
        <div
          className={cn("relative rounded-lg border bg-card p-2", atts.dragging && "border-dashed border-foreground/50")}
          onKeyDown={onKey}
          {...atts.dropProps}
        >
          {slash.open && <SlashMenu entries={slash.entries} active={slash.active} onPick={slash.pick} onHover={slash.setActive} loading={slash.loading} />}
          <AttachmentChips items={atts.items} onRemove={atts.remove} />
          <Textarea
            value={text}
            onChange={(e) => edit(e.target.value)}
            onPaste={atts.onPaste}
            placeholder={placeholderFor(pending, live)}
            className="min-h-[52px] resize-none border-0 bg-transparent px-1.5 text-[13px] shadow-none focus-visible:ring-0"
          />
          <div className="flex items-center gap-3 px-1 text-[11px] text-muted-foreground">
            <AttachButton onFiles={(f) => void atts.add(f)} className="size-6" />
            <Select value={t.permissionMode} onValueChange={(v) => update.mutate({ mode: v as PermissionMode })}>
              <SelectTrigger size="sm" className="h-6 border-0 px-1 text-[11px] shadow-none" aria-label="Permission mode" title="Permission mode (⌘⇧A cycles)"><SelectValue /></SelectTrigger>
              <SelectContent>{PERMISSION_MODES.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}</SelectContent>
            </Select>
            <span>·</span>
            <Select value={t.model} onValueChange={(v) => update.mutate({ model: v as Model })} open={modelOpen} onOpenChange={setModelOpen}>
              <SelectTrigger size="sm" className="h-6 border-0 px-1 text-[11px] shadow-none" aria-label="Model" title="Model (⌘⇧M)"><SelectValue /></SelectTrigger>
              <SelectContent>{MODELS.map((m) => <SelectItem key={m.id} value={m.id}>{m.label}</SelectItem>)}</SelectContent>
            </Select>
            <EffortPicker value={normaliseEffort(t.effort)} onChange={(v) => update.mutate({ effort: v })} open={effortOpen} onOpenChange={setEffortOpen} className="h-6 border-0 px-1 shadow-none" />
            <span>·</span>
            <span className="tabular">{formatCost(cost)} · {Math.round(tokens / 1000)}k tokens</span>
            {t.newSessionNext && <span className="rounded border px-1.5 text-[10.5px]" title="Sent /clear: the next run starts without the earlier conversation">New session next</span>}
            <span className="ml-auto text-faint">{sendHint(sendKey)}</span>
            {live && (
              <Button size="icon-sm" variant="ghost" onClick={() => submit(true)} disabled={!canSend} aria-label="Queue for the next run" title="Queue for the next run (⌘⇧↵)"><ListPlus /></Button>
            )}
            <Button size="icon-sm" onClick={() => submit()} disabled={!canSend} aria-label="Send" title={live ? `Send to Claude now; it can't be edited once sent (${sendHint(sendKey)})` : `Send (${sendHint(sendKey)})`}><ArrowUp /></Button>
          </div>
        </div>
      </div>
    </div>
  );
}
