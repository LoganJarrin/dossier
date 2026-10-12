import { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { GitMerge, GitPullRequestCreate, RefreshCw, Upload, Wrench } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import type { Thread } from "../api";
import { isActive } from "../format";
import { MERGE_METHODS, type MergeInfo } from "./api";
import { CiBadge } from "./CiBadge";
import { CommitButton } from "./CommitDialog";
import { useCiRefresh, useCreatePr, useMerge, useMergePr, usePushToPr, useRepoMergeSettings, useSendFailures, useSetAutoMerge, useThreadGithub } from "./hooks";

/** "Merge when checks pass": Dossier merges the PR on its next check once everything allows it. */
function AutoMergeToggle({ threadId }: { threadId: string }) {
  const gh = useThreadGithub(threadId);
  const set = useSetAutoMerge(threadId);
  const on = gh.data?.autoMerge ?? false;
  const note = gh.data?.autoMergeNote ?? null;
  return (
    <label
      className="flex items-center gap-1.5 text-[12px] text-muted-foreground"
      title={note ?? "Merge once checks pass, GitHub reports no conflicts, any required review approves, and the worktree has nothing unpushed"}
    >
      <Switch checked={on} disabled={set.isPending || gh.isPending} onCheckedChange={(v) => set.mutate(v)} />
      Merge when checks pass
      {note && !on && <span className="text-needs">(stopped)</span>}
    </label>
  );
}

function ConfirmMerge({ thread, number, open, onOpenChange }: { thread: Thread; number: number; open: boolean; onOpenChange: (o: boolean) => void }) {
  const merge = useMergePr(thread.id);
  const settings = useRepoMergeSettings(thread.repoId);
  const method = settings.data?.settings.mergeMethod ?? "squash";
  const label = MERGE_METHODS.find((m) => m.id === method)?.label ?? method;
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Merge pull request #{number}?</DialogTitle>
          <DialogDescription>
            {label} into {thread.baseRef} and delete the remote branch. Dossier then archives this thread and removes its worktree,
            so make sure nothing in it is still needed.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>Cancel</Button>
          <Button disabled={merge.isPending} onClick={() => merge.mutate(undefined, { onSuccess: () => onOpenChange(false) })}>
            <GitMerge />{merge.isPending ? "Merging…" : "Merge"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Create PR → CI badge → send failures / merge, for the Review header. */
export function MergeActions({ thread }: { thread: Thread }) {
  const merge = useMerge(thread.id);
  const create = useCreatePr(thread.id);
  const refresh = useCiRefresh(thread.id);
  const failures = useSendFailures(thread.id);
  const push = usePushToPr(thread.id);
  const [confirming, setConfirming] = useState(false);
  const m = merge.data;
  const live = isActive(thread.state);
  const openPr = m && m.prState === "open" && m.prNumber !== null ? m : null;

  if (!openPr) {
    if (m?.prState === "merged") return <CiBadge merge={m} />;
    return (
      <>
        <CiBadge merge={m} compact />
        <CommitButton thread={thread} />
        <Button size="sm" variant="outline" disabled={live || create.isPending} onClick={() => create.mutate()} title={live ? "Wait for the agent to finish" : "Push the branch and open a pull request"}>
          <GitPullRequestCreate />{create.isPending ? "Opening…" : "Create PR"}
        </Button>
      </>
    );
  }
  const canMerge = !live && (openPr.ciState === "pass" || openPr.ciState === "none");
  return (
    <>
      <button onClick={() => openPr.prUrl && openUrl(openPr.prUrl)} title="Open on GitHub"><CiBadge merge={openPr} /></button>
      <Button size="icon-sm" variant="ghost" title="Check CI now" disabled={refresh.isPending} onClick={() => refresh.mutate()}>
        <RefreshCw className={refresh.isPending ? "animate-spin" : undefined} />
      </Button>
      <CommitButton thread={thread} />
      <Button size="sm" variant="outline" disabled={live || push.isPending} onClick={() => push.mutate()} title={live ? "Wait for the agent to finish" : `git push -u origin ${thread.branch}`}>
        <Upload />{push.isPending ? "Pushing…" : "Push"}
      </Button>
      <AutoMergeToggle threadId={thread.id} />
      {openPr.ciState === "fail" && (
        <Button size="sm" variant="outline" disabled={live || failures.isPending} onClick={() => failures.mutate()}>
          <Wrench />{failures.isPending ? "Collecting logs…" : "Send failing checks to agent"}
        </Button>
      )}
      <Button size="sm" disabled={!canMerge} onClick={() => setConfirming(true)} title={canMerge ? "Merge the pull request" : "Merge unlocks when checks pass"}>
        <GitMerge />Merge
      </Button>
      <ConfirmMerge thread={thread} number={openPr.prNumber as number} open={confirming} onOpenChange={setConfirming} />
    </>
  );
}

/** CI chip for the thread page header; opens the PR when there is one. */
export function ThreadCiBadge({ merge: m }: { merge: MergeInfo | null | undefined }) {
  if (!m) return null;
  return (
    <button onClick={() => m.prUrl && openUrl(m.prUrl)} title={m.prUrl ?? "CI on the pushed branch"} disabled={!m.prUrl}>
      <CiBadge merge={m} />
    </button>
  );
}
