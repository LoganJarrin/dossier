import { useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router";
import { GitFork, History, MoreHorizontal } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Textarea } from "@/components/ui/textarea";
import type { Run, Thread } from "../api";
import { isActive, isTerminal } from "../format";
import { useForkThread } from "../hooks";
import { RewindDialog } from "./RewindDialog";

/**
 * A finished run's "…" menu in the transcript, with "Fork from here": a new
 * thread on its own worktree, starting from this run's end state and
 * carrying the conversation so far; and "Rewind to before this run".
 */
export function ForkRunMenu({ thread, run }: { thread: Thread; run: Run }) {
  const [open, setOpen] = useState(false);
  const [rewinding, setRewinding] = useState(false);
  if (thread.sideOfThreadId || !isTerminal(run.state)) return null;
  return (
    <div className="mt-1 flex justify-end">
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button size="icon-sm" variant="ghost" className="size-6 text-muted-foreground" aria-label="Run actions">
            <MoreHorizontal />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-56">
          <DropdownMenuItem onSelect={() => setOpen(true)}>
            <GitFork />
            Fork from here
          </DropdownMenuItem>
          {!run.rewoundAt && (
            <DropdownMenuItem onSelect={() => setRewinding(true)} disabled={isActive(thread.state)}>
              <History />
              Rewind to before this run
            </DropdownMenuItem>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      {open && <ForkDialog thread={thread} run={run} onClose={() => setOpen(false)} />}
      {rewinding && <RewindDialog thread={thread} run={run} onClose={() => setRewinding(false)} />}
    </div>
  );
}

function ForkDialog({ thread, run, onClose }: { thread: Thread; run: Run; onClose: () => void }) {
  const fork = useForkThread();
  const navigate = useNavigate();
  const [prompt, setPrompt] = useState("");
  const canFork = prompt.trim().length > 0 && !fork.isPending;
  const submit = () => {
    if (!canFork) return;
    fork.mutate(
      { sourceThreadId: thread.id, runId: run.id, prompt: prompt.trim() },
      {
        onSuccess: (t) => {
          onClose();
          navigate(`/agents/${t.id}`);
        },
      },
    );
  };
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      submit();
    }
  };
  return (
    <Dialog open onOpenChange={(o) => { if (!o) onClose(); }}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Fork from here</DialogTitle>
          <DialogDescription>
            The fork is a new thread on its own worktree, starting from this run's end state (its checkpoint when one was
            recorded, otherwise the branch's last commit, so uncommitted changes stay behind). Fork carries the conversation
            so far: Claude gets the whole session as it is now, including anything after this run.
          </DialogDescription>
        </DialogHeader>
        <Textarea
          autoFocus
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
          onKeyDown={onKey}
          placeholder="What should the fork try instead?"
          className="min-h-[96px] text-[13px]"
        />
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button onClick={submit} disabled={!canFork}>
            <GitFork />
            {fork.isPending ? "Making the worktree…" : "Fork (⌘↵)"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
