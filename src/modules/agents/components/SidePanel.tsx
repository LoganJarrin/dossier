import { useState, type KeyboardEvent } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ArrowUp, Square } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { Textarea } from "@/components/ui/textarea";
import { errorMessage } from "@/lib/ipc";
import { api } from "../api";
import { isActive, isLive, stateLabel } from "../format";
import { keys, useCloseSide, useStopThread, useThreadView } from "../hooks";
import { Transcript } from "../transcript/Transcript";
import { PlanActionsContext } from "../transcript/PlanCard";
import { PermissionCard } from "./PermissionCard";

/**
 * The thread page's side chat (`/side`, `/btw`): a slide-over with the side
 * chat's own transcript and a small composer for follow-up questions. It
 * reads the thread's conversation and worktree but never writes; closing
 * it archives the side chat.
 */
export function SidePanel({ threadId, sideThreadId, onClose }: { threadId: string; sideThreadId: string; onClose: () => void }) {
  const view = useThreadView(sideThreadId);
  const close = useCloseSide(threadId);
  const stop = useStopThread();
  const [scrollEl, setScrollEl] = useState<HTMLDivElement | null>(null);
  const side = view.data?.thread;
  const runs = view.data?.runs ?? [];
  const pending = view.data?.pendingPermissions ?? [];
  const live = side ? isActive(side.state) : false;
  return (
    <Sheet modal={false} open onOpenChange={(o) => {
      if (o) return;
      // Hidden at once: a side chat that is still answering is archived only after it stops.
      onClose();
      close.mutate(sideThreadId);
    }}>
      <SheetContent side="right" className="w-[480px] gap-0 p-0 sm:max-w-[480px]" onInteractOutside={(e) => e.preventDefault()}>
        <SheetHeader className="border-b px-4 py-3">
          <SheetTitle className="truncate pr-6 text-[14px]">{side?.title ?? "Side chat"}</SheetTitle>
          <SheetDescription className="text-[12px]">
            Read-only: it sees this thread's conversation and worktree but can't change anything. Closing it ends the chat.
          </SheetDescription>
        </SheetHeader>
        <div ref={setScrollEl} className="min-h-0 flex-1 overflow-y-auto">
          <PlanActionsContext.Provider value={null}>
            <div className="space-y-4 px-4 py-4">
              {runs.map((r) => (
                <div key={r.id}>
                  <Transcript runId={r.id} live={isLive(r.state)} scrollEl={scrollEl} />
                  {r.state === "queued" && <p className="text-[12px] text-muted-foreground">Queued. It starts when a slot frees up.</p>}
                  {r.error && r.state === "failed" && (
                    <p className="selectable mt-2 rounded-md border border-failed/40 bg-failed/5 p-2 font-mono text-[11.5px] whitespace-pre-wrap text-failed">{r.error}</p>
                  )}
                </div>
              ))}
              {pending.map((p) => <PermissionCard key={p.requestId} request={p} threadId={sideThreadId} />)}
              {!side && <p className="text-[12px] text-muted-foreground">{view.isError ? "This side chat no longer exists." : "Loading…"}</p>}
            </div>
          </PlanActionsContext.Provider>
        </div>
        <SideComposer sideThreadId={sideThreadId} live={live} onStop={() => stop.mutate(sideThreadId)} stateText={side ? stateLabel(side.state) : ""} />
      </SheetContent>
    </Sheet>
  );
}

function SideComposer({ sideThreadId, live, onStop, stateText }: { sideThreadId: string; live: boolean; onStop: () => void; stateText: string }) {
  const qc = useQueryClient();
  const [text, setText] = useState("");
  const send = useMutation({
    mutationFn: (prompt: string) => api.threadSend(sideThreadId, prompt),
    onSuccess: () => {
      setText("");
      qc.invalidateQueries({ queryKey: keys.thread(sideThreadId) });
      qc.invalidateQueries({ queryKey: keys.queue });
    },
    onError: (e: unknown) => toast.error(errorMessage(e)),
  });
  const canSend = text.trim().length > 0 && !send.isPending;
  const submit = () => {
    if (canSend) send.mutate(text.trim());
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      submit();
    }
  };
  return (
    <div className="border-t p-3">
      <div className="rounded-lg border bg-card p-2">
        <Textarea
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKey}
          placeholder={live ? "Claude is answering; this reaches it at its next step" : "Ask a follow-up on the side"}
          className="min-h-[44px] resize-none border-0 bg-transparent px-1.5 text-[13px] shadow-none focus-visible:ring-0"
        />
        <div className="flex items-center gap-2 px-1 text-[11px] text-muted-foreground">
          <span>Plan mode · read-only{stateText ? ` · ${stateText}` : ""}</span>
          <span className="ml-auto" />
          {live && <Button size="icon-sm" variant="ghost" onClick={onStop} aria-label="Stop the side chat" title="Stop"><Square /></Button>}
          <Button size="icon-sm" onClick={submit} disabled={!canSend} aria-label="Send" title="Send (↵)"><ArrowUp /></Button>
        </div>
      </div>
    </div>
  );
}
