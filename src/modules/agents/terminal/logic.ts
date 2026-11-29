// Pure parts of the terminal panel: tab bookkeeping, input chunking and the
// buffer for output that arrives before its tab exists. No xterm here, so
// this file (and the store) load with the thread page; xterm loads only when
// the panel opens.

export interface TermTab {
  id: number;
  /** Set once the shell is gone: what to say about it. */
  ended: string | null;
}

export interface ThreadTabs {
  tabs: TermTab[];
  active: number | null;
}

export const EMPTY: ThreadTabs = { tabs: [], active: null };

/** Backend cap (terminal/registry.rs MAX_LIVE). */
export const MAX_LIVE = 4;

export function addTab(s: ThreadTabs, id: number): ThreadTabs {
  if (s.tabs.some((t) => t.id === id)) return { ...s, active: id };
  return { tabs: [...s.tabs, { id, ended: null }], active: id };
}

/** Close a tab; the active one moves to its right neighbour, else its left. */
export function removeTab(s: ThreadTabs, id: number): ThreadTabs {
  const i = s.tabs.findIndex((t) => t.id === id);
  if (i < 0) return s;
  const tabs = s.tabs.filter((t) => t.id !== id);
  if (s.active !== id) return { tabs, active: s.active };
  const next = tabs[i] ?? tabs[i - 1] ?? null;
  return { tabs, active: next ? next.id : null };
}

export function endTab(s: ThreadTabs, id: number, note: string): ThreadTabs {
  if (!s.tabs.some((t) => t.id === id && t.ended === null)) return s;
  return { ...s, tabs: s.tabs.map((t) => (t.id === id ? { ...t, ended: note } : t)) };
}

export interface BackendTerm {
  id: number;
  live: boolean;
}

/**
 * Line the panel's tabs up with the backend after a reload or a return to
 * the thread: shells the webview forgot come back as tabs (their scrollback
 * is gone), tabs whose shell the backend no longer has are marked ended.
 */
export function reconcile(s: ThreadTabs, backend: BackendTerm[]): ThreadTabs {
  const known = new Map(backend.map((b) => [b.id, b.live]));
  let tabs = s.tabs.map((t) => {
    if (t.ended !== null) return t;
    const live = known.get(t.id);
    if (live === undefined) return { ...t, ended: "This terminal was closed." };
    return live ? t : { ...t, ended: "The shell exited." };
  });
  for (const b of backend) {
    if (!tabs.some((t) => t.id === b.id)) tabs = [...tabs, { id: b.id, ended: b.live ? null : "The shell exited." }];
  }
  const active = s.active !== null && tabs.some((t) => t.id === s.active) ? s.active : (tabs[tabs.length - 1]?.id ?? null);
  return { tabs, active };
}

export function exitNote(code: number | null, end: "exited" | "archived"): string {
  if (end === "archived") return "The thread was archived, so this shell was closed.";
  return code === null || code === 0 ? "The shell exited." : `The shell exited with code ${code}.`;
}

/**
 * Split input into pieces the backend accepts (64 KiB per call). 16,384
 * UTF-16 units are at most 48 KiB of UTF-8; a surrogate pair is never split.
 */
export function splitInput(s: string, units = 16_384): string[] {
  const out: string[] = [];
  let i = 0;
  while (i < s.length) {
    let end = Math.min(i + units, s.length);
    if (end < s.length && end > i + 1) {
      const c = s.charCodeAt(end - 1);
      if (c >= 0xd800 && c <= 0xdbff) end -= 1;
    }
    out.push(s.slice(i, end));
    i = end;
  }
  return out;
}

/** Output held per terminal before its tab exists (it can beat `open`'s reply). */
export const EARLY_CAP = 256 * 1024;

export function holdEarly(held: string, data: string): string {
  const next = held + data;
  return next.length > EARLY_CAP ? next.slice(next.length - EARLY_CAP) : next;
}

/** Rough grid for a box before xterm has measured its font. */
export function estimateGrid(width: number, height: number): { cols: number; rows: number } {
  return { cols: Math.max(20, Math.floor((width - 16) / 7.3)), rows: Math.max(5, Math.floor((height - 8) / 17)) };
}

export const MIN_HEIGHT = 140;

export function clampHeight(h: number, viewport: number): number {
  return Math.round(Math.min(Math.max(h, MIN_HEIGHT), Math.max(MIN_HEIGHT, viewport * 0.75)));
}
