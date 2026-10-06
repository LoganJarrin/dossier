import { Check, Loader2, X } from "lucide-react";
import { DitherAvatar } from "@/components/dither-kit";
import { cn } from "@/lib/utils";
import type { RunState, ThreadState } from "../api";
import { isRunning, stateColor, stateLabel, stateTone } from "../format";

/** Small status dot; running states pulse. */
export function StatusDot({ state, className }: { state: ThreadState | RunState; className?: string }) {
  const live = isRunning(state);
  return (
    <span
      title={stateLabel(state)}
      className={cn("inline-block size-2 shrink-0 rounded-full", stateColor(state), live && "animate-pulse", className)}
    />
  );
}

/** Berth-style status icon for sidebar rows: spinner, amber dot, check or cross. */
export function StatusIcon({ state, className }: { state: ThreadState | RunState; className?: string }) {
  const c = cn("size-3.5 shrink-0", className);
  switch (stateTone(state)) {
    case "running":
      return <Loader2 className={cn(c, "animate-spin text-running")} />;
    case "needs":
      return <span className={cn("inline-block size-2 shrink-0 rounded-full bg-needs", className)} />;
    case "done":
      return <Check className={cn(c, "text-done")} />;
    case "failed":
      return <X className={cn(c, "text-failed")} />;
    case "queued":
      return <span className={cn("inline-block size-2 shrink-0 rounded-full border border-faint", className)} />;
    default:
      return <span className={cn("inline-block size-2 shrink-0 rounded-full bg-faint", className)} />;
  }
}

export function StateChip({ state }: { state: ThreadState | RunState }) {
  return (
    <span className="inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] text-muted-foreground">
      <StatusDot state={state} />
      {stateLabel(state)}
    </span>
  );
}

export function RepoAvatar({ name, size = 16, className }: { name: string; size?: number; className?: string }) {
  return <DitherAvatar name={name} size={size} className={cn("shrink-0 rounded-[3px]", className)} />;
}
