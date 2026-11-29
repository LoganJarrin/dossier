import { lazy, Suspense, useEffect, useRef, type PointerEvent } from "react";
import { TerminalSquare } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { Thread } from "../api";
import { useTerminals } from "./store";

// The only way into xterm: a dynamic import, so its JS and CSS load the
// first time a panel opens rather than with the thread page.
const TerminalArea = lazy(() => import("./TerminalArea"));

/** ⌃` opens or hides the thread's terminal panel, wherever focus is (even inside the terminal). */
export function useTerminalShortcut(threadId: string, enabled = true) {
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.code !== "Backquote" || !e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      e.preventDefault();
      e.stopPropagation();
      useTerminals.getState().toggle(threadId);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [threadId, enabled]);
}

export function TerminalToggle({ threadId }: { threadId: string }) {
  const open = useTerminals((s) => !!s.open[threadId]);
  return (
    <Button size="sm" variant={open ? "secondary" : "ghost"} onClick={() => useTerminals.getState().toggle(threadId)} title="Your shell in this worktree (⌃`)">
      <TerminalSquare />Terminal
    </Button>
  );
}

function ResizeHandle() {
  const start = useRef<{ y: number; h: number } | null>(null);
  const down = (e: PointerEvent<HTMLDivElement>) => {
    start.current = { y: e.clientY, h: useTerminals.getState().height };
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (start.current) useTerminals.getState().setHeight(start.current.h + (start.current.y - e.clientY));
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    start.current = null;
    e.currentTarget.releasePointerCapture(e.pointerId);
  };
  return (
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize terminal"
      className="h-1.5 shrink-0 cursor-row-resize border-t hover:bg-accent"
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    />
  );
}

/**
 * The bottom panel on the thread page: the owner's own login shell in the
 * thread's worktree, unsandboxed. Shells keep running while it is hidden.
 */
export function TerminalPanel({ thread }: { thread: Thread }) {
  const open = useTerminals((s) => !!s.open[thread.id]);
  const height = useTerminals((s) => s.height);
  if (!open) return null;
  return (
    <div style={{ height }} className="flex shrink-0 flex-col bg-background">
      <ResizeHandle />
      <Suspense fallback={<p className="p-3 text-[12px] text-muted-foreground">Loading terminal…</p>}>
        <TerminalArea threadId={thread.id} worktreePath={thread.worktreePath} archived={thread.archived} />
      </Suspense>
    </div>
  );
}
