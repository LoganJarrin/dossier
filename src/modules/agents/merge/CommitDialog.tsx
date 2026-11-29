import { useState } from "react";
import { GitCommitHorizontal } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Textarea } from "@/components/ui/textarea";
import type { Thread } from "../api";
import { isActive } from "../format";
import type { CommitDraft } from "./api";
import { useCommitApply, useCommitDraft } from "./hooks";

const SHOWN_FILES = 12;

function CommitForm({ thread, draft, onDone }: { thread: Thread; draft: CommitDraft; onDone: () => void }) {
  const apply = useCommitApply(thread.id);
  const [message, setMessage] = useState(draft.message);
  const more = draft.files.length - SHOWN_FILES;
  return (
    <>
      <Textarea
        value={message}
        onChange={(e) => setMessage(e.target.value)}
        rows={7}
        className="font-mono text-[12px]"
        aria-label="Commit message"
        autoFocus
      />
      {draft.note && <p className="text-[11.5px] text-muted-foreground">{draft.note} The message above is a placeholder; edit it before committing.</p>}
      <div className="max-h-32 overflow-y-auto rounded-md border bg-card/40 px-3 py-2 font-mono text-[11.5px] text-muted-foreground">
        {draft.files.slice(0, SHOWN_FILES).map((f) => <div key={f} className="truncate">{f}</div>)}
        {more > 0 && <div>…and {more} more</div>}
      </div>
      <DialogFooter>
        <Button variant="ghost" onClick={onDone}>Cancel</Button>
        <Button disabled={!message.trim() || apply.isPending} onClick={() => apply.mutate(message, { onSuccess: onDone })}>
          <GitCommitHorizontal />{apply.isPending ? "Committing…" : "Commit"}
        </Button>
      </DialogFooter>
    </>
  );
}

/** "Commit": Dossier commits everything in the worktree with a message the model drafts and you can edit. */
export function CommitButton({ thread, hasChanges = true }: { thread: Thread; hasChanges?: boolean }) {
  const draftQ = useCommitDraft(thread.id);
  const [draft, setDraft] = useState<CommitDraft | null>(null);
  const live = isActive(thread.state);
  const close = () => setDraft(null);
  const start = () => draftQ.mutate(undefined, { onSuccess: (d) => setDraft(d) });
  const title = live ? "Wait for the agent to finish" : hasChanges ? "Commit every change in the worktree with a suggested message" : "Nothing to commit";
  return (
    <>
      <Button size="sm" variant="outline" disabled={live || !hasChanges || draftQ.isPending} onClick={start} title={title}>
        <GitCommitHorizontal />{draftQ.isPending ? "Writing message…" : "Commit"}
      </Button>
      <Dialog open={draft !== null} onOpenChange={(o) => !o && close()}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Commit {draft?.files.length ?? 0} {draft?.files.length === 1 ? "file" : "files"}</DialogTitle>
            <DialogDescription>
              Dossier commits every change in {thread.branch}, untracked files included. Edit the message if you like; it stays
              in the type: description form and never carries attribution lines.
            </DialogDescription>
          </DialogHeader>
          {draft && <CommitForm key={draft.message} thread={thread} draft={draft} onDone={close} />}
        </DialogContent>
      </Dialog>
    </>
  );
}
