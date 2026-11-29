import { Sheet, SheetContent, SheetTitle } from "@/components/ui/sheet";
import { plural } from "@/lib/format";
import type { Run, Thread } from "../api";
import { useRunDiffStat } from "../hooks";
import { DiffPanel } from "./DiffPanel";

/** "+12 −3 · 4 files" for a finished run with checkpoints; opens its diff. Nothing otherwise. */
export function RunChangesLink({ run, onOpen }: { run: Run; onOpen: (runId: number) => void }) {
  const stat = useRunDiffStat(run);
  const s = stat.data;
  if (!s) return null;
  return (
    <button
      type="button"
      onClick={(e) => {
        e.stopPropagation();
        onOpen(run.id);
      }}
      title="Open this run's changes"
      className="shrink-0 font-mono text-[11px] text-muted-foreground tabular hover:text-foreground hover:underline"
    >
      <span className="text-done">+{s.insertions}</span> <span className="text-failed">−{s.deletions}</span> · {plural(s.files, "file")}
    </button>
  );
}

/** One run's diff beside the thread; the other sources stay one click away. */
export function RunDiffSheet({ thread, runId, onClose }: { thread: Thread; runId: number | null; onClose: () => void }) {
  return (
    <Sheet open={runId !== null} onOpenChange={(o) => !o && onClose()}>
      <SheetContent side="right" aria-describedby={undefined} className="gap-0 p-0 data-[side=right]:w-[92vw] data-[side=right]:sm:max-w-[1100px]">
        <SheetTitle className="border-b px-4 py-3 pr-12 text-[13px] font-medium">Changes · {thread.title}</SheetTitle>
        <div className="min-h-0 flex-1 px-4 py-3">
          {runId !== null && <DiffPanel key={runId} thread={thread} runId={runId} viewer="thread" />}
        </div>
      </SheetContent>
    </Sheet>
  );
}
