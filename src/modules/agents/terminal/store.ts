import { create } from "zustand";
import { commands } from "@/lib/bindings";
import { readText, writeText } from "@/lib/stored";
import { addTab, clampHeight, EMPTY, endTab, reconcile, removeTab, type BackendTerm, type ThreadTabs } from "./logic";

// Commands live in src-tauri/src/modules/agents/terminal/commands.rs.
export const termApi = {
  open: (threadId: string, cols: number, rows: number) => commands.agentsTermOpen(threadId, cols, rows),
  write: (id: number, data: string) => commands.agentsTermWrite(id, data),
  resize: (id: number, cols: number, rows: number) => commands.agentsTermResize(id, cols, rows),
  close: (id: number) => commands.agentsTermClose(id),
  list: (threadId: string) => commands.agentsTermList(threadId),
};

const HEIGHT_KEY = "dossier.terminal.height";

function storedHeight(): number {
  const n = Number(readText(HEIGHT_KEY));
  return Number.isFinite(n) && n > 0 ? n : 280;
}

interface TerminalState {
  /** Whether the panel is open, per thread. */
  open: Record<string, boolean>;
  height: number;
  threads: Record<string, ThreadTabs>;
  toggle: (threadId: string) => void;
  setOpen: (threadId: string, open: boolean) => void;
  setHeight: (h: number) => void;
  add: (threadId: string, id: number) => void;
  remove: (threadId: string, id: number) => void;
  activate: (threadId: string, id: number) => void;
  /** A shell ended; the exit event names only the terminal, so every thread is searched. */
  end: (id: number, note: string) => void;
  sync: (threadId: string, backend: BackendTerm[]) => void;
}

/**
 * Panel and tab state for every thread. It outlives the thread page so the
 * tabs (and, in the lazily loaded xterm module, their scrollback) are still
 * there when the owner comes back to the thread.
 */
export const useTerminals = create<TerminalState>((set) => {
  const patch = (threadId: string, f: (s: ThreadTabs) => ThreadTabs) =>
    set((st) => ({ threads: { ...st.threads, [threadId]: f(st.threads[threadId] ?? EMPTY) } }));
  return {
    open: {},
    height: storedHeight(),
    threads: {},
    toggle: (threadId) => set((st) => ({ open: { ...st.open, [threadId]: !st.open[threadId] } })),
    setOpen: (threadId, open) => set((st) => ({ open: { ...st.open, [threadId]: open } })),
    setHeight: (h) => {
      const height = clampHeight(h, window.innerHeight);
      writeText(HEIGHT_KEY, String(height));
      set({ height });
    },
    add: (threadId, id) => patch(threadId, (s) => addTab(s, id)),
    remove: (threadId, id) => patch(threadId, (s) => removeTab(s, id)),
    activate: (threadId, id) => patch(threadId, (s) => (s.tabs.some((t) => t.id === id) ? { ...s, active: id } : s)),
    end: (id, note) =>
      set((st) => {
        const threads = { ...st.threads };
        for (const [tid, s] of Object.entries(threads)) threads[tid] = endTab(s, id, note);
        return { threads };
      }),
    sync: (threadId, backend) => patch(threadId, (s) => reconcile(s, backend)),
  };
});
