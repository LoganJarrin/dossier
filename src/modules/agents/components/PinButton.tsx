import type { MouseEvent } from "react";
import { Pin, PinOff } from "lucide-react";
import { cn } from "@/lib/utils";
import type { Thread } from "../api";
import { usePinThread } from "../hooks";

/**
 * Pin toggle for a thread row that is itself a link: shown while the row is
 * hovered (or always, as a marker, once pinned). The row needs `group/thread`.
 */
export function PinButton({ thread, className }: { thread: Thread; className?: string }) {
  const pin = usePinThread();
  const pinned = !!thread.pinnedAt;
  const toggle = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    pin.mutate({ threadId: thread.id, pinned: !pinned });
  };
  return (
    <button
      type="button"
      onClick={toggle}
      disabled={pin.isPending}
      aria-label={pinned ? "Unpin thread" : "Pin thread"}
      title={pinned ? "Unpin" : "Pin to the top"}
      className={cn(
        "grid size-5 shrink-0 place-items-center rounded text-faint hover:bg-accent hover:text-foreground focus-visible:opacity-100",
        pinned ? "opacity-100" : "opacity-0 group-hover/thread:opacity-100",
        className,
      )}
    >
      {pinned ? <PinOff className="hidden size-3 group-hover/thread:block" /> : <Pin className="size-3" />}
      {pinned && <Pin className="size-3 fill-current group-hover/thread:hidden" />}
    </button>
  );
}
