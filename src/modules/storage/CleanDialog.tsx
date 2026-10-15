import { Check, Circle, Loader2, Minus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { errorMessage } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import type { ItemReport, Recommendation } from "./api";
import { tilde } from "./format";
import { useCleanRun } from "./useCleanRun";
import { formatBytes, plural } from "@/lib/format";

/** What running this item will do, in one line. */
function plan(r: Recommendation, home: string): string {
  const n = r.paths.length - r.manualPaths.length;
  const left = r.manualPaths.length > 0 ? `, and leaves ${tilde(r.manualPaths[0], home)} for you` : "";
  if (r.action === "command") return `Runs ${r.command}`;
  if (r.action === "worktree") return `Removes ${plural(n, "worktree")} with git worktree remove`;
  if (r.action === "delete") return `Deletes ${plural(n, "item")} for good, keeping the newest`;
  return `Moves ${plural(n, "item")} to the Trash${left}`;
}

/** What happened to this item, in one line. */
function outcome(rep: ItemReport): string {
  if (rep.state === "running") return "Working…";
  if (rep.state !== "done") return rep.message ?? (rep.state === "failed" ? "Failed" : "Skipped");
  const done =
    rep.freed >= 1e6 ? `Freed ${formatBytes(rep.freed)}` : rep.trashed > 0 ? `Moved ${formatBytes(rep.trashed)} to the Trash` : `Cleaned ${formatBytes(rep.bytes)}`;
  return rep.message ? `${done}. ${rep.message}` : done;
}

function StateIcon({ rep, started }: { rep: ItemReport | undefined; started: boolean }) {
  if (!rep) return <Circle className={cn("size-3.5", started ? "text-faint" : "text-muted-foreground")} />;
  if (rep.state === "running") return <Loader2 className="size-3.5 animate-spin text-muted-foreground" />;
  if (rep.state === "done") return <Check className="size-3.5 text-done" />;
  if (rep.state === "failed") return <X className="size-3.5 text-failed" />;
  return <Minus className="size-3.5 text-muted-foreground" />;
}

function ItemLine({ r, rep, started, home }: { r: Recommendation; rep?: ItemReport; started: boolean; home: string }) {
  return (
    <li className="flex items-start gap-2.5 py-2">
      <span className="mt-0.5 shrink-0">
        <StateIcon rep={rep} started={started} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2">
          <span className="truncate text-[13px]">{r.title}</span>
          {r.tier === "review" && (
            <span className="shrink-0 rounded-full bg-needs/12 px-1.5 py-px text-[10.5px] font-medium text-needs">Review first</span>
          )}
        </span>
        <span
          className={cn(
            "block truncate font-mono text-[11px] text-muted-foreground",
            rep?.state === "failed" && "text-failed",
            rep?.state === "done" && "text-done",
          )}
          title={rep ? outcome(rep) : plan(r, home)}
        >
          {rep ? outcome(rep) : plan(r, home)}
        </span>
      </span>
      <span className="shrink-0 font-mono text-[12px] text-muted-foreground tabular">
        {r.partial ? "≤ " : ""}
        {formatBytes(r.bytes)}
      </span>
    </li>
  );
}

/**
 * Confirm, run and report a cleanup of `items` (runnable only). The dialog
 * stays open while the run works and shows each item's result afterwards.
 */
export function CleanDialog({ items, home, onClose }: { items: Recommendation[] | null; home: string; onClose: () => void }) {
  const { run, reports, result, reset } = useCleanRun();
  const list = items ?? [];
  const total = list.reduce((a, r) => a + r.bytes, 0);
  const reviews = list.filter((r) => r.tier === "review").length;
  // The run failed part-way: items that finished keep their results, and it
  // isn't offered again as if nothing happened.
  const failed = run.isError && result === null;
  const started = run.isPending || result !== null || failed;
  const close = () => {
    if (run.isPending) return;
    reset();
    onClose();
  };
  const deletes = list.some((r) => r.action === "delete");
  const start = () => run.mutate({ ids: list.map((r) => r.id), includeReview: reviews > 0 });
  return (
    <Dialog open={items !== null} onOpenChange={(o) => !o && close()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>
            {result ? "Cleanup finished" : failed ? "Cleanup stopped" : run.isPending ? "Cleaning up…" : `Clean up ${plural(list.length, "item")}?`}
          </DialogTitle>
          <DialogDescription>
            {failed
              ? `It stopped before the end: ${errorMessage(run.error)} Items marked done below were cleaned; the rest were left as they were.`
              : started
              ? `Each item runs in turn. Folders go to the Trash, so you can put them back until you empty it.${deletes ? " Old Chrome update copies are deleted for good." : ""}`
              : `About ${formatBytes(total)}. Dossier runs each tool's own command or moves folders to the Trash, and checks every path again first.${deletes ? " Old Chrome update copies are deleted for good, keeping the newest." : ""}`}
          </DialogDescription>
        </DialogHeader>
        <ul className="max-h-72 divide-y divide-hairline overflow-auto">
          {list.map((r) => (
            <ItemLine key={r.id} r={r} rep={reports[r.id]} started={started} home={home} />
          ))}
        </ul>
        {!started && reviews > 0 && (
          <p className="text-[12px] leading-5 text-needs">
            {plural(reviews, "item")} marked “Review first” will run because you ticked {reviews === 1 ? "it" : "them"}. Make sure you no longer need{" "}
            {reviews === 1 ? "it" : "them"}.
          </p>
        )}
        <DialogFooter>
          {result || failed ? (
            <Button size="sm" onClick={close}>
              Done
            </Button>
          ) : (
            <>
              <Button size="sm" variant="ghost" disabled={run.isPending} onClick={close}>
                Cancel
              </Button>
              <Button size="sm" disabled={run.isPending || list.length === 0} onClick={start}>
                {run.isPending ? "Working…" : `Clean up ${formatBytes(total)}`}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
