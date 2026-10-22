import { useState } from "react";
import { ExternalLink, Laptop, Loader2, Play, Square, TerminalSquare } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { Thread } from "../api";
import { openLocal, useLocalPreview, useLocalPreviewActions } from "./api";
import { rowView } from "./logic";

const chip = "inline-flex items-center gap-1 rounded-full border px-1.5 py-0.5 font-mono text-[10.5px] tabular";
const small = "h-6 px-2 text-[11px]";

/**
 * "Run locally": the repository's dev server from this thread's worktree,
 * outside the sandbox. One local preview at a time; state lives in Rust.
 */
export function LocalPreviewRow({ thread }: { thread: Thread }) {
  const status = useLocalPreview();
  const { start, stop } = useLocalPreviewActions();
  const [showLog, setShowLog] = useState(false);
  const s = status.data;
  const view = rowView(s, thread.id);
  const mine = s?.threadId === thread.id && view.kind !== "idle";
  const run = (
    <Button size="sm" variant="outline" className={small} disabled={start.isPending} onClick={() => start.mutate(thread.id)}
      title="Runs the dev (or start) script from package.json in this worktree, outside the agent sandbox">
      <Play />{view.kind === "ended" ? "Run again" : view.kind === "other" ? "Run locally (stops the other preview)" : "Run locally"}
    </Button>
  );
  const stopBtn = (
    <Button size="sm" variant="ghost" className={small} disabled={stop.isPending} onClick={() => stop.mutate()}>
      <Square />Stop
    </Button>
  );
  return (
    <span className="inline-flex w-full flex-col gap-1">
      <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className={cn(chip, "text-muted-foreground")}><Laptop className="size-3" />Local</span>
        {view.kind === "busy" && <span className="inline-flex items-center gap-1 text-running"><Loader2 className="size-3 animate-spin" />{view.label}</span>}
        {view.kind === "running" && (
          <button className="inline-flex items-center gap-1 text-running hover:underline" onClick={() => openLocal(view.url)}>
            <ExternalLink className="size-3" />Open {view.url}
          </button>
        )}
        {view.kind === "ended" && <span className={cn("truncate", view.failed ? "text-failed" : "text-muted-foreground")} title={view.message}>{view.message}</span>}
        {view.kind === "other" && <span className="truncate text-faint">Running for “{view.title}”</span>}
        {(view.kind === "busy" || view.kind === "running") ? stopBtn : run}
        {mine && s && s.log.length > 0 && (
          <Button size="sm" variant="ghost" className={small} onClick={() => setShowLog(!showLog)}>
            <TerminalSquare />{showLog ? "Hide output" : "Output"}
          </Button>
        )}
      </span>
      {mine && showLog && s && (
        <pre className="selectable max-h-56 overflow-auto rounded bg-muted/60 p-2 font-mono text-[11px] whitespace-pre-wrap">
          {s.log.join("\n")}
        </pre>
      )}
    </span>
  );
}
