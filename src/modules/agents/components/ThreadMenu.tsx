import { useState } from "react";
import { MoreHorizontal, Pin, PinOff, Sparkles } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import type { Thread } from "../api";
import { usePinThread, useRegenerateTitle } from "../hooks";
import { CustomSnoozeDialog, LifecycleMenuItems } from "../lifecycle/LifecycleMenu";

/** The thread header's "…" menu. */
export function ThreadMenu({ thread }: { thread: Thread }) {
  const threadId = thread.id;
  const pinned = !!thread.pinnedAt;
  const regenerate = useRegenerateTitle(threadId);
  const pin = usePinThread();
  const [custom, setCustom] = useState(false);
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button size="icon-sm" variant="ghost" aria-label="Thread actions">
            <MoreHorizontal />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-48">
          <DropdownMenuItem disabled={pin.isPending} onSelect={() => pin.mutate({ threadId, pinned: !pinned })}>
            {pinned ? <PinOff /> : <Pin />}
            {pinned ? "Unpin thread" : "Pin thread"}
          </DropdownMenuItem>
          <DropdownMenuItem disabled={regenerate.isPending} onSelect={() => regenerate.mutate()}>
            <Sparkles />
            {regenerate.isPending ? "Writing a title…" : "Regenerate title"}
          </DropdownMenuItem>
          {!thread.archived && !thread.sideOfThreadId && <DropdownMenuSeparator />}
          <LifecycleMenuItems thread={thread} onCustom={() => setCustom(true)} />
        </DropdownMenuContent>
      </DropdownMenu>
      {custom && <CustomSnoozeDialog thread={thread} open={custom} onOpenChange={setCustom} />}
    </>
  );
}
