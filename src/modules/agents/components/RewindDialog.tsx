import { useState } from "react";
import { History, Undo2 } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { RewindResult, Run, Thread } from "../api";
import { resetTime } from "../format";
import { useRewind, useUndoRewind } from "../hooks";

/** What needs a second look before going ahead: commits already pushed, and files changed since Dossier last left the worktree. */
function ChangedPaths({ result, undo }: { result: RewindResult; undo: boolean }) {
  return (
    <div className="space-y-3">
      {result.pushedCommits.length > 0 && <PushedCommits commits={result.pushedCommits} />}
      {(result.changedPaths.length > 0 || result.morePaths > 0) && <EditedPaths result={result} undo={undo} />}
    </div>
  );
}

function PushedCommits({ commits }: { commits: string[] }) {
  const n = commits.length;
  return (
    <div className="space-y-2">
      <p className="text-[12.5px] text-muted-foreground">
        {n === 1 ? "1 commit is" : `${n} commits are`} already pushed, so the pull request would fall behind. Rewind anyway?
      </p>
      <ul className="selectable max-h-32 overflow-y-auto rounded-md border bg-muted/30 p-2 font-mono text-[11.5px]">
        {commits.map((c) => <li key={c} className="truncate">{c}</li>)}
      </ul>
    </div>
  );
}

function EditedPaths({ result, undo }: { result: RewindResult; undo: boolean }) {
  const lead = result.baselineMissing
    ? "Dossier has no end checkpoint to compare with, so it can't tell which of these changes are yours. Going ahead puts all of them back."
    : undo
      ? "These files changed after the rewind, probably by you. Undoing the rewind replaces them with how they were before it."
      : "These files changed after the last run ended, probably by you. Rewinding the files discards those changes too, though Undo rewind can bring them back.";
  return (
    <div className="space-y-2">
      <p className="text-[12.5px] text-muted-foreground">{lead}</p>
      <ul className="selectable max-h-48 overflow-y-auto rounded-md border bg-muted/30 p-2 font-mono text-[11.5px]">
        {result.changedPaths.map((p) => <li key={p} className="truncate">{p}</li>)}
        {result.morePaths > 0 && <li className="text-muted-foreground">and {result.morePaths} more</li>}
      </ul>
    </div>
  );
}

/**
 * "Rewind to before this run": the conversation (and, by default, the
 * files) go back to how they were before `run`. Files changed since the
 * last run ended are listed first and need "Rewind anyway".
 */
export function RewindDialog({ thread, run, onClose }: { thread: Thread; run: Run; onClose: () => void }) {
  const rewind = useRewind(thread.id);
  const [blocked, setBlocked] = useState<RewindResult | null>(null);
  const canFiles = !!run.startSha;
  const send = (files: boolean, force: boolean) => {
    rewind.mutate(
      { threadId: thread.id, runId: run.id, files, force },
      {
        onSuccess: (out) => {
          if (!out.done) {
            setBlocked(out);
            return;
          }
          if (out.warning) toast.warning(out.warning);
          onClose();
        },
      },
    );
  };
  return (
    <Dialog open onOpenChange={(o) => { if (!o) onClose(); }}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Rewind to before this run</DialogTitle>
          <DialogDescription>
            Files go back to how they were before this run. The next message starts a fresh Claude session with a summary
            of the earlier runs. This run and every later one are marked Rewound, and their messages stay visible.
          </DialogDescription>
        </DialogHeader>
        {blocked ? (
          <ChangedPaths result={blocked} undo={false} />
        ) : (
          <p className="text-[12.5px] text-muted-foreground">
            {canFiles
              ? "Choose Rewind conversation only to keep the files as they are now, so only Claude's memory of these runs goes."
              : "This run has no start checkpoint, so its files can't be put back. You can still rewind the conversation and keep the files as they are now."}
          </p>
        )}
        <DialogFooter>
          <Button variant="ghost" onClick={blocked ? () => setBlocked(null) : onClose}>{blocked ? "Back" : "Cancel"}</Button>
          {blocked ? (
            <Button variant="destructive" onClick={() => send(true, true)} disabled={rewind.isPending}>
              <History />
              Rewind anyway
            </Button>
          ) : (
            <>
              <Button variant="outline" onClick={() => send(false, false)} disabled={rewind.isPending}>Rewind conversation only</Button>
              <Button onClick={() => send(true, false)} disabled={!canFiles || rewind.isPending}>
                <History />
                {rewind.isPending ? "Rewinding…" : "Rewind files and conversation"}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Above the composer after a rewind, until a new run starts: "Undo rewind". */
export function RewindUndoBar({ threadId, rewind }: { threadId: string; rewind: { files: boolean; createdAt: string } }) {
  const undo = useUndoRewind(threadId);
  const [blocked, setBlocked] = useState<RewindResult | null>(null);
  const send = (force: boolean) => {
    undo.mutate(force, {
      onSuccess: (out) => {
        if (out.done) setBlocked(null);
        else setBlocked(out);
      },
    });
  };
  const what = rewind.files ? "the files and the conversation" : "the conversation";
  return (
    <div className="mx-auto flex max-w-[820px] items-center gap-2 px-6 pb-1 text-[12px] text-muted-foreground">
      <History className="size-3.5 shrink-0" />
      <span className="min-w-0 flex-1 truncate">Rewound {what} at {resetTime(rewind.createdAt)}. The next message starts a fresh Claude session.</span>
      <Button size="sm" variant="ghost" onClick={() => send(false)} disabled={undo.isPending}>
        <Undo2 />
        Undo rewind
      </Button>
      {blocked && (
        <Dialog open onOpenChange={(o) => { if (!o) setBlocked(null); }}>
          <DialogContent className="sm:max-w-lg">
            <DialogHeader>
              <DialogTitle>Undo rewind</DialogTitle>
              <DialogDescription>Files, commits and the conversation go back to how they were before the rewind.</DialogDescription>
            </DialogHeader>
            <ChangedPaths result={blocked} undo />
            <DialogFooter>
              <Button variant="ghost" onClick={() => setBlocked(null)}>Cancel</Button>
              <Button variant="destructive" onClick={() => send(true)} disabled={undo.isPending}>
                <Undo2 />
                Undo anyway
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      )}
    </div>
  );
}
