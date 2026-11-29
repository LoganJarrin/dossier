// The panel's contents: tabs and the visible xterm. Loaded lazily by
// TerminalPanel, so xterm.js is fetched only when a panel first opens.
import { useCallback, useEffect, useRef } from "react";
import { Plus, X, ChevronDown } from "lucide-react";
import { toast } from "sonner";
import { cn } from "@/lib/utils";
import { errorMessage } from "@/lib/ipc";
import { EMPTY, estimateGrid } from "./logic";
import { termApi, useTerminals } from "./store";
import { attach, dispose, ensure, markEnded, refit } from "./xtermHost";

/** Threads with an `open` in flight, so a double effect never starts two shells. */
const opening = new Set<string>();

interface Props {
  threadId: string;
  worktreePath: string;
  archived: boolean;
}

export default function TerminalArea({ threadId, worktreePath, archived }: Props) {
  const tabs = useTerminals((s) => s.threads[threadId] ?? EMPTY);
  const host = useRef<HTMLDivElement>(null);
  const active = tabs.active;

  const openNew = useCallback(async () => {
    if (opening.has(threadId)) return;
    opening.add(threadId);
    const box = host.current;
    const grid = estimateGrid(box?.clientWidth ?? 800, box?.clientHeight ?? 240);
    try {
      const r = await termApi.open(threadId, grid.cols, grid.rows);
      ensure(r.id, grid);
      useTerminals.getState().add(threadId, r.id);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      opening.delete(threadId);
    }
  }, [threadId]);

  const closeTab = useCallback((id: number) => {
    termApi.close(id).catch((e) => toast.error(errorMessage(e)));
    dispose(id);
    useTerminals.getState().remove(threadId, id);
    // Closing the last tab hides the panel, as in an editor.
    const left = useTerminals.getState().threads[threadId]?.tabs.length ?? 0;
    if (left === 0) useTerminals.getState().setOpen(threadId, false);
  }, [threadId]);

  // Pick up shells the backend still runs (after a reload the tabs are
  // gone but the shells are not), then start one if the panel is empty.
  useEffect(() => {
    let cancelled = false;
    termApi
      .list(threadId)
      .then((list) => {
        if (cancelled) return;
        for (const t of list) {
          ensure(t.id);
          if (!t.live) markEnded(t.id);
        }
        useTerminals.getState().sync(threadId, list.map((t) => ({ id: t.id, live: t.live })));
        const now = useTerminals.getState().threads[threadId] ?? EMPTY;
        if (now.tabs.length === 0 && !archived) void openNew();
      })
      .catch((e) => toast.error(errorMessage(e)));
    return () => {
      cancelled = true;
    };
  }, [threadId, archived, openNew]);

  useEffect(() => {
    const box = host.current;
    if (!box || active === null) return;
    attach(active, box);
    const ro = new ResizeObserver(() => requestAnimationFrame(() => refit(active)));
    ro.observe(box);
    return () => ro.disconnect();
  }, [active]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-1 border-b px-2 py-1 text-[11.5px]">
        <span className="mr-2 shrink-0 font-medium" title={`Runs as you, outside the agent sandbox, in ${worktreePath}`}>
          Your shell in this worktree
        </span>
        <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
          {tabs.tabs.map((t, i) => (
            <span
              key={t.id}
              className={cn(
                "group inline-flex shrink-0 items-center gap-1 rounded px-2 py-0.5",
                t.id === active ? "bg-accent text-foreground" : "text-muted-foreground hover:bg-accent/50",
                t.ended && "opacity-60",
              )}
              title={t.ended ?? undefined}
            >
              <button className="tabular" onClick={() => useTerminals.getState().activate(threadId, t.id)}>
                Shell {i + 1}
              </button>
              <button className="rounded p-0.5 hover:bg-background" onClick={() => closeTab(t.id)} aria-label={`Close shell ${i + 1}`} title="Close (ends the shell)">
                <X className="size-3" />
              </button>
            </span>
          ))}
          {!archived && (
            <button className="rounded p-1 text-muted-foreground hover:bg-accent/50" onClick={() => void openNew()} aria-label="New shell" title="New shell (Dossier runs at most 4 at a time)">
              <Plus className="size-3.5" />
            </button>
          )}
        </div>
        <span className="shrink-0 text-faint">⌃`</span>
        <button className="rounded p-1 text-muted-foreground hover:bg-accent/50" onClick={() => useTerminals.getState().setOpen(threadId, false)} aria-label="Hide terminal" title="Hide (shells keep running)">
          <ChevronDown className="size-3.5" />
        </button>
      </div>
      {archived && tabs.tabs.length === 0 ? (
        <p className="p-3 text-[12px] text-muted-foreground">Unarchive the thread to open a shell in its worktree.</p>
      ) : (
        <div ref={host} className="min-h-0 flex-1 overflow-hidden bg-background px-2 pt-1" />
      )}
    </div>
  );
}
