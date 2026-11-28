import { useState, type KeyboardEvent } from "react";
import { Image as ImageIcon, Pencil, Send, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import type { QueuedMessage } from "../api";
import { useQueueActions, useQueuedMessages } from "../hooks";

function QueuedRow({ threadId, m, live }: { threadId: string; m: QueuedMessage; live: boolean }) {
  const { edit, remove, sendNow } = useQueueActions(threadId);
  const [draft, setDraft] = useState<string | null>(null);
  const busy = edit.isPending || remove.isPending || sendNow.isPending;
  const save = () => {
    const text = draft?.trim();
    if (!text) return;
    edit.mutateAsync({ kind: m.kind, id: m.id, text }).then(() => setDraft(null), () => undefined);
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      setDraft(null);
    } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      save();
    }
  };

  return (
    <li className="group rounded-md border bg-background/60 px-2 py-1.5 text-[12px]">
      <div className="flex items-start gap-2">
        <span className="mt-px shrink-0 rounded bg-muted px-1 text-[10px] text-muted-foreground" title={m.kind === "run" ? "A run waiting to start" : "Goes out when the current run ends"}>
          {m.kind === "run" ? "Waiting run" : "Next run"}
        </span>
        {draft === null ? (
          <p className="line-clamp-2 min-w-0 flex-1 whitespace-pre-wrap break-words">{m.text}</p>
        ) : (
          <Textarea
            autoFocus
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={onKey}
            className="min-h-[48px] flex-1 resize-none text-[12px]"
            aria-label="Edit queued message"
          />
        )}
        {m.images.length > 0 && (
          <span className="mt-px flex shrink-0 items-center gap-0.5 text-[10.5px] text-muted-foreground" title={`${m.images.length} image(s) attached`}>
            <ImageIcon className="size-3" />{m.images.length}
          </span>
        )}
        <div className="flex shrink-0 items-center gap-0.5">
          {draft === null ? (
            <>
              {m.kind === "held" && (
                <Button size="sm" variant="ghost" className="h-6 gap-1 px-1.5 text-[11px]" disabled={busy} onClick={() => sendNow.mutate(m.id)} title={live ? "Send to Claude now; it reads it at its next step" : "Send now as a new run"}>
                  <Send className="size-3" />Send now
                </Button>
              )}
              <Button size="icon-sm" variant="ghost" className="size-6" disabled={busy} onClick={() => setDraft(m.text)} aria-label="Edit" title="Edit"><Pencil className="size-3" /></Button>
              <Button size="icon-sm" variant="ghost" className="size-6" disabled={busy} onClick={() => remove.mutate({ kind: m.kind, id: m.id })} aria-label="Remove" title={m.kind === "run" ? "Remove (cancels the waiting run)" : "Remove"}><X className="size-3" /></Button>
            </>
          ) : (
            <>
              <Button size="sm" className="h-6 px-2 text-[11px]" disabled={busy || !draft.trim()} onClick={save} title="Save (⌘↵)">Save</Button>
              <Button size="sm" variant="ghost" className="h-6 px-2 text-[11px]" onClick={() => setDraft(null)} title="Cancel (Esc)">Cancel</Button>
            </>
          )}
        </div>
      </div>
    </li>
  );
}

/** Follow-ups waiting for the next run, above the thread composer, with Edit, Remove and Send now. */
export function QueuePanel({ threadId, live }: { threadId: string; live: boolean }) {
  const q = useQueuedMessages(threadId);
  const items = q.data ?? [];
  if (items.length === 0) return null;
  return (
    <div className="mb-2">
      <p className="micro-label mb-1">Queued · {items.length}</p>
      <ul className="space-y-1">{items.map((m) => <QueuedRow key={`${m.kind}-${m.id}`} threadId={threadId} m={m} live={live} />)}</ul>
      <p className="mt-1 text-[10.5px] text-faint">Only queued messages can be edited. A message sent while Claude works goes straight to it and can't be changed.</p>
    </div>
  );
}
