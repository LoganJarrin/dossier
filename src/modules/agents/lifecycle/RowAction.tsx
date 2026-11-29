import type { MouseEvent } from "react";
import { Archive, ArchiveRestore, Sun } from "lucide-react";
import { cn } from "@/lib/utils";
import type { Thread } from "../api";
import { isActive } from "../format";
import { useSettleThread, useWakeThread } from "./hooks";
import { sectionOf } from "./sections";

/**
 * A thread row's hover action (the row is a link and needs `group/thread`):
 * Settle an idle thread, Wake a snoozed one, Un-settle a settled one.
 */
export function RowLifecycleAction({ thread, className }: { thread: Thread; className?: string }) {
  const settle = useSettleThread();
  const wake = useWakeThread();
  if (thread.archived) return null;
  const section = sectionOf(thread, new Date());
  if (section === "active" && isActive(thread.state)) return null;
  const act = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (section === "snoozed") wake.mutate(thread.id);
    else settle.mutate({ thread, settled: section !== "settled" });
  };
  const label = section === "snoozed" ? "Wake now" : section === "settled" ? "Un-settle" : "Settle (done for now)";
  const Icon = section === "snoozed" ? Sun : section === "settled" ? ArchiveRestore : Archive;
  return (
    <button
      type="button"
      onClick={act}
      disabled={settle.isPending || wake.isPending}
      aria-label={label}
      title={label}
      className={cn(
        "grid size-5 shrink-0 place-items-center rounded text-faint opacity-0 hover:bg-accent hover:text-foreground focus-visible:opacity-100 group-hover/thread:opacity-100",
        className,
      )}
    >
      <Icon className="size-3" />
    </button>
  );
}
