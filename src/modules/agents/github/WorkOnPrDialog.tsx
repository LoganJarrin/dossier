import { useState } from "react";
import { GitPullRequestArrow } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Textarea } from "@/components/ui/textarea";
import { useStartDefaults, useStartOnPr } from "./hooks";

export type PrTarget = { repoId: number; number: number; title: string; headRefName: string };

const DEFAULT_ASK = "Address the open review comments on this pull request and get its checks passing.";

/** "Work on PR": a new thread in a worktree on the pull request's own branch. */
export function WorkOnPrDialog({ pr, onClose }: { pr: PrTarget | null; onClose: () => void }) {
  return (
    <Dialog open={pr !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        {pr && <WorkOnPrForm key={`${pr.repoId}:${pr.number}`} pr={pr} onClose={onClose} />}
      </DialogContent>
    </Dialog>
  );
}

function WorkOnPrForm({ pr, onClose }: { pr: PrTarget; onClose: () => void }) {
  const [ask, setAsk] = useState(DEFAULT_ASK);
  const defaults = useStartDefaults(pr.repoId);
  const start = useStartOnPr();
  const submit = () =>
    start.mutate(
      { repoId: pr.repoId, number: pr.number, prompt: ask.trim(), model: defaults.model, permissionMode: defaults.permissionMode, effort: null },
      { onSuccess: onClose },
    );
  return (
    <>
      <DialogHeader>
        <DialogTitle>Work on #{pr.number}</DialogTitle>
        <DialogDescription>
          Dossier checks out {pr.headRefName} in a new worktree and starts a thread there. When you push from Dossier, the
          commits go to this pull request.
        </DialogDescription>
      </DialogHeader>
      <p className="truncate text-[12.5px]">{pr.title}</p>
      <Textarea value={ask} onChange={(e) => setAsk(e.target.value)} rows={4} aria-label="What the agent should do" autoFocus />
      <DialogFooter>
        <Button variant="ghost" onClick={onClose}>Cancel</Button>
        <Button disabled={!ask.trim() || start.isPending} onClick={submit}>
          <GitPullRequestArrow />{start.isPending ? "Checking out…" : "Start thread"}
        </Button>
      </DialogFooter>
    </>
  );
}
